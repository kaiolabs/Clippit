"""Sessão com Claude Code em stream-json e controle por stdio."""

from __future__ import annotations

import json
import threading
from typing import Callable, Optional

from .. import base, erros
from ..adaptadores import cli_modelos
from . import acesso, classificar, passos, processo, sessao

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


class SessaoClaude(sessao.SessaoAgente):
    def __init__(self, params: sessao.ParametrosSessao):
        self.params = params
        self._proc: Optional[processo.ProcessoLinhas] = None
        self._passos = passos.RegistroPassos()
        self._texto = ""
        self._texto_final = ""
        self._uso: Optional[dict] = None
        self._modelo: Optional[str] = None
        self._pensando = False
        self._aprovacao: Optional[sessao.Aprovacao] = None
        self._pedido_ctrl: Optional[dict] = None
        self._em_turno = False
        self._req_n = 0
        self._pendentes_ctrl: dict = {}
        self._lock_ctrl = threading.Lock()
        self._ferramentas_abertas: dict = {}

    @property
    def aberta(self) -> bool:
        return self._proc is not None and self._proc.aberta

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
        esforco = base.esforco_valido(self.params.esforco)
        return modelo, esforco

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
        self._proc.escrever(
            {"type": "control_request", "request_id": req_id, "request": corpo}
        )
        if not evento.wait(timeout):
            with self._lock_ctrl:
                self._pendentes_ctrl.pop(req_id, None)
            raise erros.ErroRede(
                f"O {self.params.nome} demorou demais para responder.",
                provedor=self.params.provedor,
            )
        with self._lock_ctrl:
            caixa = self._pendentes_ctrl.pop(req_id, None)
        if not caixa or caixa.get("resposta") is None:
            raise erros.ErroServidor(f"O {self.params.nome} respondeu de forma inesperada.", provedor=self.params.provedor)
        return caixa["resposta"]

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

    def _iniciar(self) -> None:
        if self._proc and self._proc.aberta:
            return
        self._proc = processo.ProcessoLinhas(
            self.params, self._argv(), interceptar=self._resolver_controle
        )
        self._proc.abrir()
        self._pedir_controle("initialize")

    def _detalhe_aprovacao(self, pedido: dict) -> str:
        nome = pedido.get("tool_name") or ""
        entrada = pedido.get("input") or {}
        if nome == "Bash":
            return str(entrada.get("command") or entrada)
        if nome in _EDIT_TOOLS:
            return str(entrada.get("file_path") or entrada.get("path") or entrada)
        return json.dumps(entrada, ensure_ascii=False)[:2000]

    def _resposta_permissao(self, decisao: str, pedido: dict) -> dict:
        req_id = self._pedido_ctrl.get("request_id")
        nome = self.params.nome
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

    def _processar(self, msg: dict) -> Optional[str]:
        if self._resolver_controle(msg):
            return None
        tipo = msg.get("type")
        if tipo == "control_request":
            req = msg.get("request") or {}
            sub = req.get("subtype")
            if sub == "interrupt":
                self._em_turno = False
                return "completo"
            if sub == "can_use_tool":
                tool = req.get("tool_name") or ""
                if tool == "AskUserQuestion":
                    self._proc.escrever(self._resposta_permissao("negar", req))
                    return "atualizar"
                self._pedido_ctrl = msg
                ferr, tit = _mapear_ferramenta(tool)
                self._aprovacao = sessao.nova_aprovacao(
                    _tipo_aprovacao(tool),
                    f"O {self.params.nome} quer {tit.lower()}",
                    self._detalhe_aprovacao(req),
                )
                self._proc.set_aprovacao(True)
                return "aprovacao"
            return None
        if tipo == "stream_event":
            evento = msg.get("event") or {}
            delta = evento.get("delta") or {}
            if delta.get("type") == "text_delta":
                parte = delta.get("text") or ""
                self._texto += parte
                return f"texto:{self._texto}"
            if delta.get("type") == "thinking_delta":
                return "pensando:on"
            return None
        if tipo == "assistant":
            blocos = (msg.get("message") or {}).get("content") or []
            for bloco in blocos:
                if isinstance(bloco, dict) and bloco.get("type") == "tool_use":
                    tid = bloco.get("id") or ""
                    nome = bloco.get("name") or ""
                    ferr, tit = _mapear_ferramenta(nome)
                    det = ""
                    entrada = bloco.get("input") or {}
                    if nome == "Bash":
                        det = str(entrada.get("command") or "")
                    self._passos.iniciar(tid, ferr, tit, det)
                    self._ferramentas_abertas[tid] = nome
            return "atualizar"
        if tipo == "user":
            blocos = (msg.get("message") or {}).get("content") or []
            for bloco in blocos:
                if isinstance(bloco, dict) and bloco.get("type") == "tool_result":
                    tid = bloco.get("tool_use_id") or ""
                    erro = bloco.get("is_error")
                    cont = bloco.get("content") or ""
                    if isinstance(cont, list):
                        cont = " ".join(
                            (c.get("text") or "") for c in cont if isinstance(c, dict)
                        )
                    estado = "erro" if erro else "feito"
                    resumo = passos.truncar(str(cont), 140, quebrar_palavra=False)
                    self._passos.concluir(tid, estado=estado, resumo=resumo)
            return "atualizar"
        if tipo == "system":
            sub = msg.get("subtype") or (msg.get("message") or {}).get("subtype")
            if sub == "init":
                dados = msg.get("message") or msg
                self._modelo = dados.get("model") or self._modelo
            return None
        if tipo == "result":
            sub = msg.get("subtype") or ""
            if sub.startswith("error"):
                texto = msg.get("result") or msg.get("error") or ""
                espec = classificar.classificar_saida(
                    str(texto), provedor=self.params.provedor, dica_login=self.params.dica_login
                )
                if espec:
                    raise espec
                raise classificar.erro_servidor(str(texto), provedor=self.params.provedor, nome=self.params.nome)
            if msg.get("is_error"):
                texto = msg.get("result") or ""
                espec = classificar.classificar_saida(
                    str(texto), provedor=self.params.provedor, dica_login=self.params.dica_login
                )
                if espec:
                    raise espec
                raise classificar.erro_servidor(str(texto), provedor=self.params.provedor, nome=self.params.nome)
            self._texto_final = str(msg.get("result") or self._texto)
            uso = msg.get("usage") or {}
            self._uso = {
                "tokens_entrada": int(uso.get("input_tokens") or uso.get("inputTokens") or 0),
                "tokens_saida": int(uso.get("output_tokens") or uso.get("outputTokens") or 0),
            }
            self._em_turno = False
            return "completo"
        return None

    def _drenar_restantes(self) -> None:
        if not self._proc:
            return
        for _ in range(80):
            msg = self._proc.consumir(timeout=0.02)
            if msg in (None, "__timeout__"):
                break
            if not isinstance(msg, dict):
                continue
            self._processar(msg)

    def _enviar_mensagem(self, texto: str) -> None:
        assert self._proc
        self._proc.escrever(
            {
                "type": "user",
                "parent_tool_use_id": None,
                "session_id": "",
                "message": {"role": "user", "content": [{"type": "text", "text": texto}]},
            }
        )

    def _rodar_turno(self, texto: str, ao_mudar: Callable) -> sessao.Resultado:
        try:
            self._iniciar()
            self._passos = passos.RegistroPassos()
            self._texto = ""
            self._texto_final = ""
            self._aprovacao = None
            self._pedido_ctrl = None
            self._em_turno = True
            self._enviar_mensagem(texto)

            while self._em_turno:
                fim = self._proc.processar_ciclo(
                    ao_mudar=ao_mudar,
                    passos=self._passos.passos,
                    texto_parcial=self._texto,
                    pensando=self._pensando,
                    em_turno=lambda: self._em_turno,
                    processar=self._processar,
                )
                if fim == "aprovacao":
                    return sessao.Resultado(
                        fim="aprovacao",
                        texto=self._texto,
                        aprovacao=self._aprovacao,
                        passos=list(self._passos.passos),
                        uso=self._uso,
                        modelo=self._modelo,
                    )
                if fim in ("completo", "interrompido") or not self._em_turno:
                    break
            self._drenar_restantes()
            texto_out = (self._texto_final or self._texto).strip()
            return sessao.Resultado(
                fim="completo",
                texto=texto_out,
                aprovacao=None,
                passos=list(self._passos.passos),
                uso=self._uso,
                modelo=self._modelo,
            )
        finally:
            if self._aprovacao is None:
                self.fechar()

    def enviar(self, texto: str, ao_mudar: Callable) -> sessao.Resultado:
        try:
            return self._rodar_turno(texto, ao_mudar)
        except erros.ErroProvedor:
            self.fechar()
            raise
        except Exception:
            self.fechar()
            raise

    def responder(self, aprovacao_id: str, decisao: str, ao_mudar: Callable) -> sessao.Resultado:
        if self._aprovacao is None or self._aprovacao.id != aprovacao_id:
            raise ValueError("Aprovação desconhecida.")
        if decisao not in {o["id"] for o in self._aprovacao.opcoes}:
            raise ValueError("Opção de aprovação inválida.")
        if not self._proc or not self._pedido_ctrl:
            raise ValueError("Aprovação desconhecida.")
        try:
            pedido = self._pedido_ctrl.get("request") or {}
            self._proc.escrever(self._resposta_permissao(decisao, pedido))
            self._proc.set_aprovacao(False)
            self._aprovacao = None
            self._pedido_ctrl = None
            self._em_turno = True
            while self._em_turno:
                fim = self._proc.processar_ciclo(
                    ao_mudar=ao_mudar,
                    passos=self._passos.passos,
                    texto_parcial=self._texto,
                    pensando=self._pensando,
                    em_turno=lambda: self._em_turno,
                    processar=self._processar,
                )
                if fim == "aprovacao":
                    return sessao.Resultado(
                        fim="aprovacao",
                        texto=self._texto,
                        aprovacao=self._aprovacao,
                        passos=list(self._passos.passos),
                        uso=self._uso,
                        modelo=self._modelo,
                    )
                if fim in ("completo", "interrompido") or not self._em_turno:
                    break
            self._drenar_restantes()
            texto_out = (self._texto_final or self._texto).strip()
            res = sessao.Resultado(
                fim="completo",
                texto=texto_out,
                aprovacao=None,
                passos=list(self._passos.passos),
                uso=self._uso,
                modelo=self._modelo,
            )
            self.fechar()
            return res
        except erros.ErroProvedor:
            self.fechar()
            raise
        except Exception:
            self.fechar()
            raise

    def interromper(self) -> None:
        if self._proc:
            self._proc.interromper()
            try:
                self._pedir_controle("interrupt", timeout=3)
            except erros.ErroProvedor:
                pass
            self._em_turno = False

    def fechar(self) -> None:
        if self._proc:
            self._proc.fechar()
            self._proc = None
        self._em_turno = False
        self._aprovacao = None