"""Um processo `codex app-server` quente para assistente, ações e doutor (só texto)."""

from __future__ import annotations

import threading
import time
from typing import Callable, Optional

from .. import erros
from . import codex, conta, mensagens, processo, sessao
from .evento import TIMEOUT_FILA, FimTurno


class MotorUtilitario:
    def __init__(self, ocioso: float = 300.0):
        self._ocioso = ocioso
        self._lock = threading.Lock()
        self._proc: Optional[processo.ProcessoLinhas] = None
        self._params_ref: Optional[sessao.ParametrosSessao] = None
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

    def _garantir_processo(self, params: sessao.ParametrosSessao) -> processo.ProcessoLinhas:
        if self._proc and self._proc.aberta:
            return self._proc
        if self._proc:
            self._proc.fechar()
        argv = list(params.programa) + ["app-server"]
        self._proc = processo.ProcessoLinhas(params, argv)
        self._proc.abrir()
        if self._proc._proc and self._proc._proc.poll() is not None:
            try:
                self._proc._levantar_morte()
            except sessao.ProtocoloIndisponivel:
                self.fechar()
                raise
        codex.handshake_codex(self._proc)
        self._params_ref = params
        return self._proc

    def completar(
        self,
        params: sessao.ParametrosSessao,
        pedido: str,
        ao_texto: Optional[Callable[[str], None]] = None,
    ) -> sessao.Resultado:
        with self._lock:
            self._cancelar_timer()
            proc = self._garantir_processo(params)
            gestor = mensagens.GestorMensagensAgente()
            texto_vivo = ""
            uso = None
            modelo = None
            limites = None
            thread_id = None

            def processar(msg: dict):
                nonlocal texto_vivo, uso, modelo, limites
                method = msg.get("method")
                if not method:
                    return None
                prm = msg.get("params") or {}
                if method == "account/rateLimits/updated":
                    rl = prm.get("rateLimits") or prm
                    if isinstance(rl, dict):
                        limites = conta.normalizar_snapshot_rate_limits(rl)
                    return FimTurno.CONTINUAR
                if method == "item/agentMessage/delta":
                    item_id = prm.get("itemId") or ""
                    delta = prm.get("delta") or ""
                    texto_vivo = gestor.delta(item_id, delta)
                    if ao_texto:
                        ao_texto(texto_vivo)
                    return FimTurno.CONTINUAR
                if method == "item/completed":
                    item = prm.get("item") or {}
                    if item.get("type") == "agentMessage":
                        iid = item.get("id") or ""
                        gestor.item_concluido(iid, text=item.get("text") or "", phase=item.get("phase"))
                if method == "thread/tokenUsage/updated":
                    uso_raw = prm.get("tokenUsage") or prm
                    parte = next(
                        (uso_raw[k] for k in ("total", "last") if isinstance(uso_raw.get(k), dict)),
                        uso_raw,
                    )
                    uso = {
                        "tokens_entrada": int(parte.get("inputTokens") or 0),
                        "tokens_saida": int(parte.get("outputTokens") or 0),
                    }
                if method == "turn/completed":
                    return FimTurno.COMPLETO
                if method == "error":
                    err = prm.get("error") or {}
                    if not prm.get("willRetry"):
                        msg_e = err.get("message") if isinstance(err, dict) else str(err)
                        raise erros.ErroServidor(rede_redigir(msg_e), provedor=params.provedor)
                return FimTurno.CONTINUAR

            base = codex.SessaoCodex(params)
            base._proc = proc
            tparams = base._params_thread_base()
            resultado = proc.pedir("thread/start", tparams, timeout=15)
            base._aplicar_thread(resultado)
            thread_id = base.sessao_id
            modelo = base._modelo
            _, esforco = base._validar_modelo_esforco()
            turn_p = {
                "threadId": base._thread_id,
                "input": [{"type": "text", "text": pedido, "text_elements": []}],
            }
            if esforco:
                turn_p["effort"] = esforco
            proc.pedir("turn/start", turn_p, timeout=10)

            em_turno = True
            fim_turno = FimTurno.CONTINUAR
            inicio = time.monotonic()
            while em_turno and proc.aberta:
                if params.cancel_check:
                    try:
                        params.cancel_check()
                    except Exception:
                        self.fechar()
                        raise
                if time.monotonic() - inicio > params.timeout_total:
                    self.fechar()
                    raise erros.ErroRede(
                        f"O {params.nome} demorou demais para responder.",
                        provedor=params.provedor,
                    )
                msg = proc.consumir(timeout=0.05)
                if msg is TIMEOUT_FILA:
                    continue
                if msg is None:
                    break
                if isinstance(msg, dict) and "method" in msg and "id" in msg:
                    req_id = msg["id"]
                    proc.responder_erro(req_id, -32601, "not supported")
                    continue
                fim_turno = processar(msg) or FimTurno.CONTINUAR
                if fim_turno == FimTurno.COMPLETO:
                    em_turno = False
                    break

            texto_final = gestor.texto_final() or texto_vivo
            self._agendar_fechamento()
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


def rede_redigir(msg: str) -> str:
    from .. import rede

    return rede.redigir(msg or "")[:400]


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