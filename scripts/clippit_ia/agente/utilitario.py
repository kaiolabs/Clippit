"""Um processo `codex app-server` quente para assistente, ações, doutor e Corretor (só texto)."""

from __future__ import annotations

import threading
import time
from typing import Callable, Optional

from .. import erros
from . import classificar, codex, conta, mensagens, processo, sessao
from .evento import TIMEOUT_FILA, FimTurno


def _erro_de_falha(texto: str, params: sessao.ParametrosSessao) -> erros.ErroProvedor:
    """O erro do Codex (notificação `error` ou turno `failed`) na forma que a pessoa lê: pede login, limite de uso…"""
    espec = classificar.classificar_saida(texto, provedor=params.provedor, dica_login=params.dica_login)
    return espec or classificar.erro_servidor(texto, provedor=params.provedor, nome=params.nome)


def _assinatura_processo(params: sessao.ParametrosSessao) -> tuple:
    """O que, mudando, exige outro processo: o programa e o ambiente em que ele roda."""
    ambiente = params.ambiente
    return (tuple(params.programa), None if ambiente is None else tuple(sorted(ambiente.items())))


class MotorUtilitario:
    def __init__(self, ocioso: float = 300.0):
        self._ocioso = ocioso
        self._lock = threading.Lock()
        self._proc: Optional[processo.ProcessoLinhas] = None
        self._params_ref: Optional[sessao.ParametrosSessao] = None
        self._assinatura: Optional[tuple] = None
        self._timer: Optional[threading.Timer] = None

    def _cancelar_timer(self) -> None:
        if self._timer:
            self._timer.cancel()
            self._timer = None

    def _agendar_fechamento(self) -> None:
        self._cancelar_timer()
        if self._ocioso > 0:
            self._timer = threading.Timer(self._ocioso, self._fechar_por_ocioso)
            self._timer.daemon = True
            self._timer.start()

    def _fechar_por_ocioso(self) -> None:
        with self._lock:
            self.fechar()

    def fechar(self) -> None:
        self._cancelar_timer()
        if self._proc:
            self._proc.fechar()
            self._proc = None
        self._params_ref = None
        self._assinatura = None

    def _garantir_processo(self, params: sessao.ParametrosSessao) -> processo.ProcessoLinhas:
        assinatura = _assinatura_processo(params)
        if self._proc and self._proc.aberta and assinatura == self._assinatura:
            return self._proc
        if self._proc:
            self.fechar()  # morreu, ou a pessoa mudou o programa/ambiente: começa outro
        proc = processo.ProcessoLinhas(params, list(params.programa) + ["app-server"])
        self._proc = proc
        try:
            proc.abrir()
            if proc._proc and proc._proc.poll() is not None:
                proc._levantar_morte()
            codex.handshake_codex(proc)
        except BaseException:
            self.fechar()
            raise
        self._params_ref = params
        self._assinatura = assinatura
        return proc

    def completar(
        self,
        params: sessao.ParametrosSessao,
        pedido: str,
        ao_texto: Optional[Callable[[str], None]] = None,
    ) -> sessao.Resultado:
        with self._lock:
            self._cancelar_timer()
            try:
                return self._completar(params, pedido, ao_texto)
            except (erros.ErroRede, sessao.ProtocoloIndisponivel):
                self.fechar()  # travado, ou não fala o protocolo: o processo não serve mais
                raise
            except erros.ErroProvedor:
                if self._proc is not None and not self._proc.aberta:
                    self.fechar()
                raise
            except BaseException:
                # Cancelamento (o `Cancelled` do servidor é BaseException) ou saída no meio do turno: o Codex
                # continuaria trabalhando (e gastando a assinatura) para ninguém.
                self.fechar()
                raise
            finally:
                if self._proc is not None:
                    self._agendar_fechamento()

    def _completar(
        self,
        params: sessao.ParametrosSessao,
        pedido: str,
        ao_texto: Optional[Callable[[str], None]],
    ) -> sessao.Resultado:
        proc = self._garantir_processo(params)
        proc.params = params  # o cancelamento e o nome nas mensagens são deste pedido, não do que abriu o processo

        base = codex.SessaoCodex(params)
        base._proc = proc
        resultado = proc.pedir("thread/start", base._params_thread_base(), timeout=15)
        base._aplicar_thread(resultado)
        thread_id = base.sessao_id
        modelo = base._modelo
        _, esforco = base._validar_modelo_esforco()

        gestor = mensagens.GestorMensagensAgente()
        texto_vivo = ""
        uso = None
        uso_base = None
        limites = None

        def processar(msg: dict):
            nonlocal texto_vivo, uso, uso_base, limites
            method = msg.get("method")
            if not method:
                return None
            prm = msg.get("params") or {}
            if prm.get("threadId") and thread_id and prm["threadId"] != thread_id:
                return FimTurno.CONTINUAR  # sobra de outra conversa deste mesmo processo
            if method == "account/rateLimits/updated":
                rl = prm.get("rateLimits") or prm
                if isinstance(rl, dict):
                    limites = conta.normalizar_snapshot_rate_limits(rl)
                return FimTurno.CONTINUAR
            if method == "item/agentMessage/delta":
                texto_vivo = gestor.delta(prm.get("itemId") or "", prm.get("delta") or "")
                if ao_texto:
                    ao_texto(texto_vivo)
                return FimTurno.CONTINUAR
            if method == "item/completed":
                item = prm.get("item") or {}
                if item.get("type") == "agentMessage":
                    gestor.item_concluido(item.get("id") or "", text=item.get("text") or "", phase=item.get("phase"))
                return FimTurno.CONTINUAR
            if method == "thread/tokenUsage/updated":
                uso, uso_base = conta.uso_do_turno(prm.get("tokenUsage") or prm, uso_base)
                return FimTurno.CONTINUAR
            if method == "turn/completed":
                turno = prm.get("turn") or prm
                estado = str(turno.get("status") or "completed").lower()
                if estado == "failed":
                    err = turno.get("error") or {}
                    texto_erro = err.get("message") if isinstance(err, dict) else str(err or "")
                    raise _erro_de_falha(texto_erro or "O turno terminou com falha.", params)
                if estado == "interrupted":
                    raise erros.ErroServidor(f"O {params.nome} interrompeu a resposta.", provedor=params.provedor)
                return FimTurno.COMPLETO
            if method == "error":
                err = prm.get("error") or {}
                if not prm.get("willRetry"):
                    raise _erro_de_falha(err.get("message") if isinstance(err, dict) else str(err), params)
            return FimTurno.CONTINUAR

        turno_params = {
            "threadId": base._thread_id,
            "input": [{"type": "text", "text": pedido, "text_elements": []}],
        }
        if esforco:
            turno_params["effort"] = esforco
        proc.pedir("turn/start", turno_params, timeout=10)

        completo = False
        inicio = time.monotonic()
        ultimo_sinal = inicio
        while proc.aberta:
            if params.cancel_check:
                params.cancel_check()  # levanta para cancelar (BaseException: `completar` fecha o processo)
            agora = time.monotonic()
            if agora - inicio > params.timeout_total:
                raise erros.ErroRede(f"O {params.nome} demorou demais para responder.", provedor=params.provedor)
            if params.timeout_inatividade and agora - ultimo_sinal > params.timeout_inatividade:
                raise erros.ErroRede(f"O {params.nome} parou de responder.", provedor=params.provedor)
            msg = proc.consumir(timeout=0.05)
            if msg is TIMEOUT_FILA:
                if proc._proc is not None and proc._proc.poll() is not None and proc._fila.empty():
                    proc._levantar_morte()  # morreu no meio: erro de verdade, não uma resposta vazia
                continue
            if msg is None:
                break
            ultimo_sinal = time.monotonic()
            if isinstance(msg, dict) and "method" in msg and "id" in msg:
                proc.responder_erro(msg["id"], -32601, "not supported")
                continue
            if processar(msg) == FimTurno.COMPLETO:
                completo = True
                break

        if not completo:
            raise sessao.ProtocoloIndisponivel(
                f"O {params.nome} fechou antes de terminar a resposta.", provedor=params.provedor
            )
        texto_final = gestor.texto_final() or texto_vivo
        return sessao.Resultado(
            fim="completo",
            texto=texto_final.strip(),
            aprovacao=None,
            passos=[],
            uso=uso,
            modelo=modelo,
            sessao_id=thread_id,
            limites=limites,
        )


_motor_global: Optional[MotorUtilitario] = None
_motor_lock = threading.Lock()


def motor_global() -> MotorUtilitario:
    global _motor_global
    with _motor_lock:
        if _motor_global is None:
            _motor_global = MotorUtilitario()
        return _motor_global


def fechar_global() -> None:
    global _motor_global
    with _motor_lock:
        if _motor_global is not None:
            _motor_global.fechar()
            _motor_global = None
