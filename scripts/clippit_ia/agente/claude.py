"""Sessão com Claude Code em stream-json e controle por stdio."""

from __future__ import annotations

import json
import threading
from typing import Callable, Optional

from .. import base, erros
from ..adaptadores import cli_modelos
from . import acesso, classificar, passos, processo, sessao, sessao_processo
from .evento import EfeitoEvento, FimTurno

_EDIT_TOOLS = frozenset({"Edit", "Write", "MultiEdit", "NotebookEdit"})


def _argv_acesso(acesso_nivel: str) -> list:
    if acesso_nivel == acesso.LEITURA:
        return ["--permission-mode", "default", "--permission-prompts", "none"]
    if acesso_nivel == acesso.EDICOES:
        return ["--permission-mode", "acceptEdits", "--permission-prompt-tool", "stdio"]
    if acesso_nivel == acesso.TOTAL:
        return ["--dangerously-skip-permissions"]
    return ["--permission-mode", "default", "--permission-prompt-tool", "stdio"]


def _mapear_ferramenta(nome: str) -> tuple:
    if nome == "Bash":
        return "comando", "Rodando comando"
    if nome == "Read":
        return "arquivo", "Lendo arquivo"
    if nome in _EDIT_TOOLS:
        return "arquivo", "Editando arquivo"
    if nome in ("Glob", "Grep", "LS"):
        return "busca", "Procurando"
    if nome in ("WebSearch", "WebFetch"):
        return "web", "Pesquisando na web"
    if nome.startswith("mcp__"):
        partes = nome.split("__")
        srv = partes[1] if len(partes) > 2 else "MCP"
        return "mcp", f"Usando {srv}"
    if nome in ("Task", "Agent"):
        return "agente", "Subagente"
    return "ferramenta", f"Usando {nome}"


def _tipo_aprovacao(tool_name: str) -> str:
    if tool_name == "Bash":
        return "comando"
    if tool_name in _EDIT_TOOLS:
        return "edicao"
    return "ferramenta"


def titulo_aprovacao(programa: str, ferramenta: str) -> str:
    """"O Claude Code quer rodar um comando": o título do passo é gerúndio ("Rodando comando") e não encaixa
    depois de "quer", então o cartão tem o próprio verbo no infinitivo."""
    if ferramenta == "Bash":
        acao = "rodar um comando"
    elif ferramenta == "Read":
        acao = "ler um arquivo"
    elif ferramenta in _EDIT_TOOLS:
        acao = "editar um arquivo"
    elif ferramenta in ("Glob", "Grep", "LS"):
        acao = "procurar arquivos"
    elif ferramenta == "WebSearch":
        acao = "pesquisar na internet"
    elif ferramenta == "WebFetch":
        acao = "abrir uma página da internet"
    elif ferramenta in ("Task", "Agent"):
        acao = "usar um subagente"
    elif ferramenta.startswith("mcp__"):
        acao = f"usar a ferramenta {ferramenta.split('__')[-1] or ferramenta}"
    else:
        acao = f"usar a ferramenta {ferramenta or 'desconhecida'}"
    return f"O {programa} quer {acao}"


class SessaoClaude(sessao_processo.SessaoProcesso):
    def __init__(self, params: sessao.ParametrosSessao):
        super().__init__(params)
        self._texto_final_str = ""
        self._pedido_ctrl: Optional[dict] = None
        self._req_n = 0
        self._pendentes_ctrl: dict = {}
        self._lock_ctrl = threading.Lock()

    def _validar_modelo_esforco(self) -> tuple:
        modelo = (self.params.modelo or "").strip()
        if modelo and modelo != "padrao":
            if not cli_modelos.ID_MODELO.match(modelo):
                raise erros.ErroConfiguracao(
                    f"O nome do modelo para o Claude Code não é válido: {modelo[:60]!r}.",
                    provedor=self.params.provedor,
                )
        else:
            modelo = ""
        return modelo, base.esforco_valido(self.params.esforco)

    def _argv(self) -> list:
        modelo, esforco = self._validar_modelo_esforco()
        nivel = acesso.acesso_valido(
            self.params.acesso,
            {"agente": {"formato": "claude-controle", "acessos": list(acesso.ACESSOS)}},
        )
        argv = (
            list(self.params.programa)
            + [
                "-p",
                "--input-format",
                "stream-json",
                "--output-format",
                "stream-json",
                "--verbose",
                "--include-partial-messages",
                "--no-session-persistence",
                "--setting-sources",
                "user",
            ]
            + _argv_acesso(nivel)
        )
        if modelo:
            argv += ["--model", modelo]
        if esforco:
            argv += ["--effort", esforco]
        if self.params.instrucoes:
            argv += ["--append-system-prompt", self.params.instrucoes]
        return argv

    def _texto_final(self) -> str:
        return (self._texto_final_str or self._texto_vivo).strip()

    def _resolver_controle(self, msg: dict) -> bool:
        if msg.get("type") != "control_response":
            return False
        resp = msg.get("response") or {}
        req_id = resp.get("request_id")
        if not req_id:
            return False
        with self._lock_ctrl:
            caixa = self._pendentes_ctrl.get(req_id)
            if caixa:
                caixa["resposta"] = resp
                caixa["evento"].set()
        return True

    def _pedir_controle(self, subtype: str, extra: Optional[dict] = None, timeout: float = 30.0) -> dict:
        assert self._proc
        self._req_n += 1
        req_id = f"req_{self._req_n}"
        evento = threading.Event()
        with self._lock_ctrl:
            self._pendentes_ctrl[req_id] = {"evento": evento, "resposta": None}
        corpo = {"subtype": subtype}
        if extra:
            corpo.update(extra)
        self._proc.escrever({"type": "control_request", "request_id": req_id, "request": corpo})
        try:
            self._proc.esperar_evento(evento, timeout)
        except erros.ErroProvedor:
            with self._lock_ctrl:
                self._pendentes_ctrl.pop(req_id, None)
            raise
        with self._lock_ctrl:
            caixa = self._pendentes_ctrl.pop(req_id, None)
        if not caixa or caixa.get("resposta") is None:
            raise erros.ErroServidor(f"O {self.params.nome} respondeu de forma inesperada.", provedor=self.params.provedor)
        return caixa["resposta"]

    def _garantir_processo(self) -> None:
        if self._proc and self._proc.aberta:
            return
        self._proc = processo.ProcessoLinhas(self.params, self._argv(), interceptar=self._resolver_controle)
        self._proc.abrir()
        if self._proc._proc and self._proc._proc.poll() is not None:
            self._proc._levantar_morte()

    def _preparar_turno(self, texto: str) -> None:
        self.fechar()
        self._texto_final_str = ""
        self._pedido_ctrl = None
        self._garantir_processo()
        self._pedir_controle("initialize", timeout=10)
        self._proc.escrever(
            {
                "type": "user",
                "parent_tool_use_id": None,
                "session_id": "",
                "message": {"role": "user", "content": [{"type": "text", "text": texto}]},
            }
        )

    def _detalhe_aprovacao(self, pedido: dict) -> str:
        nome = pedido.get("tool_name") or ""
        entrada = pedido.get("input") or {}
        if nome == "AskUserQuestion":
            return ""
        if nome in _EDIT_TOOLS:
            return passos.detalhe_edicao_aprovacao(nome, entrada)
        return passos.detalhe_ferramenta_claude(nome, entrada)

    def _resposta_permissao(self, decisao: str, pedido: dict) -> dict:
        req_id = self._pedido_ctrl.get("request_id")
        entrada = pedido.get("input") or {}
        tool_id = pedido.get("tool_use_id")
        base_resp = {
            "type": "control_response",
            "response": {
                "subtype": "success",
                "request_id": req_id,
                "response": {},
            },
        }
        if pedido.get("subtype") == "can_use_tool" and pedido.get("tool_name") == "AskUserQuestion":
            base_resp["response"]["response"] = {
                "behavior": "deny",
                "message": "Não há como perguntar aqui: faça a pergunta em texto na resposta e pare.",
            }
            if tool_id:
                base_resp["response"]["response"]["toolUseID"] = tool_id
            return base_resp
        if decisao == "negar":
            base_resp["response"]["response"] = {
                "behavior": "deny",
                "message": "A pessoa negou este pedido.",
            }
            if tool_id:
                base_resp["response"]["response"]["toolUseID"] = tool_id
            return base_resp
        allow = {"behavior": "allow", "updatedInput": entrada}
        if tool_id:
            allow["toolUseID"] = tool_id
        if decisao == "sessao":
            sugestoes = pedido.get("permission_suggestions") or []
            allow["updatedPermissions"] = [
                {**s, "destination": "session"} for s in sugestoes if isinstance(s, dict)
            ]
        base_resp["response"]["response"] = allow
        return base_resp

    def _apos_aprovacao(self, decisao: str) -> None:
        if not self._proc or not self._pedido_ctrl:
            raise ValueError("Aprovação desconhecida.")
        pedido = self._pedido_ctrl.get("request") or {}
        self._proc.escrever(self._resposta_permissao(decisao, pedido))
        self._pedido_ctrl = None

    def responder(self, aprovacao_id: str, decisao: str, ao_mudar: Callable) -> sessao.Resultado:
        if not self._proc or not self._pedido_ctrl:
            raise ValueError("Aprovação desconhecida.")
        return super().responder(aprovacao_id, decisao, ao_mudar)

    def _processar_evento(self, msg: dict) -> EfeitoEvento:
        if self._resolver_controle(msg):
            return EfeitoEvento()
        tipo = msg.get("type")
        if tipo == "control_request":
            return self._processar_controle(msg)
        if tipo == "stream_event":
            evento = msg.get("event") or {}
            delta = evento.get("delta") or {}
            if delta.get("type") == "text_delta":
                parte = delta.get("text") or ""
                self._texto_ref[0] = self._texto_ref[0] + parte
                return EfeitoEvento(texto_vivo=self._texto_ref[0], publicar=True)
            if delta.get("type") == "thinking_delta":
                return EfeitoEvento(pensando=True, publicar=True)
            return EfeitoEvento()
        if tipo == "assistant":
            return self._assistant(msg)
        if tipo == "user":
            return self._tool_results(msg)
        if tipo == "system":
            sub = msg.get("subtype") or (msg.get("message") or {}).get("subtype")
            if sub == "init":
                dados = msg.get("message") or msg
                self._modelo = dados.get("model") or self._modelo
            return EfeitoEvento()
        if tipo == "result":
            return self._resultado(msg)
        return EfeitoEvento()

    def _processar_controle(self, msg: dict) -> EfeitoEvento:
        req = msg.get("request") or {}
        sub = req.get("subtype")
        if sub == "interrupt":
            if self._interrompido_por_nos:
                self._em_turno = False
                return EfeitoEvento(fim=FimTurno.COMPLETO)
            self._em_turno = False
            raise erros.ErroServidor("O Claude Code interrompeu o turno.", provedor=self.params.provedor)
        if sub == "can_use_tool":
            tool = req.get("tool_name") or ""
            if tool == "AskUserQuestion":
                self._proc.escrever(self._resposta_permissao("negar", req))
                return EfeitoEvento(publicar=True)
            self._pedido_ctrl = msg
            self._aprovacao = sessao.nova_aprovacao(
                _tipo_aprovacao(tool),
                titulo_aprovacao(self.params.nome, tool),
                self._detalhe_aprovacao(req),
            )
            self._proc.set_aprovacao(True)
            return EfeitoEvento(fim=FimTurno.APROVACAO)
        return EfeitoEvento()

    def _assistant(self, msg: dict) -> EfeitoEvento:
        usou_ferramenta = False
        blocos = (msg.get("message") or {}).get("content") or []
        for bloco in blocos:
            if isinstance(bloco, dict) and bloco.get("type") == "tool_use":
                usou_ferramenta = True
                tid = bloco.get("id") or ""
                nome = bloco.get("name") or ""
                ferr, tit = _mapear_ferramenta(nome)
                det = passos.detalhe_ferramenta_claude(nome, bloco.get("input") or {})
                self._passos.iniciar(tid, ferr, tit, det)
        if usou_ferramenta:
            self._texto_ref[0] = ""
            return EfeitoEvento(texto_vivo="", publicar=True, ferramenta_iniciou=True)
        return EfeitoEvento(publicar=True)

    def _tool_results(self, msg: dict) -> EfeitoEvento:
        for bloco in (msg.get("message") or {}).get("content") or []:
            if isinstance(bloco, dict) and bloco.get("type") == "tool_result":
                tid = bloco.get("tool_use_id") or ""
                erro = bloco.get("is_error")
                cont = bloco.get("content") or ""
                if isinstance(cont, list):
                    cont = " ".join((c.get("text") or "") for c in cont if isinstance(c, dict))
                estado = "erro" if erro else "feito"
                resumo = passos.resumo_tool(str(cont))
                self._passos.concluir(tid, estado=estado, resumo=resumo)
        return EfeitoEvento(publicar=True, ferramenta_concluiu=True)

    def _resultado(self, msg: dict) -> EfeitoEvento:
        sub = msg.get("subtype") or ""
        if sub.startswith("error") or msg.get("is_error"):
            texto = msg.get("result") or msg.get("error") or ""
            espec = classificar.classificar_saida(
                str(texto), provedor=self.params.provedor, dica_login=self.params.dica_login
            )
            if espec:
                raise espec
            raise classificar.erro_servidor(str(texto), provedor=self.params.provedor, nome=self.params.nome)
        self._texto_final_str = str(msg.get("result") or self._texto_ref[0])
        uso = msg.get("usage") or {}
        self._uso = {
            "tokens_entrada": int(uso.get("input_tokens") or uso.get("inputTokens") or 0),
            "tokens_saida": int(uso.get("output_tokens") or uso.get("outputTokens") or 0),
        }
        self._em_turno = False
        return EfeitoEvento(fim=FimTurno.COMPLETO)

    def interromper(self) -> None:
        self._interrompido_por_nos = True
        if self._proc:
            self._proc.interromper()
            try:
                self._pedir_controle("interrupt", timeout=3)
            except erros.ErroProvedor:
                pass
            self._em_turno = False