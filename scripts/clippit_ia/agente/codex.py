"""Sessão com `codex app-server` (JSON-RPC por linha no stdio)."""

from __future__ import annotations

import hashlib
import json
import os
import re
import time
import tomllib
from typing import Callable, Optional

from .. import base, erros, rede
from ..adaptadores import cli_modelos
from . import acesso, arquivos, classificar, conta, mensagens, passos, processo, sessao, sessao_processo
from .evento import TIMEOUT_FILA, EfeitoEvento, FimTurno

_CLIPPIT_SHARE = os.path.join(os.path.expanduser("~"), ".local", "share", "clippit")


def handshake_codex(proc: processo.ProcessoLinhas) -> None:
    proc.pedir(
        "initialize",
        {
            "clientInfo": {"name": "clippit", "title": "Clippit", "version": "0.0.0"},
            "capabilities": {"experimentalApi": True},
        },
        timeout=10,
    )
    proc.notificar("initialized")


def _codex_home(ambiente: Optional[dict]) -> str:
    env = ambiente if ambiente is not None else os.environ
    return (env.get("CODEX_HOME") or os.path.join(env.get("HOME") or os.path.expanduser("~"), ".codex"))


def _nomes_mcp_pessoal(ambiente: Optional[dict]) -> list:
    caminho = os.path.join(_codex_home(ambiente), "config.toml")
    try:
        with open(caminho, "rb") as f:
            dados = tomllib.load(f)
        servidores = dados.get("mcp_servers") or {}
        if isinstance(servidores, dict):
            return [str(k) for k in servidores if k != "clippit"]
    except OSError:
        pass
    except Exception:
        pass
    return []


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


def montar_config_codex(params: sessao.ParametrosSessao) -> Optional[dict]:
    """O `config` do thread (o mesmo que `-c` na linha de comando).

    Modo enxuto (o padrão): desliga o que a pessoa configurou no Codex e que o Clippit não usa (plugins, ganchos,
    memórias, apps, navegador, os MCPs pessoais) — é o que mais pesa na primeira resposta. Com `agente_completo` tudo
    isso continua valendo, MAS as ferramentas do Clippit (o MCP `clippit`) vão do mesmo jeito: sem elas o agente
    perderia justamente a integração com o Clippit."""
    cfg: dict = {}
    if params.enxuto:
        cfg["features"] = {
            "plugins": False,
            "hooks": False,
            "memories": False,
            "apps": False,
            "browser_use": False,
            "computer_use": False,
        }
        cfg["memories"] = {
            "generate_memories": False,
            "use_memories": False,
        }
    mcp_cfg: dict = {}
    if params.enxuto:
        # Também no pedido só de texto: os MCPs pessoais não servem a ele e as ferramentas deles entram no prompt.
        for nome in _nomes_mcp_pessoal(params.ambiente):
            mcp_cfg[nome] = {"enabled": False}
    if not params.somente_texto and params.mcp:
        for nome, bloco in params.mcp.items():
            mcp_cfg[nome] = dict(bloco)
    if mcp_cfg:
        cfg["mcp_servers"] = mcp_cfg
    return cfg or None


def _politica_thread(nivel: str, somente_texto: bool) -> tuple:
    if somente_texto:
        return "never", "read-only", "user"
    if nivel == acesso.LEITURA:
        return "never", "read-only", "user"
    if nivel == acesso.TOTAL:
        return "never", "danger-full-access", "user"
    if nivel == acesso.AUTOMATICO:
        return "on-request", "workspace-write", "auto_review"
    return "on-request", "read-only", "user"


def _sandbox_tipo(sandbox) -> str:
    if isinstance(sandbox, dict):
        return (sandbox.get("type") or "").lower()
    if isinstance(sandbox, str):
        return sandbox.lower().replace("-", "").replace("_", "")
    return ""


def _norm_ap(a) -> str:
    return str(a or "").lower()


def _norm_sb(sandbox_raw) -> str:
    t = _sandbox_tipo(sandbox_raw)
    mapa = {
        "readonly": "read-only",
        "dangerfullaccess": "danger-full-access",
        "workspacewrite": "workspace-write",
    }
    if t in mapa:
        return mapa[t]
    return str(sandbox_raw).lower().replace("_", "-") if isinstance(sandbox_raw, str) else t


def _confere_politica(pedido: tuple, resultado: dict) -> None:
    approval_pedido, sandbox_pedido, reviewer_pedido = pedido
    approval = resultado.get("approvalPolicy")
    sandbox_raw = resultado.get("sandbox")
    reviewer = resultado.get("approvalsReviewer")
    if approval is None and isinstance(resultado.get("thread"), dict):
        thread = resultado["thread"]
        approval = thread.get("approvalPolicy")
        sandbox_raw = sandbox_raw or thread.get("sandbox")
        reviewer = reviewer or thread.get("approvalsReviewer")

    approval_ok = _norm_ap(approval) == _norm_ap(approval_pedido)
    sb_ok = _norm_sb(sandbox_raw) == _norm_sb(sandbox_pedido)

    mais_permissiva = False
    if approval_pedido == "on-request" and _norm_ap(approval) == "never" and sandbox_pedido == "read-only":
        mais_permissiva = True
    if sandbox_pedido == "read-only" and "danger" in _norm_sb(sandbox_raw):
        mais_permissiva = True
    if sandbox_pedido == "read-only" and "workspace" in _norm_sb(sandbox_raw):
        mais_permissiva = True

    reviewer_ok = True
    if reviewer_pedido == "auto_review" and _norm_ap(reviewer) != "auto_review":
        reviewer_ok = False

    if mais_permissiva or not approval_ok or not sb_ok:
        raise sessao.ProtocoloIndisponivel(
            "O Codex devolveu permissões diferentes do que você escolheu. Atualize o Codex ou use outro nível.",
            provedor=None,
        )
    if not reviewer_ok:
        # A aprovação e o sandbox estão como pedidos e só a revisão automática não foi aceita: falta o nível (o
        # modo automático), não o protocolo. O Codex continua servindo num nível em que a pessoa aprova tudo.
        raise sessao.NivelIndisponivel(
            "O modo automático não está disponível no Codex deste computador (a revisão automática não foi aceita).",
            provedor=None,
        )


def _garantir_cwd(cwd: str) -> str:
    cwd = (cwd or "").strip() or os.path.expanduser("~")
    try:
        base_share = os.path.realpath(_CLIPPIT_SHARE)
        destino = os.path.realpath(cwd)
        if destino == base_share or destino.startswith(base_share + os.sep):
            os.makedirs(destino, mode=0o700, exist_ok=True)
    except OSError:
        pass
    return cwd


def _titulo_thread(pergunta: str) -> str:
    palavras = re.findall(r"\S+", (pergunta or "").strip())[:6]
    titulo = "Clippit · " + " ".join(palavras)
    return titulo[:60]


# Itens do protocolo que não viram passo: raciocínio e bastidores (o `agentMessage` tem tratamento próprio). Todo
# outro tipo, inclusive os que ainda não existem, aparece como passo: um trecho mudo deixa a tela parada.
_ITENS_SILENCIOSOS = frozenset(
    {
        "userMessage",
        "reasoning",
        "hookPrompt",
        "functionCallOutput",
        "plan",
        "subAgentActivity",
        "enteredReviewMode",
        "exitedReviewMode",
    }
)
_TIPOS_CONHECIDOS = (
    "agentMessage",
    "commandExecution",
    "fileChange",
    "mcpToolCall",
    "webSearch",
    "dynamicToolCall",
    "imageGeneration",
    "imageView",
    "sleep",
    "contextCompaction",
    "collabAgentToolCall",
    *_ITENS_SILENCIOSOS,
)
_TIPOS_CANONICOS = {passos.normalizar_status(tipo): tipo for tipo in _TIPOS_CONHECIDOS}


def _tipo_do_item(item: dict) -> str:
    """O `type` do item no jeito camelCase do protocolo (aceita também `image_generation` e afins)."""
    tipo = str(item.get("type") or "").strip()
    return _TIPOS_CANONICOS.get(passos.normalizar_status(tipo), tipo)


def _item_sem_blob(item: dict) -> dict:
    """O item sem o PNG em base64 (`result`, megabytes) que o `imageGeneration` traz: a imagem já está no disco."""
    if _tipo_do_item(item) != "imageGeneration":
        return item
    return {chave: valor for chave, valor in item.items() if chave != "result"}


def _duracao_legivel(milissegundos) -> str:
    try:
        segundos = float(milissegundos) / 1000.0
    except (TypeError, ValueError):
        return ""
    return f"{segundos:.1f} s" if segundos else ""


def _dados_do_passo(tipo: str, item: dict) -> Optional[tuple]:
    """(ferramenta, título, detalhe) do passo que um item mostra; None para os que não aparecem."""
    if tipo in _ITENS_SILENCIOSOS:
        return None
    if tipo == "commandExecution":
        comando = passos.comando_legivel(item.get("command") or "")
        return "comando", "Rodando comando", passos.texto_passo(comando)
    if tipo == "fileChange":
        return "arquivo", "Editando arquivos", passos.caminhos_mudanca(item.get("changes"))
    if tipo == "mcpToolCall":
        servidor = item.get("server") or item.get("serverName") or "MCP"
        return "mcp", f"Usando {servidor}", item.get("tool") or item.get("toolName") or ""
    if tipo == "webSearch":
        return "web", "Pesquisando na web", item.get("query") or ""
    if tipo == "dynamicToolCall":
        args = item.get("arguments")
        detalhe = passos.texto_passo(json.dumps(args, ensure_ascii=False) if args else "")
        return "ferramenta", f"Usando {item.get('tool') or 'ferramenta'}", detalhe
    if tipo == "imageGeneration":
        titulo = "Editando imagem" if item.get("inputImages") else "Gerando imagem"
        return "imagem", titulo, passos.texto_passo(item.get("revisedPrompt") or "")
    if tipo == "imageView":
        caminho = item.get("path") or ""
        return "imagem", "Olhando imagem", os.path.basename(caminho) or caminho
    if tipo == "sleep":
        return "espera", "Aguardando", _duracao_legivel(item.get("durationMs"))
    if tipo == "contextCompaction":
        return "info", "Compactando a conversa", ""
    if tipo == "collabAgentToolCall":
        pedido = passos.texto_passo(item.get("prompt") or "")
        return "agente", "Subagente", ": ".join(parte for parte in (str(item.get("tool") or ""), pedido) if parte)
    return "ferramenta", f"Usando {tipo or 'ferramenta'}", ""


def _estado_do_item(tipo: str, item: dict) -> tuple:
    """(estado, resumo) de um item que terminou."""
    status = item.get("status")
    if tipo == "commandExecution":
        saida = passos.saida_para_resumo(str(item.get("aggregatedOutput") or item.get("output") or ""))
        return passos.concluir_execucao(status, item.get("exitCode"), saida)
    if tipo == "fileChange":
        return passos.concluir_arquivo(status)
    if tipo == "imageGeneration":
        return passos.concluir_imagem(status, item.get("failure"))
    return passos.concluir_mcp(status, item.get("error") or "")


def _arquivos_do_item(tipo: str, item: dict, base: str) -> list:
    """Os arquivos que o item deixou no disco: o que o `fileChange` mexeu e a imagem salva pelo Codex."""
    if tipo == "fileChange":
        return arquivos.de_mudancas(item.get("changes"), base=base)
    if tipo == "imageGeneration":
        salva = arquivos.arquivo(item.get("savedPath") or "", "gerado", base=base)
        return [salva] if salva else []
    return []


class SessaoCodex(sessao_processo.SessaoProcesso):
    def __init__(self, params: sessao.ParametrosSessao):
        super().__init__(params)
        self._thread_id: Optional[str] = None
        self._thread_id_mem: Optional[str] = None
        self._turn_id: Optional[str] = None
        self._mensagens = mensagens.GestorMensagensAgente()
        self._itens: dict = {}
        self._pedido_srv: Optional[dict] = None
        self._politica: Optional[tuple] = None
        self._parar_pergunta = False
        self._retomou_valor: Optional[bool] = None
        self._limites_turno: Optional[dict] = None
        self._uso_base: Optional[tuple] = None

    @property
    def assinatura(self) -> str:
        modelo, esforco = self._validar_modelo_esforco()
        nivel = acesso.acesso_valido(
            self.params.acesso,
            {"agente": {"formato": "codex-app-server", "acessos": list(acesso.ACESSOS)}},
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
        return self._thread_id or self._thread_id_mem

    @property
    def retomou(self) -> Optional[bool]:
        return self._retomou_valor

    def _extras_resultado(self) -> dict:
        return {"sessao_id": self.sessao_id, "limites": self._limites_turno}

    def _argv(self) -> list:
        return list(self.params.programa) + ["app-server"]

    def _validar_modelo_esforco(self) -> tuple:
        modelo = (self.params.modelo or "").strip()
        if modelo and modelo != "padrao":
            if not cli_modelos.ID_MODELO.match(modelo):
                raise erros.ErroConfiguracao(
                    f"O nome do modelo para o Codex não é válido: {modelo[:60]!r}.",
                    provedor=self.params.provedor,
                )
        else:
            modelo = ""
        return modelo, base.esforco_valido(self.params.esforco)

    def _texto_final(self) -> str:
        t = self._mensagens.texto_final()
        return t if t else self._texto_vivo

    def _saudavel(self) -> bool:
        return bool(self._proc and self._proc.aberta and self._thread_id)

    def _garantir_processo(self) -> None:
        if self._proc and self._proc.aberta:
            return
        self._proc = processo.ProcessoLinhas(self.params, self._argv())
        self._proc.abrir()
        if self._proc._proc and self._proc._proc.poll() is not None:
            self._proc._levantar_morte()
        handshake_codex(self._proc)

    def _params_thread_base(self) -> dict:
        modelo, _ = self._validar_modelo_esforco()
        nivel = acesso.acesso_valido(
            self.params.acesso,
            {"agente": {"formato": "codex-app-server", "acessos": list(acesso.ACESSOS)}},
        )
        self._politica = _politica_thread(nivel, self.params.somente_texto)
        approval, sandbox, reviewer = self._politica
        cwd = _garantir_cwd(self.params.cwd)
        params: dict = {
            "cwd": cwd,
            "approvalPolicy": approval,
            "sandbox": sandbox,
            "approvalsReviewer": reviewer,
            "ephemeral": not self.params.persistente,
            "serviceName": "clippit",
        }
        instrucoes = (self.params.instrucoes or "").strip()
        if self.params.somente_texto:
            if instrucoes:
                params["developerInstructions"] = instrucoes
        elif instrucoes:
            params["developerInstructions"] = instrucoes
        if modelo:
            params["model"] = modelo
        cfg = montar_config_codex(self.params)
        if cfg is not None:
            params["config"] = cfg
        return params

    def _aplicar_thread(self, resultado: dict) -> None:
        try:
            _confere_politica(self._politica, resultado)  # type: ignore
        except sessao.ProtocoloIndisponivel as e:
            e.provedor = self.params.provedor
            raise
        thread = resultado.get("thread") or {}
        self._thread_id = thread.get("id") or resultado.get("threadId")
        self._thread_id_mem = self._thread_id
        self._modelo = thread.get("model") or resultado.get("model")

    def _abrir_thread(self, titulo: str = "") -> None:
        assert self._proc
        params = self._params_thread_base()
        resultado = self._proc.pedir("thread/start", params, timeout=15)
        try:
            self._aplicar_thread(resultado)
        except sessao.ProtocoloIndisponivel:
            self.fechar()
            raise
        if self.params.persistente and self._thread_id and titulo:
            try:
                self._proc.pedir("thread/name/set", {"threadId": self._thread_id, "name": titulo}, timeout=5)
            except erros.ErroProvedor:
                pass

    def _retomar_thread(self) -> bool:
        assert self._proc
        thread_id = (self.params.retomar or "").strip()
        if not thread_id:
            return False
        params = self._params_thread_base()
        # `ephemeral` e `serviceName` só existem em `thread/start`: o `thread/resume` não os aceita.
        params.pop("ephemeral", None)
        params.pop("serviceName", None)
        params["threadId"] = thread_id
        params["excludeTurns"] = True
        try:
            resultado = self._proc.pedir("thread/resume", params, timeout=15)
        except erros.ErroProvedor:
            return False
        thread = resultado.get("thread") if isinstance(resultado.get("thread"), dict) else None
        if not thread and not resultado.get("threadId"):
            return False
        try:
            self._aplicar_thread(resultado)
        except sessao.ProtocoloIndisponivel:
            return False
        return bool(self._thread_id)

    def _iniciar_turno(self, texto: str) -> None:
        assert self._proc and self._thread_id
        _, esforco = self._validar_modelo_esforco()
        params = {
            "threadId": self._thread_id,
            "input": [{"type": "text", "text": texto, "text_elements": []}],
        }
        if esforco:
            params["effort"] = esforco
        self._proc.pedir("turn/start", params, timeout=10)

    def _preparar_turno(self, texto: str) -> None:
        self._mensagens = mensagens.GestorMensagensAgente()
        self._itens = {}
        self._pedido_srv = None
        self._parar_pergunta = False
        self._limites_turno = None
        self._uso_base = None  # o uso é contado a partir do total de antes deste turno
        self._uso = None  # numa sessão quente o uso do turno anterior não pode ser contado de novo

        if self._saudavel():
            self._iniciar_turno(texto)
            return

        if self._proc and not self._proc.aberta:
            self.fechar()

        texto_turno = texto
        self._retomou_valor = None
        retomar_id = (self.params.retomar or "").strip()

        self._garantir_processo()

        if retomar_id:
            self._retomou_valor = self._retomar_thread()
            if self._retomou_valor:
                texto_turno = texto
            else:
                texto_turno = self._reserva or texto
                self._abrir_thread(_titulo_thread(texto_turno))
        else:
            self._abrir_thread(_titulo_thread(texto))

        self._iniciar_turno(texto_turno)

    def _item_registrado(self, item_id: str) -> Optional[dict]:
        return self._itens.get(item_id)

    def _montar_aprovacao_comando(self, params: dict) -> str:
        cmd = params.get("command") or params.get("cmd") or ""
        item_id = params.get("itemId")
        if not cmd and item_id:
            item = self._item_registrado(item_id) or {}
            cmd = item.get("command") or ""
        cmd = passos.comando_legivel(cmd)
        cwd = params.get("cwd") or ""
        motivo = params.get("reason") or ""
        partes = [cmd]
        if cwd:
            partes.append(f"(pasta: {cwd})")
        if motivo:
            partes.append(motivo)
        return "\n".join(p for p in partes if p)

    def _montar_aprovacao_permissao(self, params: dict) -> str:
        linhas = []
        perms = params.get("permissions") or {}
        if isinstance(perms, dict):
            rede_extra = perms.get("network")
            if isinstance(rede_extra, dict) and rede_extra.get("enabled"):
                linhas.append("Acesso à rede (internet)")
            fs = perms.get("fileSystem")
            if isinstance(fs, dict):
                leitura = fs.get("read") or []
                escrita = fs.get("write") or []
                entradas = fs.get("entries") or []
                if leitura:
                    linhas.append("Ler pastas: " + ", ".join(str(p) for p in leitura[:5]))
                if escrita:
                    linhas.append("Escrever em pastas: " + ", ".join(str(p) for p in escrita[:5]))
                if entradas and not (leitura or escrita):
                    for e in entradas[:5]:
                        if isinstance(e, dict):
                            modo = e.get("access") or "?"
                            cam = e.get("path")
                            if isinstance(cam, dict):
                                cam = cam.get("path") or cam.get("pattern") or ""
                            linhas.append(f"{modo}: {cam}")
        motivo = params.get("reason") or ""
        if motivo:
            linhas.append(str(motivo))
        cwd = params.get("cwd") or ""
        if cwd and not linhas:
            linhas.append(f"Pasta de trabalho: {cwd}")
        return "\n".join(l for l in linhas if l) or "Permissões adicionais"

    def _montar_aprovacao_arquivo(self, params: dict) -> str:
        item_id = params.get("itemId")
        item = self._item_registrado(item_id) if item_id else {}
        caminhos = ""
        if item:
            caminhos = passos.caminhos_mudanca(item.get("changes") or item.get("paths"))
        grant = params.get("grantRoot") or ""
        motivo = params.get("reason") or ""
        linhas = [caminhos or grant, motivo]
        return "\n".join(l for l in linhas if l)

    def _detalhe_mcp(self, params: dict, meta: dict) -> str:
        linhas = []
        for item in meta.get("tool_params_display") or []:
            if not isinstance(item, dict):
                continue
            val = str(item.get("value") or "")
            val = passos.truncar(rede.redigir(val), 200)
            nome = item.get("display_name") or item.get("name") or ""
            if nome:
                linhas.append(f"{nome}: {val}")
            elif val:
                linhas.append(val)
        if not linhas:
            params_raw = meta.get("tool_params")
            if params_raw:
                linhas.append(passos.truncar(rede.redigir(json.dumps(params_raw, ensure_ascii=False)), 200))
        desc = meta.get("tool_description")
        if desc:
            linhas.insert(0, str(desc)[:200])
        return "\n".join(linhas) if linhas else ""

    def _mapear_aprovacao(self, method: str, params: dict) -> Optional[sessao.Aprovacao]:
        nome = self.params.nome
        if method == "item/commandExecution/requestApproval":
            return sessao.nova_aprovacao(
                "comando",
                f"O {nome} quer rodar um comando",
                self._montar_aprovacao_comando(params),
            )
        if method == "item/fileChange/requestApproval":
            return sessao.nova_aprovacao(
                "edicao",
                f"O {nome} quer editar um arquivo",
                self._montar_aprovacao_arquivo(params),
            )
        if method == "mcpServer/elicitation/request":
            schema = params.get("requestedSchema") or {}
            props = schema.get("properties") if isinstance(schema, dict) else None
            if isinstance(props, dict) and props:
                return None
            meta = params.get("_meta") or {}
            servidor = params.get("serverName") or params.get("mcpServer") or "MCP"
            ferramenta = meta.get("tool_name") or params.get("toolName") or "ferramenta"
            titulo = f"Usar a ferramenta {ferramenta} de {servidor}"
            detalhe = self._detalhe_mcp(params, meta if isinstance(meta, dict) else {})
            opcoes = list(sessao.OPCOES_APROVACAO)
            persist_lista = meta.get("persist") if isinstance(meta, dict) else None
            if not (isinstance(persist_lista, (list, tuple)) and "session" in persist_lista):
                opcoes = [o for o in opcoes if o["id"] != "sessao"]
            return sessao.nova_aprovacao("ferramenta", titulo, detalhe, opcoes=opcoes)
        if method == "item/permissions/requestApproval":
            return sessao.nova_aprovacao(
                "permissao",
                f"O {nome} pede permissões extras",
                self._montar_aprovacao_permissao(params),
                opcoes=sessao.OPCOES_APROVACAO,
            )
        return sessao.nova_aprovacao("ferramenta", f"O {nome} pede aprovação", str(params)[:2000])

    def _resposta_permissoes_extras(self, decisao: str) -> dict:
        params = (self._pedido_srv or {}).get("params") or {}
        if decisao == "negar":
            return {"permissions": {}, "scope": "turn"}
        pedido = params.get("permissions") or {}
        escopo = "session" if decisao == "sessao" else "turn"
        return {"permissions": pedido, "scope": escopo}

    def _resposta_aprovacao(self, decisao: str) -> dict:
        method = (self._pedido_srv or {}).get("method", "")
        if method == "mcpServer/elicitation/request":
            if decisao == "permitir":
                return {"action": "accept", "content": None, "_meta": None}
            if decisao == "sessao":
                meta = (self._pedido_srv.get("params") or {}).get("_meta") or {}
                pl = meta.get("persist") if isinstance(meta, dict) else None
                if isinstance(pl, (list, tuple)) and "session" in pl:
                    return {"action": "accept", "content": None, "_meta": {"persist": "session"}}
                return {"action": "accept", "content": None, "_meta": None}
            return {"action": "decline", "content": None, "_meta": None}
        if method == "item/permissions/requestApproval":
            return self._resposta_permissoes_extras(decisao)
        if decisao == "permitir":
            return {"decision": "accept"}
        if decisao == "sessao":
            return {"decision": "acceptForSession"}
        return {"decision": "decline"}

    def _resposta_user_input_vazia(self, params: dict) -> dict:
        perguntas = params.get("questions") or params.get("questionsLabelled") or []
        respostas = {}
        for i, q in enumerate(perguntas):
            if isinstance(q, dict) and q.get("id") is not None:
                chave = str(q["id"])
            else:
                chave = str(i)
            respostas[chave] = {"answers": []}
        return {"answers": respostas}

    def _apos_aprovacao(self, decisao: str) -> None:
        if not self._proc or not self._pedido_srv:
            raise ValueError("Aprovação desconhecida.")
        self._proc.responder_pedido(self._pedido_srv["id"], self._resposta_aprovacao(decisao))
        self._pedido_srv = None

    def responder(self, aprovacao_id: str, decisao: str, ao_mudar: Callable) -> sessao.Resultado:
        if not self._proc or not self._pedido_srv:
            raise ValueError("Aprovação desconhecida.")
        return super().responder(aprovacao_id, decisao, ao_mudar)

    def _processar_evento(self, msg: dict) -> EfeitoEvento:
        if "method" in msg and "id" in msg:
            return self._processar_pedido_servidor(msg)

        method = msg.get("method")
        if not method:
            return EfeitoEvento()
        params = msg.get("params") or {}
        if self._thread_id and params.get("threadId") and params["threadId"] != self._thread_id:
            return EfeitoEvento()
        if method == "turn/started":
            # Antes do filtro de turno: é este aviso que diz qual é o turno de agora (numa sessão quente o
            # `_turn_id` ainda é o do turno anterior).
            turn = params.get("turn") or params
            self._turn_id = turn.get("id") or params.get("turnId")
            return EfeitoEvento()
        if self._turn_id and params.get("turnId") and params["turnId"] != self._turn_id:
            return EfeitoEvento()
        if method == "account/rateLimits/updated":
            rl = params.get("rateLimits") or params
            if isinstance(rl, dict):
                self._limites_turno = conta.normalizar_snapshot_rate_limits(rl)
            return EfeitoEvento(publicar=True)
        if method == "mcpServer/startupStatus/updated":
            nome_srv = params.get("name") or ""
            status = str(params.get("status") or "").lower()
            if nome_srv == "clippit" and status in ("failed", "error"):
                motivo = params.get("error") or params.get("message") or status
                self._passos.adicionar(
                    passos.passo_info(
                        "Ferramentas do Clippit",
                        f"As ferramentas do Clippit não subiram: {passos.truncar(str(motivo), 120)}",
                    )
                )
                return EfeitoEvento(publicar=True)
        if method == "thread/tokenUsage/updated":
            bruto = params.get("tokenUsage") or params.get("usage") or params
            self._uso, self._uso_base = conta.uso_do_turno(bruto, self._uso_base)
            return EfeitoEvento(publicar=True)
        if method == "item/agentMessage/delta":
            item_id = params.get("itemId") or ""
            delta = params.get("delta") or ""
            vivo = self._mensagens.delta(item_id, delta)
            return EfeitoEvento(texto_vivo=vivo, publicar=True)
        if method in ("item/reasoning/textDelta", "item/reasoning/summaryTextDelta"):
            return EfeitoEvento(pensando=True, publicar=True)
        if method == "item/started":
            item = _item_sem_blob(params.get("item") or {})
            iid = item.get("id") or params.get("itemId") or ""
            if iid:
                self._itens[iid] = dict(item)
            return self._item_iniciado(iid, item)
        if method == "item/completed":
            item = _item_sem_blob(params.get("item") or {})
            iid = item.get("id") or params.get("itemId") or ""
            if iid:
                self._itens[iid] = {**(self._itens.get(iid) or {}), **item}
            return self._item_concluido(iid, item)
        if method == "turn/completed":
            return self._turno_completou(params)
        if method == "error":
            err = params.get("error") or {}
            if params.get("willRetry"):
                return EfeitoEvento()
            msg_e = err.get("message") if isinstance(err, dict) else str(err or params)
            espec = classificar.classificar_saida(msg_e, provedor=self.params.provedor, dica_login=self.params.dica_login)
            if espec:
                raise espec
            raise classificar.erro_servidor(msg_e, provedor=self.params.provedor, nome=self.params.nome)
        return EfeitoEvento()

    def _mcp_auto_aceitar(self, msg: dict) -> bool:
        params = msg.get("params") or {}
        meta = params.get("_meta") or {}
        servidor = params.get("serverName") or ""
        ferramenta = meta.get("tool_name") if isinstance(meta, dict) else ""
        if servidor != "clippit" or not ferramenta:
            return False
        liberadas = set(self.params.liberadas or ())
        if ferramenta not in liberadas:
            return False
        schema = params.get("requestedSchema") or {}
        props = schema.get("properties") if isinstance(schema, dict) else None
        if isinstance(props, dict) and props:
            return False
        self._proc.responder_pedido(msg["id"], {"action": "accept", "content": None, "_meta": None})  # type: ignore
        self._passos.adicionar(passos.passo_info(f"Usou {ferramenta}", "Ferramenta liberada nesta conversa."))
        return True

    def _processar_pedido_servidor(self, msg: dict) -> EfeitoEvento:
        method = msg["method"]
        params = msg.get("params") or {}
        req_id = msg["id"]
        if method == "account/chatgptAuthTokens/refresh":
            self._proc.responder_erro(req_id, -32001, "not supported")
            return EfeitoEvento(publicar=True)
        if method == "attestation/generate":
            self._proc.responder_erro(req_id, -32001, "not supported")
            return EfeitoEvento(publicar=True)
        if method == "item/tool/call":
            self._proc.responder_pedido(req_id, {"contentItems": [], "success": False})
            return EfeitoEvento(publicar=True)
        if method in ("applyPatchApproval", "execCommandApproval"):
            self._proc.responder_pedido(req_id, {"decision": "abort"})
            return EfeitoEvento(publicar=True)
        if method == "item/tool/requestUserInput":
            return self._tratar_request_user_input(msg, params)
        if method == "mcpServer/elicitation/request":
            schema = params.get("requestedSchema") or {}
            props = schema.get("properties") if isinstance(schema, dict) else None
            if isinstance(props, dict) and props:
                self._proc.responder_pedido(req_id, {"action": "decline", "content": None, "_meta": None})
                self._passos.adicionar(
                    passos.passo_info("Formulário recusado", "O MCP pediu formulário; negado automaticamente.")
                )
                return EfeitoEvento(publicar=True)
            if self._mcp_auto_aceitar(msg):
                return EfeitoEvento(publicar=True)
        if method.endswith("requestApproval") or method == "mcpServer/elicitation/request":
            self._pedido_srv = msg
            ap = self._mapear_aprovacao(method, params)
            if ap is None:
                return EfeitoEvento(publicar=True)
            self._aprovacao = ap
            self._proc.set_aprovacao(True)
            return EfeitoEvento(fim=FimTurno.APROVACAO)
        self._proc.responder_erro(req_id, -32601, "Method not found")
        return EfeitoEvento(publicar=True)

    def _tratar_request_user_input(self, msg: dict, params: dict) -> EfeitoEvento:
        self._proc.responder_pedido(msg["id"], self._resposta_user_input_vazia(params))
        perguntas = params.get("questions") or params.get("questionsLabelled") or []
        texto_md = self._texto_final()
        if perguntas:
            texto_md += "\n\n**O Codex quer saber:**\n"
            for q in perguntas:
                if isinstance(q, dict):
                    texto_md += f"- {q.get('question') or q.get('header') or q}\n"
                else:
                    texto_md += f"- {q}\n"
        self._mensagens.item_concluido("_perguntas", text=texto_md.strip(), phase="final_answer")
        self._parar_pergunta = True
        self._interrompido_por_nos = True
        if self._thread_id and self._turn_id:
            try:
                self._proc.pedir("turn/interrupt", {"threadId": self._thread_id, "turnId": self._turn_id}, timeout=3)
            except erros.ErroProvedor:
                pass
        self._passos.adicionar(passos.passo_info("Responda no chat", "O agente fez perguntas em texto."))
        self._em_turno = False
        return EfeitoEvento(fim=FimTurno.COMPLETO)

    def _turno_completou(self, params: dict) -> EfeitoEvento:
        turn = params.get("turn") or params
        if turn.get("turnId") and self._turn_id and turn["turnId"] != self._turn_id:
            return EfeitoEvento()
        status = (turn.get("status") or "completed").lower()
        if status == "failed":
            err = turn.get("error") or {}
            msg_e = err.get("message") if isinstance(err, dict) else str(err or "")
            if not msg_e:
                raise erros.ErroServidor(
                    "O Codex terminou com falha.",
                    provedor=self.params.provedor,
                )
            espec = classificar.classificar_saida(msg_e, provedor=self.params.provedor, dica_login=self.params.dica_login)
            if espec:
                raise espec
            raise classificar.erro_servidor(msg_e, provedor=self.params.provedor, nome=self.params.nome)
        if status == "interrupted":
            if self._interrompido_por_nos or self._parar_pergunta:
                self._em_turno = False
                return EfeitoEvento(fim=FimTurno.COMPLETO)
            raise erros.ErroServidor(
                "O Codex interrompeu o turno.",
                provedor=self.params.provedor,
            )
        self._em_turno = False
        return EfeitoEvento(fim=FimTurno.COMPLETO)

    def _item_iniciado(self, iid: str, item: dict) -> EfeitoEvento:
        tipo = _tipo_do_item(item)
        if tipo == "agentMessage":
            self._mensagens.item_iniciado(iid, phase=item.get("phase"), text=item.get("text") or "")
            return EfeitoEvento(publicar=True)
        if self._abrir_passo(iid, tipo, item):
            return EfeitoEvento(publicar=True, ferramenta_iniciou=True)
        return EfeitoEvento(publicar=bool(iid))

    def _abrir_passo(self, iid: str, tipo: str, item: dict) -> bool:
        dados = _dados_do_passo(tipo, item)
        if dados is not None:
            self._passos.iniciar(iid, *dados)
        return dados is not None

    def _item_concluido(self, iid: str, item: dict) -> EfeitoEvento:
        tipo = _tipo_do_item(item)
        if tipo == "agentMessage":
            self._mensagens.item_concluido(iid, text=item.get("text") or "", phase=item.get("phase"))
            return EfeitoEvento(publicar=True)
        if tipo in _ITENS_SILENCIOSOS:
            return EfeitoEvento(publicar=bool(iid))
        if self._passos.obter(iid) is None:  # o `started` não veio: o passo nasce já com o item completo
            self._abrir_passo(iid, tipo, item)
        estado, resumo = _estado_do_item(tipo, item)
        # O `started` da imagem ainda não sabe o prompt revisado: o detalhe é refeito com o item completo.
        detalhe = _dados_do_passo(tipo, item)[2] or None
        self._passos.concluir(iid, estado=estado, resumo=resumo, detalhe=detalhe)
        if estado == "feito":
            self._passos.anexar_arquivos(iid, _arquivos_do_item(tipo, item, self._cwd_turno()))
        return EfeitoEvento(publicar=True, ferramenta_concluiu=True)

    def interromper(self) -> None:
        self._interrompido_por_nos = True
        if not self._proc:
            return
        self._proc.interromper()
        if self._thread_id and self._turn_id and self._proc.aberta:
            try:
                self._proc.pedir("turn/interrupt", {"threadId": self._thread_id, "turnId": self._turn_id}, timeout=3)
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
        if self._proc and self._pedido_srv:
            try:
                self._proc.responder_pedido(self._pedido_srv["id"], {"decision": "abort"})
            except Exception:  # noqa: BLE001
                pass
            self._pedido_srv = None
        if self._thread_id:
            self._thread_id_mem = self._thread_id
        self._thread_id = None
        self._turn_id = None
        super().fechar()