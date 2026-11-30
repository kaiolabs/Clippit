"""Spawn do programa, NDJSON por stdio e laço de espera com timeouts."""

from __future__ import annotations

import json
import os
import queue
import subprocess
import threading
import time
from typing import Callable, Optional

from .. import erros, programas, rede
from . import classificar
from .evento import TIMEOUT_FILA, EfeitoEvento, FimTurno

# O Codex manda o PNG em base64 no `result` de imageGeneration; 4 MiB cortava turnos reais.
_LIMITE_LINHA = 64 * 1024 * 1024
_LIMITE_STDERR = 64 * 1024
_STDERR_CABECA = _LIMITE_STDERR // 2
_STDERR_CAUDA = _LIMITE_STDERR - _STDERR_CABECA
_POLL = 0.25
_POLL_TURNO = 0.05
_ESPERA_RPC = 0.1
_TEMPO_PARADA = 3.0
_GRACA_DE_SAIDA = 0.3  # depois de fechar o stdin, quanto o programa tem para sair antes de ser encerrado


def _casa(params) -> str:
    return (params.cwd or "").strip() or os.path.expanduser("~")


def _ler_stdout(proc, dono: "ProcessoLinhas", parar: threading.Event):
    try:
        assert proc.stdout is not None
        while not parar.is_set():
            linha = proc.stdout.readline()
            if linha == "":
                if proc.poll() is not None:
                    break
                continue
            if len(linha.encode("utf-8", errors="replace")) > _LIMITE_LINHA:
                dono._fila.put({"_erro": "linha_grande"})
                break
            texto = linha.rstrip("\n")
            if not texto:
                continue
            try:
                dono._encaminhar(json.loads(texto))
            except json.JSONDecodeError:
                dono._fila.put({"_raw_stderr_line": texto[:500]})
    except (OSError, ValueError):
        pass
    finally:
        dono._fila.put(None)


def _acrescentar_stderr(buf: dict, chunk: str) -> None:
    texto = buf.get("texto", "") + chunk
    if len(texto) <= _LIMITE_STDERR:
        buf["texto"] = texto
        return
    buf["texto"] = texto[:_STDERR_CABECA] + texto[-_STDERR_CAUDA:]


def _ler_stderr(proc, buf: dict, parar: threading.Event):
    try:
        assert proc.stderr is not None
        while not parar.is_set():
            chunk = proc.stderr.read(4096)
            if not chunk:
                break
            _acrescentar_stderr(buf, chunk)
    except (OSError, ValueError):
        pass


class ProcessoLinhas:
    """Um processo filho com leitura de stdout em fila e escrita de JSON no stdin."""

    def __init__(self, params, argv: list, interceptar: Optional[Callable[[dict], bool]] = None):
        self.params = params
        self.argv = argv
        self._interceptar = interceptar
        self._proc: Optional[subprocess.Popen] = None
        self._fila: queue.Queue = queue.Queue()
        self._stderr_buf: dict = {"texto": ""}
        self._parar_leitores = threading.Event()
        self._thr_out: Optional[threading.Thread] = None
        self._thr_err: Optional[threading.Thread] = None
        self._proximo_rpc = 1
        self._lock_rpc = threading.Lock()
        self._pendentes: dict = {}
        self._lock_pendentes = threading.Lock()
        self._lock_escrita = threading.Lock()
        self._interromper = threading.Event()
        self._fechado = False
        self._ultimo_evento = time.monotonic()
        self._em_aprovacao = False

    @property
    def aberta(self) -> bool:
        return self._proc is not None and self._proc.poll() is None and not self._fechado

    @property
    def pid(self) -> Optional[int]:
        return self._proc.pid if self._proc else None

    def stderr_texto(self) -> str:
        return rede.redigir(self._stderr_buf.get("texto") or "")

    def marcar_evento(self) -> None:
        self._ultimo_evento = time.monotonic()

    def _encaminhar(self, msg: dict) -> None:
        if isinstance(msg, dict) and "id" in msg and "method" not in msg and ("result" in msg or "error" in msg):
            self._resolver_rpc(msg)
            return
        if self._interceptar and self._interceptar(msg):
            return
        self._fila.put(msg)

    def set_aprovacao(self, ativa: bool) -> None:
        self._em_aprovacao = ativa

    def abrir(self) -> None:
        if self._proc is not None:
            return
        env = dict(os.environ if self.params.ambiente is None else self.params.ambiente)
        try:
            self._proc = subprocess.Popen(
                self.argv,
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                cwd=_casa(self.params),
                env=env,
                encoding="utf-8",
                errors="replace",
                bufsize=1,
                start_new_session=True,
            )
        except OSError as e:
            raise erros.ErroConfiguracao(
                f"Não consegui abrir o {self.params.nome}: {e.strerror or 'erro desconhecido'}.",
                provedor=self.params.provedor,
            ) from None
        self._parar_leitores.clear()
        self._thr_out = threading.Thread(target=_ler_stdout, args=(self._proc, self, self._parar_leitores), daemon=True)
        self._thr_err = threading.Thread(target=_ler_stderr, args=(self._proc, self._stderr_buf, self._parar_leitores), daemon=True)
        self._thr_out.start()
        self._thr_err.start()
        self.marcar_evento()

    def _checar_vivo_durante_espera(self) -> None:
        if self._interromper.is_set():
            return
        if self.params.cancel_check:
            try:
                self.params.cancel_check()
            except Exception:
                self.fechar()
                raise
        if self._proc and self._proc.poll() is not None:
            self._levantar_morte()

    def _levantar_morte(self) -> None:
        from .sessao import ProtocoloIndisponivel

        texto = self.stderr_texto()
        if classificar.stderr_sem_app_server(texto):
            self.fechar()
            raise ProtocoloIndisponivel(
                f"Esta versão do {self.params.nome} não tem o modo de chat com ferramentas. Atualize o programa.",
                provedor=self.params.provedor,
            )
        codigo = self._proc.returncode if self._proc else None
        espec = classificar.classificar_saida(
            texto, provedor=self.params.provedor, dica_login=self.params.dica_login
        )
        self.fechar()
        if espec:
            raise espec
        raise classificar.erro_servidor(
            texto, provedor=self.params.provedor, nome=self.params.nome, codigo_saida=codigo,
        )

    def esperar_evento(self, evento: threading.Event, timeout: float) -> None:
        fim = time.monotonic() + timeout
        while time.monotonic() < fim:
            self._checar_vivo_durante_espera()
            if evento.wait(_ESPERA_RPC):
                return
        raise erros.ErroRede(
            f"O {self.params.nome} demorou demais para responder.",
            provedor=self.params.provedor,
        )

    def escrever(self, obj: dict) -> None:
        proc = self._proc  # `fechar` (outra thread) troca `self._proc` por None: usa a cópia
        if self._fechado or proc is None or proc.stdin is None:
            return
        linha = json.dumps(obj, ensure_ascii=False) + "\n"
        with self._lock_escrita:
            try:
                proc.stdin.write(linha)
                proc.stdin.flush()
            except (OSError, ValueError):  # ValueError: o cano foi fechado por outra thread (`fechar`)
                pass

    def notificar(self, method: str, params: Optional[dict] = None) -> None:
        msg = {"method": method}
        if params is not None:
            msg["params"] = params
        self.escrever(msg)

    def pedir(self, method: str, params: dict, timeout: float = 30.0) -> dict:
        with self._lock_rpc:
            rpc_id = self._proximo_rpc
            self._proximo_rpc += 1
        evento = threading.Event()
        with self._lock_pendentes:
            self._pendentes[rpc_id] = {"evento": evento, "resultado": None, "erro": None}
        self.escrever({"id": rpc_id, "method": method, "params": params})
        try:
            self.esperar_evento(evento, timeout)
        except erros.ErroProvedor:
            with self._lock_pendentes:
                self._pendentes.pop(rpc_id, None)
            raise
        with self._lock_pendentes:
            caixa = self._pendentes.pop(rpc_id, None)
        if caixa is None:
            raise erros.ErroServidor(f"O {self.params.nome} respondeu de forma inesperada.", provedor=self.params.provedor)
        if caixa.get("erro"):
            raise erros.ErroServidor(
                rede.redigir(str(caixa["erro"]))[:400],
                provedor=self.params.provedor,
            )
        return caixa.get("resultado") or {}

    def responder_pedido(self, rpc_id, result: dict) -> None:
        self.escrever({"id": rpc_id, "result": result})

    def responder_erro(self, rpc_id, code: int, message: str) -> None:
        self.escrever({"id": rpc_id, "error": {"code": code, "message": message}})

    def _resolver_rpc(self, msg: dict) -> None:
        rpc_id = msg.get("id")
        if rpc_id is None:
            return
        with self._lock_pendentes:
            caixa = self._pendentes.get(rpc_id)
        if caixa is None:
            return
        if "error" in msg:
            caixa["erro"] = msg["error"]
        else:
            caixa["resultado"] = msg.get("result")
        caixa["evento"].set()

    def interromper(self) -> None:
        self._interromper.set()

    def consumir(self, timeout: float = 0.0):
        try:
            return self._fila.get(timeout=timeout if timeout > 0 else _POLL)
        except queue.Empty:
            return TIMEOUT_FILA

    def processar_ciclo(
        self,
        *,
        publicar: Callable[[], None],
        em_turno: Callable[[], bool],
        processar: Callable[[dict], EfeitoEvento],
        pensando,
        texto_ref: list,
    ) -> FimTurno:
        inicio_turno = time.monotonic()

        while em_turno() and not self._fechado:
            if self._interromper.is_set():
                return FimTurno.INTERROMPIDO
            self._checar_vivo_durante_espera()
            agora = time.monotonic()
            if not self._em_aprovacao:
                if agora - self._ultimo_evento > self.params.timeout_inatividade:
                    self.fechar()
                    raise erros.ErroRede(
                        f"O {self.params.nome} demorou demais para responder.",
                        provedor=self.params.provedor,
                    )
                if agora - inicio_turno > self.params.timeout_total:
                    self.fechar()
                    raise erros.ErroRede(
                        f"O {self.params.nome} demorou demais para responder.",
                        provedor=self.params.provedor,
                    )
            if self._proc and self._proc.poll() is not None:
                if self._fila.empty():
                    self._levantar_morte()
                break
            # Bloqueio curto no turno: o fim chega assim que o evento está na fila, sem esperar o próximo poll.
            msg = self.consumir(timeout=_POLL_TURNO if em_turno() else _POLL)
            if msg is TIMEOUT_FILA:
                continue
            if msg is None:
                break
            if isinstance(msg, dict) and msg.get("_erro") == "linha_grande":
                self.fechar()
                raise erros.ErroServidor(f"O {self.params.nome} mandou uma resposta enorme.", provedor=self.params.provedor)
            self.marcar_evento()
            efeito = processar(msg)
            if efeito.texto_vivo is not None:
                texto_ref[0] = efeito.texto_vivo
            pensando.aplicar(efeito)
            if (
                efeito.texto_vivo is not None
                or efeito.publicar
                or efeito.ferramenta_iniciou
                or efeito.ferramenta_concluiu
            ):
                publicar()
            if efeito.fim != FimTurno.CONTINUAR:
                return efeito.fim
        if self._proc and self._proc.poll() is not None and self._fila.empty():
            self._levantar_morte()
        return FimTurno.CONTINUAR

    def fechar(self) -> None:
        """Encerra o programa e tudo o que ele abriu. A ordem importa: o `close()` do stdout espera a thread que
        está no `readline()` dele, e ela só volta quando o programa escreve ou morre. Fechar o stdout com o
        programa ainda ocupado travava aqui até o turno acabar sozinho: o Parar e o limite de tempo não paravam nada."""
        if self._fechado:
            return
        self._fechado = True
        self._parar_leitores.set()
        proc = self._proc
        if proc:
            if proc.stdin:
                try:
                    proc.stdin.close()  # "acabou": um programa parado, à espera, sai sozinho
                except (OSError, ValueError):
                    pass
            try:
                proc.wait(timeout=_GRACA_DE_SAIDA)
            except subprocess.TimeoutExpired:
                programas.matar_grupo(proc)  # ocupado ou preso: encerra o grupo todo
            try:
                proc.wait(timeout=_TEMPO_PARADA)
            except subprocess.TimeoutExpired:
                programas.matar_grupo(proc)
        for thr in (self._thr_out, self._thr_err):
            if thr:
                thr.join(timeout=2)
        if proc:
            # Com o programa morto os leitores já saíram e fechar não espera ninguém. Se algum neto que escapou
            # do grupo segura o cano, a thread continua e o fluxo fica para ela (fechá-lo agora travaria).
            for fluxo, thr in ((proc.stdout, self._thr_out), (proc.stderr, self._thr_err)):
                if fluxo and not (thr and thr.is_alive()):
                    try:
                        fluxo.close()
                    except (OSError, ValueError):
                        pass
        self._proc = None