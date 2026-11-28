"""Sessão com `codex app-server` (JSON-RPC por linha no stdio)."""

from __future__ import annotations

import json
import os
from typing import Callable, Optional

from .. import base, erros
from ..adaptadores import cli_modelos
from . import acesso, classificar, mensagens, passos, processo, sessao, sessao_processo
from .evento import EfeitoEvento, FimTurno


def _politica_thread(nivel: str) -> tuple:
    if nivel == acesso.LEITURA:
        return "never", "read-only", "user"
    if nivel == acesso.TOTAL:
        return "never", "danger-full-access", "user"
    return "on-request", "read-only", "user"


def _sandbox_tipo(sandbox) -> str:
    if isinstance(sandbox, dict):
        return (sandbox.get("type") or "").lower()
    if isinstance(sandbox, str):
        return sandbox.lower().replace("-", "").replace("_", "")
    return ""


def _confere_politica(pedido: tuple, resultado: dict) -> None:
    approval_pedido, sandbox_pedido, _ = pedido
    approval = resultado.get("approvalPolicy")
    sandbox_raw = resultado.get("sandbox")
    if approval is None and isinstance(resultado.get("thread"), dict):
        approval = resultado["thread"].get("approvalPolicy")
    if sandbox_raw is None:
        sandbox_raw = resultado.get("sandbox") or (resultado.get("thread") or {}).get("sandbox")

    def norm_ap(a):
        return str(a or "").lower()

    def norm_sb(s):
        t = _sandbox_tipo(s)
        mapa = {
            "readonly": "read-only",
            "dangerfullaccess": "danger-full-access",
            "workspacewrite": "workspace-write",
        }
        if t in mapa:
            return mapa[t]
        return str(s).lower().replace("_", "-") if isinstance(s, str) else t

    approval_ok = norm_ap(approval) == norm_ap(approval_pedido)
    sb_ok = norm_sb(sandbox_raw) == norm_sb(sandbox_pedido) or _sandbox_tipo(sandbox_raw) == sandbox_pedido.replace("-", "")

    mais_permissiva = False
    if approval_pedido == "on-request" and norm_ap(approval) == "never" and sandbox_pedido == "read-only":
        mais_permissiva = True
    if sandbox_pedido == "read-only" and "danger" in norm_sb(sandbox_raw):
        mais_permissiva = True
    if sandbox_pedido == "read-only" and "workspace" in norm_sb(sandbox_raw):
        mais_permissiva = True

    if mais_permissiva or not approval_ok or not sb_ok:
        raise sessao.ProtocoloIndisponivel(
            "O Codex devolveu permissões diferentes do que você escolheu. Atualize o Codex ou use outro nível.",
            provedor=None,
        )


class SessaoCodex(sessao_processo.SessaoProcesso):
    def __init__(self, params: sessao.ParametrosSessao):
        super().__init__(params)
        self._thread_id: Optional[str] = None
        self._turn_id: Optional[str] = None
        self._mensagens = mensagens.GestorMensagensAgente()
        self._itens: dict = {}
        self._pedido_srv: Optional[dict] = None
        self._politica: Optional[tuple] = None
        self._parar_pergunta = False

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

    def _garantir_processo(self) -> None:
        if self._proc and self._proc.aberta:
            return
        self._proc = processo.ProcessoLinhas(self.params, self._argv())
        self._proc.abrir()
        if self._proc._proc and self._proc._proc.poll() is not None:
            self._proc._levantar_morte()

    def _handshake(self) -> None:
        assert self._proc
        self._proc.pedir(
            "initialize",
            {
                "clientInfo": {"name": "clippit", "title": "Clippit", "version": "0.0.0"},
                "capabilities": {"experimentalApi": True},
            },
            timeout=10,
        )
        self._proc.notificar("initialized")

    def _abrir_thread(self) -> None:
        assert self._proc
        modelo, _ = self._validar_modelo_esforco()
        nivel = acesso.acesso_valido(
            self.params.acesso,
            {"agente": {"formato": "codex-app-server", "acessos": list(acesso.ACESSOS)}},
        )
        self._politica = _politica_thread(nivel)
        approval, sandbox, reviewer = self._politica
        cwd = (self.params.cwd or "").strip() or os.path.expanduser("~")
        params = {
            "cwd": cwd,
            "approvalPolicy": approval,
            "sandbox": sandbox,
            "approvalsReviewer": reviewer,
            "ephemeral": True,
            "serviceName": "clippit",
        }
        if self.params.instrucoes:
            params["developerInstructions"] = self.params.instrucoes
        if modelo:
            params["model"] = modelo
        resultado = self._proc.pedir("thread/start", params, timeout=10)
        try:
            _confere_politica(self._politica, resultado)
        except sessao.ProtocoloIndisponivel as e:
            e.provedor = self.params.provedor
            self.fechar()
            raise
        thread = resultado.get("thread") or {}
        self._thread_id = thread.get("id") or resultado.get("threadId")
        self._modelo = thread.get("model") or resultado.get("model")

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
        self.fechar()
        self._mensagens = mensagens.GestorMensagensAgente()
        self._itens = {}
        self._pedido_srv = None
        self._parar_pergunta = False
        self._garantir_processo()
        self._handshake()
        self._abrir_thread()
        self._iniciar_turno(texto)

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
            if params.get("form") or params.get("fields"):
                self._proc.responder_pedido(
                    self._pedido_srv["id"], {"action": "decline", "content": None, "_meta": None}
                )
                self._passos.adicionar(passos.passo_info("Formulário recusado", "MCP pediu formulário; negado automaticamente."))
                return None
            ferramenta = params.get("toolName") or params.get("name") or "ferramenta MCP"
            servidor = params.get("serverName") or params.get("mcpServer") or ""
            detalhe = ferramenta
            if servidor:
                detalhe = f"{servidor} / {ferramenta}"
            meta = params.get("_meta") or {}
            opcoes = list(sessao.OPCOES_APROVACAO)
            if not (isinstance(meta, dict) and meta.get("persist") == "session"):
                opcoes = [o for o in opcoes if o["id"] != "sessao"]
            return sessao.nova_aprovacao(
                "ferramenta",
                f"O {nome} quer usar a ferramenta {ferramenta}",
                detalhe,
                opcoes=opcoes,
            )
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
        method = self._pedido_srv.get("method", "")
        if method == "mcpServer/elicitation/request":
            if decisao == "permitir":
                return {"action": "accept", "content": None, "_meta": None}
            if decisao == "sessao":
                return {"action": "accept", "content": None, "_meta": {"persist": "session"}}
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
        if self._turn_id and params.get("turnId") and params["turnId"] != self._turn_id:
            return EfeitoEvento()

        if method == "turn/started":
            turn = params.get("turn") or params
            self._turn_id = turn.get("id") or params.get("turnId")
            return EfeitoEvento()
        if method == "thread/tokenUsage/updated":
            uso = params.get("tokenUsage") or params.get("usage") or params
            # `total` soma todas as chamadas ao modelo da conversa (e a conversa é uma pergunta só); `last` é só a
            # última chamada, e uma pergunta com ferramentas faz várias: contar `last` esconderia quase tudo.
            parte = next((uso[k] for k in ("total", "last") if isinstance(uso.get(k), dict)), uso)
            ent = parte.get("inputTokens") or parte.get("prompt_tokens") or 0
            sai = parte.get("outputTokens") or parte.get("completion_tokens") or 0
            self._uso = {"tokens_entrada": int(ent or 0), "tokens_saida": int(sai or 0)}
            return EfeitoEvento(publicar=True)
        if method == "item/agentMessage/delta":
            item_id = params.get("itemId") or ""
            delta = params.get("delta") or ""
            vivo = self._mensagens.delta(item_id, delta)
            return EfeitoEvento(texto_vivo=vivo, publicar=True)
        if method in ("item/reasoning/textDelta", "item/reasoning/summaryTextDelta"):
            return EfeitoEvento(pensando=True, publicar=True)
        if method == "item/started":
            item = params.get("item") or {}
            iid = item.get("id") or params.get("itemId") or ""
            if iid:
                self._itens[iid] = dict(item)
            return self._item_iniciado(iid, item)
        if method == "item/completed":
            item = params.get("item") or {}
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
        # O turno não destrava sem a resposta JSON-RPC; respostas vazias = a pessoa continua no próximo turno.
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
        tipo = item.get("type") or ""
        if tipo == "agentMessage":
            self._mensagens.item_iniciado(iid, phase=item.get("phase"), text=item.get("text") or "")
            return EfeitoEvento(publicar=True)
        ferramenta = False
        if tipo == "commandExecution":
            self._passos.iniciar(
                iid, "comando", "Rodando comando", passos.texto_passo(passos.comando_legivel(item.get("command") or ""))
            )
            ferramenta = True
        elif tipo == "fileChange":
            det = passos.caminhos_mudanca(item.get("changes"))
            self._passos.iniciar(iid, "arquivo", "Editando arquivos", det)
            ferramenta = True
        elif tipo == "mcpToolCall":
            srv = item.get("server") or item.get("serverName") or "MCP"
            self._passos.iniciar(iid, "mcp", f"Usando {srv}", item.get("tool") or item.get("toolName") or "")
            ferramenta = True
        elif tipo == "webSearch":
            self._passos.iniciar(iid, "web", "Pesquisando na web", item.get("query") or "")
            ferramenta = True
        elif tipo == "dynamicToolCall":
            tool = item.get("tool") or "ferramenta"
            args = item.get("arguments")
            det = passos.texto_passo(json.dumps(args, ensure_ascii=False) if args else "")
            self._passos.iniciar(iid, "ferramenta", f"Usando {tool}", det)
            ferramenta = True
        if ferramenta:
            return EfeitoEvento(publicar=True, ferramenta_iniciou=True)
        return EfeitoEvento(publicar=bool(iid))

    def _item_concluido(self, iid: str, item: dict) -> EfeitoEvento:
        tipo = item.get("type") or ""
        ferramenta = False
        if tipo == "agentMessage":
            self._mensagens.item_concluido(iid, text=item.get("text") or "", phase=item.get("phase"))
            return EfeitoEvento(publicar=True)
        if tipo == "commandExecution":
            saida = passos.saida_para_resumo(str(item.get("aggregatedOutput") or item.get("output") or ""))
            est, res = passos.concluir_execucao(item.get("status"), item.get("exitCode"), saida)
            self._passos.concluir(iid, estado=est, resumo=res)
            ferramenta = True
        elif tipo == "fileChange":
            est, res = passos.concluir_arquivo(item.get("status"))
            self._passos.concluir(iid, estado=est, resumo=res)
            ferramenta = True
        elif tipo == "mcpToolCall":
            est, res = passos.concluir_mcp(item.get("status"), item.get("error") or "")
            self._passos.concluir(iid, estado=est, resumo=res)
            ferramenta = True
        elif self._passos.obter(iid):
            self._passos.concluir(iid, estado="feito")
            ferramenta = True
        if ferramenta:
            return EfeitoEvento(publicar=True, ferramenta_concluiu=True)
        return EfeitoEvento(publicar=bool(iid))

    def interromper(self) -> None:
        self._interrompido_por_nos = True
        if self._proc:
            self._proc.interromper()
            if self._thread_id and self._turn_id and self._proc.aberta:
                try:
                    self._proc.pedir("turn/interrupt", {"threadId": self._thread_id, "turnId": self._turn_id}, timeout=3)
                except erros.ErroProvedor:
                    pass
            self._em_turno = False