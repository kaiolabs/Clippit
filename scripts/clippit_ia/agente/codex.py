"""Sessão com `codex app-server` (JSON-RPC por linha no stdio)."""

from __future__ import annotations

import os
import re
import time
from typing import Callable, Optional

from .. import base, erros
from ..adaptadores import cli_modelos
from . import acesso, classificar, passos, processo, sessao

_RE_SEM_APP = re.compile(r"unrecognized subcommand|unknown command|app-server", re.I)


def _politica_thread(nivel: str) -> tuple:
    if nivel == acesso.LEITURA:
        return "never", "read-only", "user"
    if nivel == acesso.TOTAL:
        return "never", "danger-full-access", "user"
    # edicoes não existe no Codex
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
        # never sem on-request em modo perguntar: sem pedidos de aprovação = mais permissivo para ações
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


class SessaoCodex(sessao.SessaoAgente):
    def __init__(self, params: sessao.ParametrosSessao):
        self.params = params
        self._proc: Optional[processo.ProcessoLinhas] = None
        self._thread_id: Optional[str] = None
        self._turn_id: Optional[str] = None
        self._passos = passos.RegistroPassos()
        self._texto = ""
        self._texto_final = ""
        self._uso: Optional[dict] = None
        self._modelo: Optional[str] = None
        self._pensando = False
        self._aprovacao: Optional[sessao.Aprovacao] = None
        self._pedido_srv: Optional[dict] = None
        self._em_turno = False
        self._politica: Optional[tuple] = None

    @property
    def aberta(self) -> bool:
        return self._proc is not None and self._proc.aberta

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
        esforco = base.esforco_valido(self.params.esforco)
        return modelo, esforco

    def _iniciar_processo(self) -> None:
        argv = self._argv()
        self._proc = processo.ProcessoLinhas(self.params, argv)
        try:
            self._proc.abrir()
        except erros.ErroProvedor:
            raise
        # programa antigo: sai rápido com stderr
        time.sleep(0.15)
        if self._proc._proc and self._proc._proc.poll() is not None:
            txt = self._proc.stderr_texto()
            if _RE_SEM_APP.search(txt) or "app-server" in " ".join(argv):
                raise sessao.ProtocoloIndisponivel(
                    "Esta versão do Codex não tem o modo de chat com ferramentas. Atualize o Codex.",
                    provedor=self.params.provedor,
                )
            raise classificar.erro_servidor(txt, provedor=self.params.provedor, nome=self.params.nome)

    def _handshake(self) -> None:
        assert self._proc
        self._proc.pedir(
            "initialize",
            {
                "clientInfo": {"name": "clippit", "title": "Clippit", "version": "0.0.0"},
                "capabilities": {"experimentalApi": True},
            },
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
        resultado = self._proc.pedir("thread/start", params)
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
        self._proc.pedir("turn/start", params)

    def _mapear_aprovacao(self, method: str, params: dict) -> sessao.Aprovacao:
        nome = self.params.nome
        if method == "item/commandExecution/requestApproval":
            cmd = params.get("command") or params.get("cmd") or ""
            cwd = params.get("cwd") or ""
            motivo = params.get("reason") or ""
            detalhe = cmd
            if cwd:
                detalhe += f"\n(pasta: {cwd})"
            if motivo:
                detalhe += f"\n{motivo}"
            return sessao.nova_aprovacao(
                "comando",
                f"O {nome} quer rodar um comando",
                detalhe,
            )
        if method == "item/fileChange/requestApproval":
            caminhos = params.get("grantRoot") or params.get("paths") or params.get("path") or ""
            if isinstance(caminhos, list):
                caminhos = ", ".join(str(x) for x in caminhos)
            motivo = params.get("reason") or ""
            detalhe = str(caminhos)
            if motivo:
                detalhe += f"\n{motivo}"
            return sessao.nova_aprovacao(
                "edicao",
                f"O {nome} quer editar um arquivo",
                detalhe,
            )
        if method == "mcpServer/elicitation/request":
            if params.get("form") or params.get("fields"):
                self._proc.responder_pedido(
                    self._pedido_srv["id"], {"action": "decline", "content": None, "_meta": None}
                )
                self._passos.adicionar(passos.passo_info("Formulário recusado", "MCP pediu formulário; negado automaticamente."))
                return None  # type: ignore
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
            detalhe = str(params.get("permissions") or params.get("scope") or params)[:2000]
            return sessao.nova_aprovacao(
                "permissao",
                f"O {nome} pede permissões extras",
                detalhe,
                opcoes=sessao.OPCOES_SEM_SESSAO,
            )
        return sessao.nova_aprovacao("ferramenta", f"O {nome} pede aprovação", str(params)[:2000])

    def _resposta_aprovacao(self, decisao: str) -> dict:
        method = self._pedido_srv.get("method", "")
        if method == "mcpServer/elicitation/request":
            if decisao == "permitir":
                return {"action": "accept", "content": None, "_meta": None}
            if decisao == "sessao":
                return {"action": "accept", "content": None, "_meta": {"persist": "session"}}
            return {"action": "decline", "content": None, "_meta": None}
        if decisao == "permitir":
            return {"decision": "accept"}
        if decisao == "sessao":
            return {"decision": "acceptForSession"}
        return {"decision": "decline"}

    def _processar_evento(self, msg: dict) -> Optional[str]:
        if "method" in msg and "id" in msg:
            # pedido do servidor
            method = msg["method"]
            params = msg.get("params") or {}
            if method == "account/chatgptAuthTokens/refresh":
                self._proc.responder_erro(msg["id"], -32001, "not supported")
                return "atualizar"
            if method == "item/tool/requestUserInput":
                perguntas = params.get("questions") or params.get("questionsLabelled") or []
                texto_md = self._texto or ""
                if perguntas:
                    texto_md += "\n\n**O Codex quer saber:**\n"
                    for q in perguntas:
                        if isinstance(q, dict):
                            texto_md += f"- {q.get('question') or q.get('header') or q}\n"
                        else:
                            texto_md += f"- {q}\n"
                self._texto_final = texto_md.strip()
                if self._thread_id and self._turn_id:
                    try:
                        self._proc.pedir("turn/interrupt", {"threadId": self._thread_id, "turnId": self._turn_id}, timeout=5)
                    except erros.ErroProvedor:
                        pass
                self._passos.adicionar(passos.passo_info("Responda no chat", "O agente fez perguntas em texto."))
                self._em_turno = False
                return "completo"
            if method.endswith("requestApproval") or method == "mcpServer/elicitation/request":
                self._pedido_srv = msg
                ap = self._mapear_aprovacao(method, params)
                if ap is None:
                    return "atualizar"
                self._aprovacao = ap
                self._proc.set_aprovacao(True)
                return "aprovacao"
            self._proc.responder_erro(msg["id"], -32601, "Method not found")
            return "atualizar"

        method = msg.get("method")
        if not method:
            return None
        params = msg.get("params") or {}
        if self._thread_id and params.get("threadId") and params["threadId"] != self._thread_id:
            return None
        if self._turn_id and params.get("turnId") and params["turnId"] != self._turn_id:
            return None

        if method == "turn/started":
            turn = params.get("turn") or params
            self._turn_id = turn.get("id") or params.get("turnId")
            return None
        if method == "thread/tokenUsage/updated":
            uso = params.get("tokenUsage") or params.get("usage") or params
            ent = uso.get("inputTokens") or uso.get("prompt_tokens") or 0
            sai = uso.get("outputTokens") or uso.get("completion_tokens") or 0
            if "last" in uso and isinstance(uso["last"], dict):
                ent = uso["last"].get("inputTokens") or ent
                sai = uso["last"].get("outputTokens") or sai
            self._uso = {"tokens_entrada": int(ent or 0), "tokens_saida": int(sai or 0)}
            return "atualizar"
        if method == "item/agentMessage/delta":
            delta = (params.get("delta") or "")
            phase = (params.get("phase") or params.get("messagePhase") or "final").lower()
            if phase != "commentary":
                self._texto += delta
                if phase == "final" or phase == "":
                    self._texto_final += delta
            return f"texto:{self._texto}"
        if method in ("item/reasoning/textDelta", "item/reasoning/summaryTextDelta"):
            return "pensando:on"
        if method == "item/commandExecution/outputDelta":
            return "atualizar"
        if method == "item/started":
            item = params.get("item") or {}
            iid = item.get("id") or params.get("itemId") or ""
            tipo = item.get("type") or ""
            return self._item_iniciado(iid, tipo, item)
        if method == "item/completed":
            item = params.get("item") or {}
            iid = item.get("id") or params.get("itemId") or ""
            return self._item_concluido(iid, item)
        if method == "turn/completed":
            turn = params.get("turn") or params
            if turn.get("turnId") and self._turn_id and turn["turnId"] != self._turn_id:
                return None
            status = (turn.get("status") or "completed").lower()
            if status in ("failed", "interrupted") and turn.get("error"):
                err = turn["error"]
                msg_e = err.get("message") if isinstance(err, dict) else str(err)
                espec = classificar.classificar_saida(msg_e, provedor=self.params.provedor, dica_login=self.params.dica_login)
                if espec:
                    raise espec
                raise classificar.erro_servidor(msg_e, provedor=self.params.provedor, nome=self.params.nome)
            self._em_turno = False
            return "completo"
        if method == "error":
            err = params.get("error") or {}
            if params.get("willRetry"):
                return None
            msg_e = err.get("message") if isinstance(err, dict) else str(err or params)
            espec = classificar.classificar_saida(msg_e, provedor=self.params.provedor, dica_login=self.params.dica_login)
            if espec:
                raise espec
            raise classificar.erro_servidor(msg_e, provedor=self.params.provedor, nome=self.params.nome)
        return None

    def _item_iniciado(self, iid: str, tipo: str, item: dict) -> Optional[str]:
        if tipo == "commandExecution":
            cmd = item.get("command") or ""
            self._passos.iniciar(iid, "comando", "Rodando comando", cmd)
            return "atualizar"
        if tipo == "fileChange":
            paths = item.get("paths") or item.get("changes") or ""
            if isinstance(paths, list):
                paths = ", ".join(str(x) for x in paths[:5])
            self._passos.iniciar(iid, "arquivo", "Editando arquivos", str(paths))
            return "atualizar"
        if tipo == "mcpToolCall":
            srv = item.get("server") or item.get("serverName") or "MCP"
            tool = item.get("tool") or item.get("toolName") or ""
            self._passos.iniciar(iid, "mcp", f"Usando {srv}", tool)
            return "atualizar"
        if tipo == "webSearch":
            q = item.get("query") or ""
            self._passos.iniciar(iid, "web", "Pesquisando na web", q)
            return "atualizar"
        return None

    def _item_concluido(self, iid: str, item: dict) -> Optional[str]:
        tipo = item.get("type") or ""
        if tipo == "commandExecution":
            cod = item.get("exitCode")
            saida = item.get("aggregatedOutput") or item.get("output") or ""
            saida = passos.limitar_saida(str(saida))
            estado = "feito" if (cod is None or cod == 0) else "erro"
            self._passos.concluir(iid, estado=estado, resumo=passos.resumo_comando(cod, saida))
            return "atualizar"
        if tipo == "agentMessage" and not self._texto_final:
            texto = item.get("text") or ""
            phase = (item.get("phase") or "final").lower()
            if phase != "commentary" and texto:
                self._texto_final = texto
        if self._passos.obter(iid):
            self._passos.concluir(iid, estado="feito")
            return "atualizar"
        return None

    def _drenar_restantes(self) -> None:
        if not self._proc:
            return
        for _ in range(80):
            msg = self._proc.consumir(timeout=0.02)
            if msg in (None, "__timeout__"):
                break
            if isinstance(msg, dict) and msg.get("_erro"):
                continue
            self._processar_evento(msg)

    def _rodar_turno(self, texto: str, ao_mudar: Callable) -> sessao.Resultado:
        try:
            if self._proc is None:
                self._iniciar_processo()
                self._handshake()
            self._passos = passos.RegistroPassos()
            self._texto = ""
            self._texto_final = ""
            self._aprovacao = None
            self._pedido_srv = None
            self._abrir_thread()
            self._em_turno = True
            self._iniciar_turno(texto)

            def publicar():
                ao_mudar(self._passos.passos, self._pensando, self._texto)

            while self._em_turno:
                fim = self._proc.processar_ciclo(
                    ao_mudar=ao_mudar,
                    passos=self._passos.passos,
                    texto_parcial=self._texto,
                    pensando=self._pensando,
                    em_turno=lambda: self._em_turno,
                    processar=self._processar_evento,
                )
                if fim == "aprovacao":
                    publicar()
                    return sessao.Resultado(
                        fim="aprovacao",
                        texto=self._texto,
                        aprovacao=self._aprovacao,
                        passos=list(self._passos.passos),
                        uso=self._uso,
                        modelo=self._modelo,
                    )
                if fim == "completo" or not self._em_turno:
                    break
                if fim == "interrompido":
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
            else:
                pass  # processo vivo para responder()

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
        ids = {o["id"] for o in self._aprovacao.opcoes}
        if decisao not in ids:
            raise ValueError("Opção de aprovação inválida.")
        if not self._proc or not self._pedido_srv:
            raise ValueError("Aprovação desconhecida.")
        try:
            self._proc.responder_pedido(self._pedido_srv["id"], self._resposta_aprovacao(decisao))
            self._proc.set_aprovacao(False)
            self._aprovacao = None
            self._pedido_srv = None
            self._em_turno = True

            while self._em_turno:
                fim = self._proc.processar_ciclo(
                    ao_mudar=ao_mudar,
                    passos=self._passos.passos,
                    texto_parcial=self._texto,
                    pensando=self._pensando,
                    em_turno=lambda: self._em_turno,
                    processar=self._processar_evento,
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
            if self._thread_id and self._turn_id and self._proc.aberta:
                try:
                    self._proc.pedir("turn/interrupt", {"threadId": self._thread_id, "turnId": self._turn_id}, timeout=3)
                except erros.ErroProvedor:
                    pass
            self._em_turno = False

    def fechar(self) -> None:
        if self._proc:
            self._proc.fechar()
            self._proc = None
        self._em_turno = False
        self._aprovacao = None