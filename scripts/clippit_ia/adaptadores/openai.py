"""Adaptador do protocolo OpenAI (chat/completions).

Cobre OpenRouter, OpenAI, Groq, Together, Gemini (modo OpenAI), Ollama, LM Studio, qualquer
endereço compatível e o llama-server local (`extras_locais`, sem `enviar_modelo`).
"""

from __future__ import annotations

import json
import re
import time

from .. import erros, rede
from ..base import adaptador, Adaptador, Requisicao, mesclar, modelo_info, resultado, teste, uso

# ids que claramente não são de chat
_NAO_CHAT = re.compile(
    r"(embed|whisper|tts|dall[\-_]?e|moderation|transcribe|^(text-)?embedding|"
    r"^audio|^image|^realtime|babbage|davinci)",
    re.I,
)
# famílias conhecidas com visão (quando a API não diz)
_VISAO_HEUR = re.compile(r"^(gpt-4o|gpt-4\.1|gpt-5|o[134])", re.I)

# a tela mostra o texto crescendo; mais de ~8 atualizações por segundo só gasta CPU
_INTERVALO_ON_TEXT = 0.12

# `error.code` em formato de texto (OpenAI e compatíveis) -> status HTTP equivalente
_CODIGO_TEXTO = {
    "invalid_api_key": 401,
    "insufficient_quota": 402,
    "rate_limit_exceeded": 429,
    "model_not_found": 404,
}


def _cabecalhos(provedor, chave):
    auth = provedor.auth or {}
    tipo = auth.get("tipo", "bearer")
    cab = dict(provedor.cabecalhos or {})
    if tipo == "bearer" and chave:
        cab["Authorization"] = f"Bearer {chave}"
    elif tipo == "header" and chave:
        cab[auth.get("cabecalho", "x-api-key")] = chave
    return cab


def _normalizar_tool_calls(brutos):
    """Garante `id` (único) e `arguments` em texto em cada chamada de ferramenta."""
    saida = []
    for i, tc in enumerate(brutos or []):
        fn = tc.get("function") or {}
        args = fn.get("arguments", "")
        if not isinstance(args, str):
            args = json.dumps(args)
        saida.append({
            "id": tc.get("id") or f"call_{i}",
            "type": "function",
            "function": {"name": fn.get("name") or "", "arguments": args},
        })
    return saida


def _codigo_do_erro(err):
    """Status HTTP que um `error` dentro do corpo representa (a OpenRouter manda número; outros, texto)."""
    codigo = err.get("code") if isinstance(err, dict) else None
    if isinstance(codigo, str) and codigo in _CODIGO_TEXTO:
        return _CODIGO_TEXTO[codigo]
    try:
        codigo = int(codigo)
    except (TypeError, ValueError):
        return 500
    return codigo if 100 <= codigo <= 599 else 500


def _levantar_erro_do_corpo(dados, provedor, segredos):
    """A OpenRouter às vezes responde 200 com {"error": ...}; isso é erro do mesmo jeito."""
    err = dados.get("error")
    if not err:
        return
    msg = (err.get("message") if isinstance(err, dict) else None) or str(err)
    raise rede.erro_por_status(_codigo_do_erro(err), msg, provedor, segredos)


def _texto_da_mensagem(msg, provedor):
    refusal = msg.get("refusal")
    if refusal:
        texto = rede.redigir(str(refusal).strip())[:300]
        raise erros.ErroConteudo(
            f"O modelo recusou responder{f': {texto}' if texto else '.'}",
            provedor=getattr(provedor, "id", None),
        )
    content = msg.get("content")
    if content is None:
        return ""
    if isinstance(content, list):
        partes = []
        for parte in content:
            if isinstance(parte, dict) and parte.get("type") == "text":
                partes.append(parte.get("text") or "")
        return "".join(partes)
    return str(content)


def _interpretar_resposta(dados, provedor, segredos):
    _levantar_erro_do_corpo(dados, provedor, segredos)
    escolhas = dados.get("choices") or []
    if not escolhas:
        raise rede.erro_por_status(500, "Resposta vazia do provedor.", provedor, segredos)
    msg = escolhas[0].get("message") or {}
    usage = dados.get("usage")
    return resultado(
        content=_texto_da_mensagem(msg, provedor),
        tool_calls=_normalizar_tool_calls(msg.get("tool_calls")),
        usage=uso(usage.get("prompt_tokens"), usage.get("completion_tokens")) if usage else None,
        modelo=dados.get("model"),
        finish_reason=escolhas[0].get("finish_reason"),
    )


def _montar_corpo(req: Requisicao, provedor):
    compat = provedor.compat or {}
    corpo = {"messages": req.mensagens}
    if compat.get("enviar_modelo", True) and req.modelo:
        corpo["model"] = req.modelo
    if req.temperatura is not None:
        ignorar = compat.get("temperatura_ignorar")
        if not ignorar or not re.search(ignorar, req.modelo or ""):
            corpo["temperature"] = req.temperatura
    if req.max_tokens is not None:
        corpo[compat.get("max_tokens_param", "max_tokens")] = req.max_tokens
    if req.ferramentas:
        corpo["tools"] = req.ferramentas
    if req.stream:
        corpo["stream"] = True
        if compat.get("stream_usage"):
            corpo["stream_options"] = {"include_usage": True}
    if compat.get("models_array") and req.modelo and req.alternativos:
        corpo["models"] = [req.modelo, *req.alternativos]
    corpo = mesclar(mesclar(corpo, provedor.extras or {}), req.extras or {})
    if compat.get("extras_locais"):
        corpo = mesclar(corpo, req.extras_locais or {})
    return corpo


class _Acumulador:
    """Junta os pedaços de um stream SSE numa resposta só (texto, chamadas de ferramenta, uso)."""

    def __init__(self, on_text):
        self.on_text = on_text
        self.content = ""
        self.chamadas = {}  # index -> chamada em construção
        self.finish_reason = None
        self.modelo = None
        self.usage = None
        self._ultimo_on_text = 0.0

    def adicionar(self, dados):
        if dados.get("model"):
            self.modelo = dados["model"]
        usage = dados.get("usage")
        if usage:  # no fim do stream, em um pedaço sem `choices`
            self.usage = uso(usage.get("prompt_tokens"), usage.get("completion_tokens"))
        escolhas = dados.get("choices") or []
        if not escolhas:
            return
        delta = escolhas[0].get("delta") or {}
        pedaco = delta.get("content")
        if pedaco:
            if isinstance(pedaco, list):
                pedaco = "".join(
                    p.get("text") or "" for p in pedaco if isinstance(p, dict) and p.get("type") == "text")
            self._texto(pedaco)
        for tc in delta.get("tool_calls") or []:
            self._chamada(tc)
        if escolhas[0].get("finish_reason"):
            self.finish_reason = escolhas[0]["finish_reason"]

    def _texto(self, pedaco):
        self.content += pedaco
        agora = time.time()
        if self.on_text and agora - self._ultimo_on_text > _INTERVALO_ON_TEXT:
            self._ultimo_on_text = agora
            self.on_text(self.content)

    def _chamada(self, tc):
        c = self.chamadas.setdefault(
            tc.get("index", 0),
            {"id": "", "type": "function", "function": {"name": "", "arguments": ""}},
        )
        c["id"] = tc.get("id") or c["id"]
        fn = tc.get("function") or {}
        nome = fn.get("name") or ""
        # alguns servidores repetem o nome inteiro em todo pedaço; o certo é ele vir uma vez só
        if nome and nome != c["function"]["name"]:
            c["function"]["name"] += nome
        c["function"]["arguments"] += fn.get("arguments") or ""

    def resultado(self):
        if self.on_text and self.content:
            self.on_text(self.content)  # o último pedaço pode ter caído no intervalo do limitador
        chamadas = _normalizar_tool_calls([self.chamadas[k] for k in sorted(self.chamadas)])
        return resultado(content=self.content, tool_calls=chamadas, usage=self.usage,
                         modelo=self.modelo, finish_reason=self.finish_reason)


@adaptador("openai")
class AdaptadorOpenAI(Adaptador):
    def executar(self, req: Requisicao) -> dict:
        self.exigir_chave()
        url = rede.juntar(self.provedor.base_url, "/chat/completions")
        corpo = _montar_corpo(req, self.provedor)
        kw = dict(timeout=req.timeout, provedor=self.provedor, segredos=self.segredos,
                  cabecalhos=_cabecalhos(self.provedor, self.chave))
        if not req.stream:
            return _interpretar_resposta(rede.json_post(url, corpo, **kw), self.provedor, self.segredos)
        acumulador = _Acumulador(req.on_text)
        with rede.abrir(url, corpo=corpo, **kw) as resp:
            for _evento, pedaco in rede.eventos_sse(
                    resp, cancel_check=req.cancel_check, provedor=self.provedor, segredos=self.segredos):
                try:
                    dados = json.loads(pedaco)
                except ValueError:
                    continue
                _levantar_erro_do_corpo(dados, self.provedor, self.segredos)
                acumulador.adicionar(dados)
        return acumulador.resultado()

    def listar_modelos(self, timeout: float = 15) -> list:
        cfg = self.provedor.modelos or {}
        fonte = cfg.get("fonte")
        if not fonte:
            return []
        if not cfg.get("publico"):
            self.exigir_chave()
        url = rede.juntar(self.provedor.base_url, fonte.get("caminho", "/models"))
        dados = rede.json_get(url, timeout=timeout, provedor=self.provedor, segredos=self.segredos,
                              cabecalhos=_cabecalhos(self.provedor, self.chave))
        return _interpretar_modelos(dados, cfg.get("formato", "openai"))

    def testar(self, timeout: float = 15) -> dict:
        if self.provedor.precisa_chave and not self.chave:
            return teste(False, f"Falta a chave de {self.provedor.nome}. "
                                "Salve em Configurações → Inteligência artificial → Nuvem e assinaturas.")
        cfg_teste = (self.provedor.auth or {}).get("teste")
        try:
            if not cfg_teste:
                if not (self.provedor.modelos or {}).get("fonte"):
                    return teste(True, "Conectado.")
                n = len(self.listar_modelos(timeout=timeout))
                return teste(True, f"Conectado. {n} modelos disponíveis.")
            url = rede.juntar(self.provedor.base_url, cfg_teste.get("caminho", "/models"))
            dados = rede.ler_json(
                rede.abrir(url, metodo=cfg_teste.get("metodo", "GET"), timeout=timeout,
                           provedor=self.provedor, segredos=self.segredos,
                           cabecalhos=_cabecalhos(self.provedor, self.chave)),
                self.provedor, self.segredos)
            formatador = _FORMATADORES_TESTE.get(cfg_teste.get("formato"))
            if formatador:
                return formatador(dados)
            formato = (self.provedor.modelos or {}).get("formato", "openai")
            return teste(True, f"Conectado. {len(_interpretar_modelos(dados, formato))} modelos disponíveis.")
        except erros.ErroProvedor as e:
            return teste(False, e.mensagem)


def _dolar(valor):
    return f"US$ {valor:.2f}".replace(".", ",")


def _teste_openrouter(dados):
    """Resposta de GET /key da OpenRouter: quanto da chave já foi usado."""
    info = (dados or {}).get("data") or {}
    limite, restante, usado = info.get("limit"), info.get("limit_remaining"), info.get("usage")
    gratis = bool(info.get("is_free_tier"))
    if gratis:
        msg = "Chave válida (plano gratuito)."
    elif limite is not None and usado is not None:
        msg = f"Chave válida. Usou {_dolar(usado)} de {_dolar(limite)}."
    elif usado is not None:
        msg = f"Chave válida. Usou {_dolar(usado)} até agora."
    else:
        msg = "Chave válida."
    return teste(True, msg, uso=usado, limite=limite, restante=restante, gratis=gratis)


_FORMATADORES_TESTE = {"openrouter": _teste_openrouter}


def _preco_por_milhao(texto):
    """US$ por milhão de tokens. Os roteadores do OpenRouter mandam "-1": o preço depende do modelo que
    acabar respondendo. Isso é "não informado", e não um preço (nem "grátis")."""
    try:
        valor = float(texto) * 1_000_000
    except (TypeError, ValueError):
        return None
    return valor if valor >= 0 else None


def _modelos_openrouter(dados):
    saida = []
    for item in (dados or {}).get("data") or []:
        arch = item.get("architecture") or {}
        if "text" not in (arch.get("output_modalities") or []):
            continue
        mid = item.get("id") or ""
        pricing = item.get("pricing") or {}
        entrada, saida_preco = _preco_por_milhao(pricing.get("prompt")), _preco_por_milhao(pricing.get("completion"))
        saida.append(modelo_info(
            mid,
            nome=item.get("name") or mid,
            contexto=item.get("context_length"),
            gratis=mid.endswith(":free") or (entrada == 0 and saida_preco == 0),
            tools="tools" in (item.get("supported_parameters") or []),
            visao="image" in (arch.get("input_modalities") or []),
            entrada=entrada,
            saida=saida_preco,
        ))
    return saida


def _modelos_openai(dados):
    itens = dados if isinstance(dados, list) else (dados or {}).get("data") or []
    saida = []
    for item in itens:
        mid = item.get("id") if isinstance(item, dict) else str(item)
        if not mid or _NAO_CHAT.search(mid):
            continue
        nome = item.get("name", mid) if isinstance(item, dict) else mid
        saida.append(modelo_info(mid, nome=nome, tools=None, visao=True if _VISAO_HEUR.search(mid) else None))
    return saida


def _modelos_gemini(dados):
    saida = []
    for item in (dados or {}).get("data") or []:
        mid = (item.get("id") or "").removeprefix("models/")
        if not mid or any(x in mid.lower() for x in ("embed", "aqa", "imagen", "veo", "tts")):
            continue
        saida.append(modelo_info(mid, nome=item.get("name") or mid, tools=True, visao=True))
    return saida


_FORMATOS_MODELOS = {"openrouter": _modelos_openrouter, "gemini": _modelos_gemini}


def _interpretar_modelos(dados, formato):
    return _FORMATOS_MODELOS.get(formato, _modelos_openai)(dados)
