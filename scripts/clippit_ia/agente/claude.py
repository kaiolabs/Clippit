"""Sessão com Claude Code em stream-json e controle por stdio."""

from __future__ import annotations

import hashlib
import json
import os
import tempfile
import threading
import time
import uuid
from typing import Callable, Optional

from .. import base, erros
from ..adaptadores import cli_modelos
from ..ferramentas_clippit import nome_qualificado
from . import acesso, arquivos, classificar, conta_claude, passos, processo, sessao, sessao_processo
from .evento import TIMEOUT_FILA, EfeitoEvento, FimTurno

_ACAO_ARQUIVO = {"Write": "salvo", "Edit": "editado", "MultiEdit": "editado", "NotebookEdit": "editado"}
_EDIT_TOOLS = frozenset(_ACAO_ARQUIVO)
_RUN_DIR = os.environ.get("XDG_RUNTIME_DIR", "")


def _hash_mcp(mcp: Optional[dict]) -> str:
    if not mcp:
        return ""
    partes = []
    for nome in sorted(mcp):
        bloco = mcp[nome] or {}
        cmd = str(bloco.get("command") or "")
        args = bloco.get("args") or []
        partes.append(f"{nome}:{cmd}:{'|'.join(str(a) for a in args)}")
    return hashlib.sha1("|".join(partes).encode()).hexdigest()[:12]


def _argv_acesso(acesso_nivel: str, somente_texto: bool = False) -> list:
    if somente_texto:
        return ["--permission-mode", "default", "--permission-prompts", "none"]
    if acesso_nivel == acesso.LEITURA:
        return ["--permission-mode", "default", "--permission-prompts", "none"]
    if acesso_nivel == acesso.EDICOES:
        return ["--permission-mode", "acceptEdits", "--permission-prompt-tool", "stdio"]
    if acesso_nivel == acesso.AUTOMATICO:
        return ["--permission-mode", "auto", "--permission-prompt-tool", "stdio"]
    if acesso_nivel == acesso.TOTAL:
        return ["--dangerously-skip-permissions"]
    return ["--permission-mode", "default", "--permission-prompt-tool", "stdio"]


def _pasta_mcp() -> str:
    if _RUN_DIR:
        pasta = os.path.join(_RUN_DIR, "clippit-correct")
        try:
            os.makedirs(pasta, mode=0o700, exist_ok=True)
            return pasta
        except OSError:
            pass
    return tempfile.mkdtemp(prefix="clippit-mcp-")


def argv_conta_enxuto(programa: list) -> list:
    return list(programa) + [
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--setting-sources",
        "",
        "--disable-slash-commands",
        "--tools",
        "",
        "--permission-mode",
        "default",
        "--permission-prompts",
        "none",
    ]


def ler_plano_initialize(proc: processo.ProcessoLinhas, timeout: float = 10.0) -> tuple:
    """Faz `initialize` e devolve `(plano, logado)` sem expor conta/e-mail."""
    req_id = "conta_init"
    evento = threading.Event()
    resposta: dict = {}

    def interceptar(msg: dict) -> bool:
        if msg.get("type") != "control_response":
            return False
        resp = msg.get("response") or {}
        if resp.get("request_id") != req_id:
            return False
        resposta["corpo"] = resp.get("response") or {}
        evento.set()
        return True

    proc._interceptar = interceptar
    proc.escrever(
        {"type": "control_request", "request_id": req_id, "request": {"subtype": "initialize"}}
    )
    proc.esperar_evento(evento, timeout)
    proc._interceptar = None
    return conta_claude.plano_e_login_do_initialize(resposta.get("corpo") or {})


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


def _nome_ferramenta_mcp(tool: str) -> str:
    if tool.startswith("mcp__"):
        partes = tool.split("__")
        if len(partes) >= 3:
            return partes[-1]
    return tool


class SessaoClaude(sessao_processo.SessaoProcesso):
    def __init__(self, params: sessao.ParametrosSessao):
        super().__init__(params)
        self._texto_final_str = ""
        self._pedido_ctrl: Optional[dict] = None
        self._req_n = 0
        self._pendentes_ctrl: dict = {}
        self._lock_ctrl = threading.Lock()
        self._inicializado = False
        self._session_id: Optional[str] = None
        self._session_id_mem: Optional[str] = None
        self._retomou_valor: Optional[bool] = None
        self._limites_turno: Optional[dict] = None
        self._mcp_arquivo: Optional[str] = None
        self._mcp_dir_temp: Optional[str] = None
        self._usar_retomar: str = ""
        self._session_id_fixo: Optional[str] = None
        self._acesso_pedido: str = ""
        self._resume_pendente_verificar = False
        self._arquivos_do_turno: dict = {}  # id da ferramenta -> (ação, caminho) até o resultado dela chegar

    @property
    def assinatura(self) -> str:
        modelo, esforco = self._validar_modelo_esforco()
        nivel = acesso.acesso_valido(
            self.params.acesso,
            {"agente": {"formato": "claude-controle", "acessos": list(acesso.ACESSOS)}},
        )
        cwd = (self.params.cwd or "").strip() or os.path.expanduser("~")
        enx = "enxuto" if self.params.enxuto else "completo"
        persist = "persistente" if self.params.persistente else "efemera"
        modo = "texto" if self.params.somente_texto else "agente"
        return "|".join(
            [
                self.params.provedor,
                modelo or "padrao",
                esforco or "",
                nivel,
                cwd,
                enx,
                _hash_mcp(self.params.mcp if not self.params.somente_texto else None),
                persist,
                modo,
            ]
        )

    @property
    def sessao_id(self) -> Optional[str]:
        return self._session_id or self._session_id_mem

    @property
    def retomou(self) -> Optional[bool]:
        return self._retomou_valor

    def _extras_resultado(self) -> dict:
        return {"sessao_id": self.sessao_id, "limites": self._limites_turno}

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
        self._acesso_pedido = nivel
        argv = list(self.params.programa) + [
            "-p",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--verbose",
            "--include-partial-messages",
        ]
        if self.params.enxuto:
            argv += ["--setting-sources", "", "--strict-mcp-config", "--disable-slash-commands"]
        # Modo completo (`agente_completo`): sem `--setting-sources`, vale o padrão do Claude Code (usuário, projeto
        # e local) — é o que a pessoa espera de um "Claude Code completo" (CLAUDE.md e configurações do projeto).
        if not self.params.somente_texto:
            if self.params.mcp and self._mcp_arquivo:
                argv += ["--mcp-config", self._mcp_arquivo]
            liberadas = self.params.liberadas or ()
            for nome in liberadas:
                argv += ["--allowedTools", nome_qualificado(nome)]
        if self.params.somente_texto:
            argv += ["--tools", ""]
        argv += _argv_acesso(nivel, self.params.somente_texto)
        retomar = (self._usar_retomar or "").strip()
        if retomar and not self.params.somente_texto:
            argv += ["--resume", retomar]
        elif self.params.persistente and self._session_id_fixo and not retomar:
            argv += ["--session-id", self._session_id_fixo]
        elif not self.params.persistente:
            argv += ["--no-session-persistence"]
        if modelo:
            argv += ["--model", modelo]
        if esforco:
            argv += ["--effort", esforco]
        if self.params.instrucoes:
            argv += ["--append-system-prompt", self.params.instrucoes]
        return argv

    def _preparar_mcp_arquivo(self) -> None:
        self._limpar_mcp_arquivo()
        if self.params.somente_texto or not self.params.mcp:
            return
        pasta = _pasta_mcp()
        if pasta.startswith(tempfile.gettempdir()):
            self._mcp_dir_temp = pasta
        nome = f"mcp-{uuid.uuid4().hex}.json"
        caminho = os.path.join(pasta, nome)
        corpo = {"mcpServers": {}}
        for srv, bloco in self.params.mcp.items():
            ent: dict = {
                "command": bloco.get("command"),
                "args": list(bloco.get("args") or []),
            }
            env = bloco.get("env")
            if env:
                ent["env"] = dict(env)
            corpo["mcpServers"][srv] = ent
        with open(caminho, "w", encoding="utf-8") as f:
            json.dump(corpo, f, ensure_ascii=False)
        os.chmod(caminho, 0o600)
        self._mcp_arquivo = caminho

    def _limpar_mcp_arquivo(self) -> None:
        if self._mcp_arquivo:
            try:
                os.unlink(self._mcp_arquivo)
            except OSError:
                pass
            self._mcp_arquivo = None
        if self._mcp_dir_temp:
            try:
                os.rmdir(self._mcp_dir_temp)
            except OSError:
                pass
            self._mcp_dir_temp = None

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

    def _confere_modo_automatico(self, corpo_init: dict) -> None:
        if self._acesso_pedido != acesso.AUTOMATICO:
            return
        modo = conta_claude.modo_de_permissao_do_initialize(corpo_init)
        if modo and modo != "auto":
            raise sessao.NivelIndisponivel(
                "O modo automático do Claude Code não está disponível nesta conta ou modelo. "
                "Escolha outro acesso em Configurações → Inteligência artificial → Nuvem e assinaturas.",
                provedor=self.params.provedor,
            )

    def _processar_init_sistema(self, dados: dict) -> None:
        self._modelo = dados.get("model") or self._modelo
        sid = dados.get("session_id") or dados.get("sessionId")
        if sid:
            self._session_id = str(sid)
            self._session_id_mem = self._session_id
        modo = conta_claude.modo_de_permissao_do_initialize(dados)
        if self._acesso_pedido == acesso.AUTOMATICO and modo and modo != "auto":
            raise sessao.NivelIndisponivel(
                "O modo automático do Claude Code não está disponível nesta conta ou modelo. "
                "Escolha outro acesso em Configurações → Inteligência artificial → Nuvem e assinaturas.",
                provedor=self.params.provedor,
            )
        servidores = dados.get("mcp_servers") or dados.get("mcpServers") or []
        if isinstance(servidores, dict):
            servidores = list(servidores.values())
        for srv in servidores:
            if not isinstance(srv, dict):
                continue
            nome = srv.get("name") or ""
            status = str(srv.get("status") or "").lower()
            if nome == "clippit" and status in ("failed", "error"):
                motivo = srv.get("error") or srv.get("message") or status
                self._passos.adicionar(
                    passos.passo_info(
                        "Ferramentas do Clippit",
                        f"As ferramentas do Clippit não subiram: {passos.truncar(str(motivo), 120)}",
                    )
                )

    def _garantir_processo(self) -> None:
        if self._proc and self._proc.aberta:
            return
        self._preparar_mcp_arquivo()
        self._proc = processo.ProcessoLinhas(self.params, self._argv(), interceptar=self._resolver_controle)
        self._proc.abrir()
        if self._proc._proc and self._proc._proc.poll() is not None:
            self._proc._levantar_morte()
        self._inicializado = False

    def _saudavel(self) -> bool:
        return bool(self._proc and self._proc.aberta and self._inicializado)

    def _enviar_mensagem_usuario(self, texto: str) -> None:
        assert self._proc
        self._proc.escrever(
            {
                "type": "user",
                "parent_tool_use_id": None,
                "session_id": self._session_id or "",
                "message": {"role": "user", "content": [{"type": "text", "text": texto}]},
            }
        )

    def _inicializar_sessao(self) -> None:
        try:
            resp = self._pedir_controle("initialize", timeout=10)
        except erros.ErroProvedor:
            if self._usar_retomar:
                return
            raise
        corpo = resp.get("response") or {}
        if self._usar_retomar and corpo.get("resumeFailed"):
            return
        self._confere_modo_automatico(corpo)
        self._inicializado = True

    def _cair_para_sessao_nova(self, texto: str) -> None:
        self._retomou_valor = False
        self._usar_retomar = ""
        texto_turno = self._reserva or texto
        if not self._session_id_fixo and self.params.persistente:
            self._session_id_fixo = str(uuid.uuid4())
        self.fechar()
        self._garantir_processo()
        self._inicializar_sessao()
        if not self._inicializado:
            raise erros.ErroServidor(
                f"Não foi possível iniciar o {self.params.nome}.",
                provedor=self.params.provedor,
            )
        self._enviar_mensagem_usuario(texto_turno)

    def _preparar_turno(self, texto: str) -> None:
        self._texto_final_str = ""
        self._pedido_ctrl = None
        self._limites_turno = None
        self._uso = None  # numa sessão quente o uso do turno anterior não pode ser contado de novo
        self._resume_pendente_verificar = False
        self._arquivos_do_turno = {}

        if self._saudavel():
            self._enviar_mensagem_usuario(texto)
            return

        if self._proc and not self._proc.aberta:
            self.fechar()

        self._retomou_valor = None
        retomar_id = (self.params.retomar or "").strip()
        self._usar_retomar = retomar_id
        if not self._session_id_fixo and self.params.persistente and not retomar_id:
            self._session_id_fixo = str(uuid.uuid4())

        texto_turno = texto
        self._garantir_processo()
        self._inicializar_sessao()

        if retomar_id:
            if not self._inicializado or (self._proc and not self._proc.aberta):
                self._cair_para_sessao_nova(self._reserva or texto)
                return
            self._retomou_valor = True
            self._resume_pendente_verificar = True
        elif not self._inicializado:
            raise erros.ErroServidor(
                f"Não foi possível iniciar o {self.params.nome}.",
                provedor=self.params.provedor,
            )
        self._enviar_mensagem_usuario(texto_turno)

    def _detalhe_aprovacao(self, pedido: dict) -> str:
        nome = pedido.get("tool_name") or ""
        entrada = pedido.get("input") or {}
        if nome == "AskUserQuestion":
            return ""
        if nome in _EDIT_TOOLS:
            return passos.detalhe_edicao_aprovacao(nome, entrada)
        return passos.detalhe_ferramenta_claude(nome, entrada)

    def _resposta_permissao(self, decisao: str, pedido: dict) -> dict:
        req_id = (self._pedido_ctrl or {}).get("request_id")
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

    def _ferramenta_liberada(self, tool: str) -> bool:
        if not tool.startswith("mcp__clippit__"):
            return False
        nome = _nome_ferramenta_mcp(tool)
        return nome in set(self.params.liberadas or ())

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
                self._processar_init_sistema(dados)
            return EfeitoEvento(publicar=True)
        if tipo == "rate_limit_event":
            self._limites_turno = conta_claude.normalizar_snapshot_limites_claude(msg)
            return EfeitoEvento(publicar=True)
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
            if self._ferramenta_liberada(tool):
                self._proc.escrever(self._resposta_permissao("permitir", req))
                nome = _nome_ferramenta_mcp(tool)
                self._passos.adicionar(passos.passo_info(f"Usou {nome}", "Ferramenta liberada nesta conversa."))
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
                entrada = bloco.get("input") or {}
                if nome in _ACAO_ARQUIVO:
                    self._arquivos_do_turno[tid] = (_ACAO_ARQUIVO[nome], passos.caminho_da_entrada_claude(entrada))
                ferr, tit = _mapear_ferramenta(nome)
                det = passos.detalhe_ferramenta_claude(nome, entrada)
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
                acao, caminho = self._arquivos_do_turno.pop(tid, ("", ""))
                arq = arquivos.arquivo(caminho, acao, base=self._cwd_turno()) if acao and not erro else None
                if arq:
                    self._passos.anexar_arquivos(tid, [arq])
        return EfeitoEvento(publicar=True, ferramenta_concluiu=True)

    def _falha_retomada(self, texto_erro: str) -> bool:
        t = (texto_erro or "").lower()
        return "no conversation" in t or "conversation not found" in t or "não encontr" in t

    def _resultado(self, msg: dict) -> EfeitoEvento:
        if msg.get("session_id"):
            self._session_id = str(msg["session_id"])
            self._session_id_mem = self._session_id
        sub = msg.get("subtype") or ""
        if sub.startswith("error") or msg.get("is_error"):
            texto = str(msg.get("result") or msg.get("error") or "")
            if self._resume_pendente_verificar and self._falha_retomada(texto):
                self._resume_pendente_verificar = False
                reserva = self._reserva or ""
                self._cair_para_sessao_nova(reserva or texto)
                self._em_turno = True
                return EfeitoEvento()
            espec = classificar.classificar_saida(
                texto, provedor=self.params.provedor, dica_login=self.params.dica_login
            )
            if espec:
                raise espec
            raise classificar.erro_servidor(texto, provedor=self.params.provedor, nome=self.params.nome)
        self._resume_pendente_verificar = False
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
        if not self._proc:
            return
        self._proc.interromper()
        if not self._proc.aberta:
            self.fechar()
            return
        try:
            self._pedir_controle("interrupt", timeout=3)
        except erros.ErroProvedor:
            self.fechar()
            return
        if self._em_turno:
            fim = time.monotonic() + 3.0
            while self._em_turno and time.monotonic() < fim and self._proc.aberta:
                msg = self._proc.consumir(timeout=0.1)
                if msg is None:
                    break
                if msg is TIMEOUT_FILA:
                    continue
                if isinstance(msg, dict):
                    try:
                        self._processar_evento(msg)
                    except erros.ErroProvedor:
                        self.fechar()
                        return
            if self._em_turno or not self._proc.aberta:
                self.fechar()
                return
        self._em_turno = False

    def fechar(self) -> None:
        if self._session_id:
            self._session_id_mem = self._session_id
        self._session_id = None
        self._inicializado = False
        self._limpar_mcp_arquivo()
        super().fechar()