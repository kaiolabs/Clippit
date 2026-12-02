"""Adaptador do protocolo CLI (Claude Code, Codex).

Executa o binário oficial já instalado e autenticado pela pessoa. O Clippit não lê tokens de login.
"""

from __future__ import annotations

import json
import os
import re
import select
import subprocess
import tempfile
import threading
import time
from typing import Optional

from .. import erros, programas, rede
from ..agente import sessao as agente_sessao
from ..base import Adaptador, Requisicao, adaptador, esforco_padrao_cli, esforco_valido, modelo_info, resultado, teste, uso
from . import cli_modelos

_INTERVALO_ON_TEXT = 0.12
_LIMITE_STDERR = 65536
_TIMEOUT_STATUS = 10.0

# Variáveis que desviam o Claude Code da assinatura OAuth para API/Bedrock/Vertex.
_ENV_CLAUDE_EXTRA = frozenset({
    "ANTHROPIC_AUTH_TOKEN",
    "CLAUDE_CODE_USE_BEDROCK",
    "CLAUDE_CODE_USE_VERTEX",
    "ANTHROPIC_BASE_URL",
})

_IMAGEM_OMITIDA = "[imagem omitida]"

# Padrões de mensagem (stderr/saída redigida) -> tipo de erro
_RE_AUTH = re.compile(
    r"(/login\b|not logged in|authenticate|authentication required|fa[cç]a login|entrar com)",
    re.I,
)
_RE_LIMITE = re.compile(
    r"(usage limit|usage_limit|rate limit|limit reached|five.hour|quota|\blimit\b)",
    re.I,
)
# O Codex avisa "Reconnecting... 2/5" como evento de erro enquanto tenta de novo: não é o fim.
_RE_RECONECTANDO = re.compile(r"\s*reconnecting\b", re.I)


def _rotulo_app(provedor) -> str:
    """Nome curto para mensagens (sem parênteses do catálogo)."""
    if provedor.id == "cli-claude":
        return "Claude Code"
    if provedor.id == "cli-codex":
        return "Codex"
    return provedor.nome.split("(")[0].strip() or provedor.nome


def _mensagem_nao_instalado(provedor) -> str:
    app = _rotulo_app(provedor)
    return (
        f"O {app} não está instalado neste computador. "
        "Instale o programa oficial e tente de novo."
    )


# O chat com o programa inteiro (agente/) usa os mesmos nomes e mensagens.
rotulo_app = _rotulo_app
mensagem_nao_instalado = _mensagem_nao_instalado


def _parte_texto(content) -> str:
    if content is None:
        return ""
    if isinstance(content, str):
        return content
    if isinstance(content, list):
        partes = []
        for p in content:
            if not isinstance(p, dict):
                continue
            if p.get("type") == "text":
                partes.append(p.get("text") or "")
            elif p.get("type") == "image_url":
                partes.append(_IMAGEM_OMITIDA)
        return "".join(partes)
    return str(content)


def _achatar_mensagens(mensagens) -> str:
    """Um único texto: system como instruções, depois turnos user/assistant."""
    instrucoes = []
    turnos = []
    for msg in mensagens or []:
        papel = msg.get("role")
        texto = _parte_texto(msg.get("content"))
        if papel == "system":
            if texto:
                instrucoes.append(texto)
        elif papel == "user":
            if texto:
                turnos.append(f"Usuário: {texto}")
        elif papel == "assistant":
            if texto:
                turnos.append(f"Assistente: {texto}")
        # tool: descartado
    blocos = []
    if instrucoes:
        blocos.append("\n\n".join(instrucoes))
    if turnos:
        blocos.append("\n".join(turnos))
    return "\n\n".join(blocos)


def _separar_instrucoes(mensagens) -> tuple[str, str]:
    sys_parts = []
    resto = []
    for msg in mensagens or []:
        papel = msg.get("role")
        texto = _parte_texto(msg.get("content"))
        if not texto:
            continue
        if papel == "system":
            sys_parts.append(texto)
        else:
            resto.append(msg)
    instrucoes = "\n\n".join(sys_parts)
    pedido = _achatar_mensagens(resto) if resto else _achatar_mensagens(mensagens)
    return instrucoes, pedido


def _agente_completo(cfg) -> bool:
    if not cfg:
        return False
    return str(cfg.get("agente_completo", "false")).strip().lower() in ("true", "1", "sim")


class _LimitadorOnText:
    def __init__(self, on_text):
        self.on_text = on_text
        self._ultimo = 0.0

    def emitir(self, texto: str):
        if not self.on_text or not texto:
            return
        agora = time.time()
        if agora - self._ultimo > _INTERVALO_ON_TEXT:
            self._ultimo = agora
            self.on_text(texto)

    def finalizar(self, texto: str):
        if self.on_text and texto:
            self.on_text(texto)


def variaveis_removidas(cli: dict) -> frozenset:
    """As variáveis que o programa não pode ver: desviariam da assinatura para a chave de API, Bedrock ou Vertex."""
    remover = set(cli.get("remover_env") or ())
    remover |= _ENV_CLAUDE_EXTRA if cli.get("comando") == "claude" else set()
    return frozenset(remover)


def ambiente_cli(cli: dict, caminho=None, ambiente=None, home=None) -> dict:
    """O ambiente do programa: PATH que acha o `node` e os vizinhos, sem as variáveis que o desviariam
    da assinatura (chaves de API, Bedrock, Vertex)."""
    env = programas.ambiente_de_execucao(caminho, ambiente, home)
    for chave in variaveis_removidas(cli):
        env.pop(chave, None)
    return env


def _json_da_saida(saida: str) -> dict:
    """O JSON que o programa imprimiu: a saída inteira (`claude auth status` indenta) ou a última linha."""
    for texto in (saida, saida.splitlines()[-1] if saida else ""):
        try:
            dados = json.loads(texto)
        except ValueError:
            continue
        if isinstance(dados, dict):
            return dados
    return {}


def _consultar_login(cli: dict, caminho: str) -> tuple:
    """(logado, conta) segundo o próprio programa: `claude auth status`, `codex login status`.
    `conta` diz como a pessoa entrou ("claude.ai", "ChatGPT", "chave de API"), quando dá para saber."""
    try:
        with tempfile.TemporaryDirectory() as tmpdir:
            proc = subprocess.run(
                [caminho, *(cli.get("login") or [])],
                capture_output=True,
                text=True,
                timeout=_TIMEOUT_STATUS,
                env=ambiente_cli(cli, caminho),
                cwd=tmpdir,
                stdin=subprocess.DEVNULL,
            )
    except (subprocess.TimeoutExpired, OSError):
        return False, ""
    saida = ((proc.stdout or "") + (proc.stderr or "")).strip()
    dados = _json_da_saida(saida)
    logado = bool(dados["loggedIn"]) if "loggedIn" in dados else proc.returncode == 0
    if not logado:
        return False, ""
    conta = str(dados.get("authMethod") or "")
    if not conta:
        baixo = saida.lower()
        conta = "ChatGPT" if "chatgpt" in baixo else "chave de API" if "api key" in baixo else ""
    return True, conta


def _argv_exec(cli: dict, modelo: str, esforco: str = "") -> list:
    """Os argumentos do programa para um pedido. O modelo "padrao" (ou vazio) e o esforço vazio não mandam
    nada: valem o modelo e o esforço que o próprio programa escolhe para a conta. O esforço só segue se o
    catálogo diz como o programa o recebe (`args_esforco`) e se é um nível de verdade (palavra simples)."""
    args = list(cli.get("args") or [])
    mod = (modelo or "").strip()
    if mod and mod != "padrao":
        for parte in cli.get("args_modelo") or []:
            args.append(parte.replace("{modelo}", mod))
    nivel = esforco_valido(esforco)
    if nivel:
        for parte in cli.get("args_esforco") or []:
            args.append(parte.replace("{esforco}", nivel))
    return args


class _EstadoStream:
    def __init__(self, limitador: _LimitadorOnText):
        self.limitador = limitador
        self.texto = ""
        self.usage = None
        self.modelo = None
        self.marcador_erro: Optional[str] = None


class _InterpretadorClaudeStreamJson:
    """JSONL do `claude -p --output-format stream-json`."""

    def __init__(self, limitador: _LimitadorOnText):
        self.est = _EstadoStream(limitador)

    def linha(self, bruta: str):
        try:
            dados = json.loads(bruta)
        except ValueError:
            return
        tipo = dados.get("type")
        if tipo == "stream_event":
            ev = dados.get("event") or {}
            if ev.get("type") == "content_block_delta":
                delta = ev.get("delta") or {}
                if delta.get("type") == "text_delta":
                    pedaco = delta.get("text") or ""
                    if pedaco:
                        self.est.texto += pedaco
                        self.est.limitador.emitir(self.est.texto)
        elif tipo == "assistant":
            if dados.get("error") or dados.get("is_api_error_message"):
                msg = dados.get("message") or {}
                for bloco in msg.get("content") or []:
                    if bloco.get("type") == "text" and bloco.get("text"):
                        self.est.marcador_erro = bloco["text"]
                        break
                self._marcar_erro(dados)
            elif not self.est.texto:
                # Sem partial: só blocos completos
                msg = dados.get("message") or {}
                for bloco in msg.get("content") or []:
                    if bloco.get("type") == "text":
                        t = bloco.get("text") or ""
                        if t:
                            self.est.texto += t
                            self.est.limitador.emitir(self.est.texto)
                if msg.get("model"):
                    self.est.modelo = msg["model"]
        elif tipo == "result":
            if dados.get("model"):
                self.est.modelo = dados["model"]
            u = dados.get("usage") or {}
            if u:
                self.est.usage = uso(u.get("input_tokens"), u.get("output_tokens"))
            if dados.get("is_error") or dados.get("subtype", "").startswith("error_"):
                self._marcar_erro(dados)
            elif dados.get("result") is not None:
                self.est.texto = str(dados["result"])
        elif tipo == "rate_limit_event":
            # O Claude Code manda este evento a cada pedido, como medidor da assinatura ("allowed",
            # "allowed_warning"): só vale como erro quando a assinatura barrou o pedido.
            if (dados.get("rate_limit_info") or {}).get("status") == "rejected":
                self.est.marcador_erro = "Limite de uso da assinatura atingido (usage limit)."

    def _marcar_erro(self, dados):
        candidatos = []
        if dados.get("result") is not None:
            candidatos.append(str(dados["result"]))
        if dados.get("error"):
            candidatos.append(str(dados["error"]))
        if dados.get("api_error"):
            candidatos.append(str(dados["api_error"]))
        for c in candidatos:
            if c and (not self.est.marcador_erro or len(c) > len(self.est.marcador_erro)):
                self.est.marcador_erro = c
        if not self.est.marcador_erro:
            self.est.marcador_erro = "erro"


class _InterpretadorCodexJson:
    """JSONL do `codex exec --json` (agent_message e assistant_message)."""

    def __init__(self, limitador: _LimitadorOnText):
        self.est = _EstadoStream(limitador)
        self._mensagens: list[str] = []

    def linha(self, bruta: str):
        try:
            dados = json.loads(bruta)
        except ValueError:
            return
        tipo = dados.get("type")
        if tipo == "item.completed":
            item = dados.get("item") or {}
            kind = item.get("type") or item.get("item_type")
            if kind in ("agent_message", "assistant_message"):
                texto = item.get("text") or item.get("content") or ""
                if texto:
                    self._mensagens.append(str(texto))
                    self.est.texto = "".join(self._mensagens)
                    self.est.limitador.emitir(self.est.texto)
        elif tipo == "turn.completed":
            u = dados.get("usage") or {}
            self.est.usage = uso(u.get("input_tokens"), u.get("output_tokens"))
            self.est.marcador_erro = None  # o turno terminou: o que deu errado no caminho já foi superado
        elif tipo in ("error", "turn.failed"):
            # O motivo vem em `message` (evento `error`) ou em `error.message` (`turn.failed`).
            err = dados.get("error")
            motivo = (err.get("message") if isinstance(err, dict) else err) or dados.get("message") or ""
            if tipo == "error" and _RE_RECONECTANDO.match(str(motivo)):
                return  # o Codex segue tentando sozinho; se não conseguir, o turno falha e aí vale
            self.est.marcador_erro = str(motivo) or "erro"


_INTERPRETADORES = {
    "claude-stream-json": _InterpretadorClaudeStreamJson,
    "codex-json": _InterpretadorCodexJson,
}


def _classificar_saida(texto: str, provedor, cli: dict, segredos) -> Optional[erros.ErroProvedor]:
    if not texto:
        return None
    red = rede.redigir(texto, *segredos)
    if _RE_AUTH.search(red):
        return erros.ErroAutenticacao(
            f"É preciso entrar na sua assinatura. Rode `{cli.get('entrar', '')}` no terminal.",
            provedor=provedor.id,
            detalhe=red[:500],
        )
    if _RE_LIMITE.search(red):
        erro = erros.ErroLimite(
            red.strip()[:400] or "Limite de uso da assinatura atingido. Tente de novo mais tarde.",
            provedor=provedor.id,
            detalhe=red[:500],
        )
        # O limite da assinatura (janela de horas) não passa em segundos: repetir só gasta tempo.
        erro.recuperavel = False
        return erro
    return None


def _erro_servidor(texto: str, provedor, segredos) -> erros.ErroServidor:
    fim = rede.redigir((texto or "").strip(), *segredos)
    if len(fim) > 400:
        fim = "…" + fim[-400:]
    msg = f"O {_rotulo_app(provedor)} respondeu com erro."
    if fim:
        msg += f" {fim}"
    return erros.ErroServidor(msg, provedor=provedor.id, detalhe=fim)


def _ler_stderr(proc, partes: list, evento_parada: threading.Event):
    try:
        while not evento_parada.is_set():
            chunk = proc.stderr.read(512)
            if not chunk:
                break
            partes.append(chunk)
            if sum(len(p) for p in partes) > _LIMITE_STDERR:
                break
    except (OSError, ValueError):
        pass


@adaptador("cli")
class AdaptadorCli(Adaptador):
    def __init__(self, provedor, chave=None):
        super().__init__(provedor, chave)
        self.usar_motor = False
        self.carregar_config = None

    def _resolver_esforco_pedido(self, req: Requisicao) -> str:
        nivel = esforco_valido(req.esforco)
        if nivel:
            return nivel
        for tarefa in ("assistente", "acoes", "doutor", "chat"):
            padrao = esforco_padrao_cli(tarefa)
            if padrao:
                return padrao
        return ""

    def _tentar_motor(self, req: Requisicao, comando: str, cli: dict) -> Optional[dict]:
        # Aqui dentro e não no topo: `utilitario` importa o driver do Codex, que importa este pacote de adaptadores.
        from ..agente.utilitario import motor_global

        instrucoes, pedido = _separar_instrucoes(req.mensagens)
        cfg = self.carregar_config() if self.carregar_config else {}
        esforco = self._resolver_esforco_pedido(req)
        params = agente_sessao.ParametrosSessao(
            provedor=self.provedor.id,
            nome=_rotulo_app(self.provedor),
            formato="codex-app-server",
            programa=[comando],
            modelo="" if (req.modelo or "").strip() in ("", "padrao") else req.modelo.strip(),
            esforco=esforco,
            acesso="leitura",
            instrucoes=instrucoes,
            cwd=os.path.expanduser("~"),
            ambiente=ambiente_cli(cli, comando),
            dica_login=cli.get("entrar") or "",
            timeout_inatividade=min(req.timeout, 120.0),
            timeout_total=req.timeout,
            cancel_check=req.cancel_check,
            somente_texto=True,
            enxuto=not _agente_completo(cfg),
        )
        try:
            res = motor_global().completar(params, pedido, req.on_text)
        except (erros.ErroAutenticacao, erros.ErroLimite, erros.ErroRede):
            # O `exec` falharia do mesmo jeito (e depois de esperar tudo de novo, no caso do tempo esgotado).
            raise
        except erros.ErroProvedor:
            # O app-server não existe nesta versão, caiu ou recusou o pedido: o `exec` ainda pode atender.
            return None
        uso_dict = None
        if res.uso:
            uso_dict = uso(res.uso.get("tokens_entrada"), res.uso.get("tokens_saida"))
        return resultado(
            content=res.texto,
            tool_calls=[],
            usage=uso_dict,
            modelo=res.modelo or (None if req.modelo in ("", "padrao") else req.modelo),
            finish_reason="stop",
        )

    def executar(self, req: Requisicao) -> dict:
        cli = self.provedor.cli or {}
        if req.ferramentas:
            raise erros.ErroSemFerramentas(
                f"{self.provedor.nome} não aceita ferramentas do Clippit.",
                provedor=self.provedor.id,
            )
        achado = programas.achar(self.provedor)
        if achado is None:
            raise erros.ErroConfiguracao(_mensagem_nao_instalado(self.provedor), provedor=self.provedor.id)
        comando = achado.caminho

        agente_fmt = ((cli.get("agente") or {}).get("formato") or "")
        if self.usar_motor and agente_fmt == "codex-app-server":
            via_motor = self._tentar_motor(req, comando, cli)
            if via_motor is not None:
                return via_motor

        formato = cli.get("formato") or ""
        fab = _INTERPRETADORES.get(formato)
        if fab is None:
            raise erros.ErroConfiguracao(
                f"Formato de saída '{formato}' não configurado para {self.provedor.nome}.",
                provedor=self.provedor.id,
            )

        modelo = (req.modelo or "").strip()
        if modelo and modelo != "padrao" and not cli_modelos.ID_MODELO.match(modelo):
            # O nome vai para a linha de comando do programa: nada que pareça outra opção.
            raise erros.ErroConfiguracao(
                f"O nome do modelo para o {_rotulo_app(self.provedor)} não é válido: {modelo[:60]!r}. "
                "Escolha de novo em Configurações → Inteligência artificial → Nuvem e assinaturas.",
                provedor=self.provedor.id)

        limitador = _LimitadorOnText(req.on_text)
        interpretador = fab(limitador)
        prompt = _achatar_mensagens(req.mensagens)
        argv = [comando, *_argv_exec(cli, req.modelo, req.esforco)]
        env = ambiente_cli(cli, comando)
        stderr_partes: list = []
        parar_stderr = threading.Event()
        proc: Optional[subprocess.Popen] = None
        timer: Optional[threading.Timer] = None
        matou_por_tempo = False

        def _timeout_sem_linha():
            nonlocal matou_por_tempo
            matou_por_tempo = True
            if proc and proc.poll() is None:
                programas.matar_grupo(proc)

        try:
            with tempfile.TemporaryDirectory() as tmpdir:
                try:
                    proc = subprocess.Popen(
                        argv,
                        stdin=subprocess.PIPE,
                        stdout=subprocess.PIPE,
                        stderr=subprocess.PIPE,
                        cwd=tmpdir,
                        env=env,
                        encoding="utf-8",
                        errors="replace",
                        bufsize=1,
                        start_new_session=True,
                    )
                except OSError as e:
                    raise erros.ErroConfiguracao(
                        f"Não consegui abrir o {_rotulo_app(self.provedor)}: {e.strerror or 'erro desconhecido'}.",
                        provedor=self.provedor.id,
                    ) from None
                thr_err = threading.Thread(
                    target=_ler_stderr, args=(proc, stderr_partes, parar_stderr), daemon=True)
                thr_err.start()
                assert proc.stdin is not None
                try:
                    proc.stdin.write(prompt)
                    proc.stdin.close()
                except OSError:
                    pass  # o programa saiu antes de ler o pedido: a saída dele diz por quê

                timer = threading.Timer(req.timeout, _timeout_sem_linha)
                timer.start()
                ultima_linha = time.time()
                assert proc.stdout is not None

                while True:
                    if req.cancel_check:
                        req.cancel_check()
                    prontos, _, _ = select.select([proc.stdout], [], [], 0.25)
                    if prontos:
                        linha = proc.stdout.readline()
                        if linha == "":
                            if proc.poll() is not None:
                                break
                            continue
                        timer.cancel()
                        timer = threading.Timer(req.timeout, _timeout_sem_linha)
                        timer.start()
                        ultima_linha = time.time()
                        interpretador.linha(linha.rstrip("\n"))
                    elif proc.poll() is not None:
                        # Último pedaço sem newline
                        resto = proc.stdout.read()
                        if resto:
                            for ln in resto.splitlines():
                                interpretador.linha(ln)
                        break
                    elif time.time() - ultima_linha > req.timeout:
                        programas.matar_grupo(proc)
                        raise erros.ErroRede(
                            f"O {_rotulo_app(self.provedor)} demorou demais para responder.",
                            provedor=self.provedor.id,
                        )

                parar_stderr.set()
                thr_err.join(timeout=2)
                codigo = proc.wait()
                stderr_txt = "".join(stderr_partes)
                est = interpretador.est
                limitador.finalizar(est.texto)

                if matou_por_tempo and not est.texto:
                    raise erros.ErroRede(
                        f"O {_rotulo_app(self.provedor)} demorou demais para responder.",
                        provedor=self.provedor.id,
                    )

                texto_erro = "\n".join(
                    x for x in (est.marcador_erro, stderr_txt) if x
                )
                if est.marcador_erro:
                    espec = _classificar_saida(texto_erro, self.provedor, cli, self.segredos)
                    if espec:
                        raise espec
                    raise _erro_servidor(texto_erro, self.provedor, self.segredos)
                if codigo != 0:
                    espec = _classificar_saida(texto_erro, self.provedor, cli, self.segredos)
                    if espec:
                        raise espec
                    raise _erro_servidor(texto_erro, self.provedor, self.segredos)

                return resultado(
                    content=est.texto,
                    tool_calls=[],
                    usage=est.usage,
                    modelo=est.modelo or (None if req.modelo in ("", "padrao") else req.modelo),
                    finish_reason="stop",
                )
        except erros.ErroProvedor:
            if proc and proc.poll() is None:
                programas.matar_grupo(proc)
            raise
        finally:
            if timer:
                timer.cancel()
            if proc:
                for fluxo in (proc.stdout, proc.stderr, proc.stdin):
                    if fluxo:
                        try:
                            fluxo.close()
                        except OSError:
                            pass
                if proc.poll() is None:
                    programas.matar_grupo(proc)

    def sugeridos(self) -> list:
        """Os modelos que o catálogo sugere, com nome legível (a lista do programa precisa dele rodando)."""
        ids = (self.provedor.modelos or {}).get("sugeridos") or []
        return [modelo_info(mid, nome=cli_modelos.NOMES_SUGERIDOS.get(mid, mid)) for mid in ids]

    def listar_modelos(self, timeout: float = 15) -> list:
        """Os modelos e níveis de esforço que o programa oferece à conta, perguntados a ele (`cli.sonda` do
        catálogo). Programa sem sonda: a lista sugerida do catálogo. Erro: programa não instalado ou que não
        respondeu; quem chama cai para a lista sugerida."""
        cli = self.provedor.cli or {}
        sonda = cli.get("sonda") or {}
        leitura = cli_modelos.SONDAS.get(sonda.get("formato") or "")
        if leitura is None:
            return self.sugeridos()
        achado = programas.achar(self.provedor)
        if achado is None:
            raise erros.ErroConfiguracao(_mensagem_nao_instalado(self.provedor), provedor=self.provedor.id)
        ler, converter = leitura
        try:
            modelos = converter(ler(achado.caminho, sonda.get("args") or [], ambiente_cli(cli, achado.caminho),
                                    timeout))
        except cli_modelos.SondaFalhou as e:
            raise erros.ErroServidor(
                f"Não consegui perguntar ao {_rotulo_app(self.provedor)} quais modelos a sua conta tem.",
                provedor=self.provedor.id, detalhe=str(e)) from None
        if not modelos:
            raise erros.ErroServidor(
                f"O {_rotulo_app(self.provedor)} não informou nenhum modelo.", provedor=self.provedor.id)
        return modelos

    def status(self) -> Optional[dict]:
        """Se o programa está instalado (e onde), qual a versão e se a pessoa já entrou na conta.
        `comando` é o nome do programa; `caminho`, onde ele foi achado ("" se não foi)."""
        cli = self.provedor.cli or {}
        nome = cli.get("comando") or ""
        dica = cli.get("entrar") or ""
        achado = programas.achar(self.provedor)
        if achado is None:
            return {"instalado": False, "logado": False, "comando": nome, "caminho": "", "origem": "",
                    "versao": "", "conta": "", "dica_login": dica}
        logado, conta = _consultar_login(cli, achado.caminho)
        return {
            "instalado": True,
            "logado": logado,
            "comando": nome,
            "caminho": achado.caminho,
            "origem": achado.origem,
            "versao": programas.versao(achado.caminho),
            "conta": conta,
            "dica_login": dica,
        }

    def testar(self, timeout: float = 15) -> dict:
        st = self.status() or {}
        app = _rotulo_app(self.provedor)
        if not st.get("instalado"):
            return teste(False, _mensagem_nao_instalado(self.provedor))
        if not st.get("logado"):
            entrar = st.get("dica_login") or self.provedor.cli.get("entrar", "")
            return teste(False, f"Falta entrar na conta: use o botão Entrar ou rode `{entrar}` no terminal.")
        return teste(True, f"{app} instalado e com login ativo.")