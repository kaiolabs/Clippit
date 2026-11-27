"""Spawn do programa, NDJSON por stdio e laço de espera com timeouts."""

from __future__ import annotations

import json
import os
import queue
import select
import subprocess
import threading
import time
from typing import Any, Callable, Optional

from .. import erros, programas, rede
from . import classificar

_LIMITE_LINHA = 4 * 1024 * 1024
_LIMITE_STDERR = 64 * 1024
_POLL = 0.25
_TEMPO_PARADA = 3.0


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


def _ler_stderr(proc, partes: list, parar: threading.Event):
    try:
        assert proc.stderr is not None
        while not parar.is_set():
            chunk = proc.stderr.read(512)
            if not chunk:
                break
            partes.append(chunk)
            if sum(len(p) for p in partes) > _LIMITE_STDERR:
                break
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
        self._stderr: list = []
        self._parar_leitores = threading.Event()
        self._thr_out: Optional[threading.Thread] = None
        self._thr_err: Optional[threading.Thread] = None
        self._proximo_rpc = 1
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
        return rede.redigir("".join(self._stderr))

    def marcar_evento(self) -> None:
        self._ultimo_evento = time.monotonic()

    def _encaminhar(self, msg: dict) -> None:
        # Respostas JSON-RPC vão direto para `pedir()`; o resto fica na fila do turno.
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
        self._thr_out = threading.Thread(target=_ler_stdout, args=(self._proc, self, self._parar_leitores),
                                         daemon=True)
        self._thr_err = threading.Thread(target=_ler_stderr, args=(self._proc, self._stderr, self._parar_leitores),
                                          daemon=True)
        self._thr_out.start()
        self._thr_err.start()
        self.marcar_evento()

    def escrever(self, obj: dict) -> None:
        if self._fechado or self._proc is None or self._proc.stdin is None:
            return
        linha = json.dumps(obj, ensure_ascii=False) + "\n"
        with self._lock_escrita:
            try:
                self._proc.stdin.write(linha)
                self._proc.stdin.flush()
            except OSError:
                pass

    def notificar(self, method: str, params: Optional[dict] = None) -> None:
        msg = {"method": method}
        if params is not None:
            msg["params"] = params
        self.escrever(msg)

    def pedir(self, method: str, params: dict, timeout: float = 30.0) -> dict:
        rpc_id = self._proximo_rpc
        self._proximo_rpc += 1
        evento = threading.Event()
        with self._lock_pendentes:
            self._pendentes[rpc_id] = {"evento": evento, "resultado": None, "erro": None}
        self.escrever({"id": rpc_id, "method": method, "params": params})
        if not evento.wait(timeout):
            with self._lock_pendentes:
                self._pendentes.pop(rpc_id, None)
            raise erros.ErroRede(
                f"O {self.params.nome} demorou demais para responder.",
                provedor=self.params.provedor,
            )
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

    def consumir(self, timeout: float = 0.0) -> Optional[dict]:
        try:
            return self._fila.get(timeout=timeout if timeout > 0 else None)
        except queue.Empty:
            return "__timeout__"

    def processar_ciclo(
        self,
        *,
        ao_mudar: Callable,
        passos: list,
        texto_parcial: str,
        pensando: bool,
        em_turno: Callable[[], bool],
        processar: Callable[[dict], Optional[str]],
    ) -> Optional[str]:
        """Retorna 'aprovacao', 'completo', 'interrompido' ou None para continuar."""
        inicio_turno = time.monotonic()
        texto = texto_parcial
        pens = pensando

        def publicar():
            ao_mudar(passos, pens, texto)

        while em_turno() and not self._fechado:
            if self._interromper.is_set():
                return "interrompido"
            if self.params.cancel_check:
                try:
                    self.params.cancel_check()
                except Exception:
                    self.fechar()
                    raise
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
                    texto = self.stderr_texto()
                    espec = classificar.classificar_saida(
                        texto, provedor=self.params.provedor, dica_login=self.params.dica_login
                    )
                    if espec:
                        self.fechar()
                        raise espec
                    self.fechar()
                    raise classificar.erro_servidor(
                        texto, provedor=self.params.provedor, nome=self.params.nome
                    )
                break
            msg = self.consumir(timeout=_POLL)
            if msg == "__timeout__":
                continue
            if msg is None:
                break
            if isinstance(msg, dict) and msg.get("_erro") == "linha_grande":
                self.fechar()
                raise erros.ErroServidor(f"O {self.params.nome} mandou uma resposta enorme.", provedor=self.params.provedor)
            self.marcar_evento()
            resultado = processar(msg)
            if resultado == "aprovacao":
                return "aprovacao"
            if resultado == "completo":
                return "completo"
            if resultado and resultado.startswith("texto:"):
                texto = resultado[6:]
                publicar()
            elif resultado == "pensando:on":
                pens = True
                publicar()
            elif resultado == "pensando:off":
                pens = False
                publicar()
            elif resultado == "atualizar":
                publicar()
        if self._proc and self._proc.poll() is not None:
            espec = classificar.classificar_saida(
                self.stderr_texto(), provedor=self.params.provedor, dica_login=self.params.dica_login
            )
            if espec:
                raise espec
        return None

    def fechar(self) -> None:
        if self._fechado:
            return
        self._fechado = True
        self._parar_leitores.set()
        proc = self._proc
        if proc:
            for fluxo in (proc.stdin, proc.stdout, proc.stderr):
                if fluxo:
                    try:
                        fluxo.close()
                    except OSError:
                        pass
            if proc.poll() is None:
                programas.matar_grupo(proc)
            try:
                proc.wait(timeout=_TEMPO_PARADA)
            except subprocess.TimeoutExpired:
                programas.matar_grupo(proc)
        self._proc = None
        if self._thr_out:
            self._thr_out.join(timeout=2)
        if self._thr_err:
            self._thr_err.join(timeout=2)