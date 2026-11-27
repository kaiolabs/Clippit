"""Adaptador do protocolo OpenAI (chat/completions).

Cobre OpenRouter, OpenAI, Groq, Together, Gemini via compat OpenAI, Ollama, LM Studio
e o llama-server local (extras_locais, sem enviar_modelo).
"""

from __future__ import annotations

import json
import re
import time

from .. import erros, rede
from ..base import adaptador, Adaptador, Requisicao, mesclar, modelo_info, resultado, teste, uso

# ids que claramente não são chat
_NAO_CHAT = re.compile(
    r"(embed|whisper|tts|dall[\-_]?e|moderation|transcribe|^(text-)?embedding|"
    r"^audio|^image|^realtime|babbage|davinci)",
    re.I,
)
# famílias conhecidas com visão (quando a API não diz)
_VISAO_HEUR = re.compile(r"^(gpt-4o|gpt-4\.1|gpt-5|o[134])", re.I)


def _cabecalhos(provedor, chave):
    auth = provedor.auth or {}
    tipo = auth.get("tipo", "bearer")
    cab = dict(provedor.cabecalhos or {})
    if tipo == "bearer" and chave:
        cab["Authorization"] = f"Bearer {chave}"
    elif tipo == "header" and chave:
        cab[auth.get("cabecalho", "x-api-key")] = chave
    return cab


def _exigir_chave(adaptador):
    if adaptador.provedor.precisa_chave and not adaptador.chave:
        raise erros.ErroConfiguracao(
            f"Falta a chave de {adaptador.provedor.nome}. Salve em Provedores de IA.",
            provedor=adaptador.provedor.id,
        )


def _normalizar_tool_calls(brutos, gerar_id=True):
    """Garante id e arguments em texto."""
    saida = []
    for i, tc in enumerate(brutos or []):
        fn = tc.get("function") or {}
        args = fn.get("arguments", "")
        if not isinstance(args, str):
            args = json.dumps(args)
        tid = tc.get("id") or (f"call_{i}" if gerar_id else "")
        saida.append({
            "id": tid,
            "type": "function",
            "function": {"name": fn.get("name") or "", "arguments": args},
        })
    return saida


def _erro_no_corpo(dados, provedor, segredos):
    """OpenRouter às vezes manda 200 com {"error": ...} e/ou choices vazio."""
    err = dados.get("error")
    if not err:
        return
    if isinstance(err, dict):
        codigo = err.get("code", 500)
        msg = err.get("message") or str(err)
    else:
        codigo, msg = 500, str(err)
    raise rede.erro_por_status(int(codigo), msg, provedor, segredos)


def _interpretar_resposta(dados, provedor, segredos):
    _erro_no_corpo(dados, provedor, segredos)
    escolhas = dados.get("choices") or []
    if not escolhas:
        raise rede.erro_por_status(500, "Resposta vazia do provedor.", provedor, segredos)
    msg = escolhas[0].get("message") or {}
    usage = dados.get("usage")
    u = None
    if usage:
        u = uso(usage.get("prompt_tokens"), usage.get("completion_tokens"))
    return resultado(
        content=msg.get("content") or "",
        tool_calls=_normalizar_tool_calls(msg.get("tool_calls")),
        usage=u,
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


def _processar_chunk_sse(pedaco, content, calls, on_text, ultimo_on_text):
    """Acumula um pedaço OpenAI SSE; devolve content e ultimo_on_text atualizados."""
    try:
        dados = json.loads(pedaco)
    except ValueError:
        return content, calls, ultimo_on_text, None, None, None
    choices = dados.get("choices") or []
    if not choices:
        usage = dados.get("usage")
        u = uso(usage.get("prompt_tokens"), usage.get("completion_tokens")) if usage else None
        return content, calls, ultimo_on_text, None, u, dados.get("model")
    delta = choices[0].get("delta") or {}
    if delta.get("content"):
        content += delta["content"]
        if on_text and time.time() - ultimo_on_text > 0.12:
            ultimo_on_text = time.time()
            on_text(content)
    for tc in delta.get("tool_calls") or []:
        c = calls.setdefault(
            tc.get("index", 0),
            {"id": "", "type": "function", "function": {"name": "", "arguments": ""}},
        )
        c["id"] = tc.get("id") or c["id"]
        fn = tc.get("function") or {}
        c["function"]["name"] += fn.get("name") or ""
        c["function"]["arguments"] += fn.get("arguments") or ""
    fr = choices[0].get("finish_reason")
    return content, calls, ultimo_on_text, fr, None, dados.get("model")


@adaptador("openai")
class AdaptadorOpenAI(Adaptador):
    def executar(self, req: Requisicao) -> dict:
        _exigir_chave(self)
        url = rede.juntar(self.provedor.base_url, "/chat/completions")
        corpo = _montar_corpo(req, self.provedor)
        cab = _cabecalhos(self.provedor, self.chave)
        seg = (self.chave,) if self.chave else ()
        kw = dict(timeout=req.timeout, provedor=self.provedor, segredos=seg, cabecalhos=cab)
        if not req.stream:
            return _interpretar_resposta(
                rede.json_post(url, corpo, **kw), self.provedor, seg)
        return self._executar_stream(url, corpo, req, kw, seg)

    def _executar_stream(self, url, corpo, req, kw, seg):
        content, calls = "", {}
        ultimo_on_text, finish_reason, modelo, usage = 0.0, None, None, None
        with rede.abrir(url, corpo=corpo, **kw) as resp:
            for _evento, pedaco in rede.eventos_sse(
                    resp, cancel_check=req.cancel_check, provedor=self.provedor, segredos=seg):
                try:
                    dados = json.loads(pedaco)
                except ValueError:
                    continue
                if "error" in dados:
                    err = dados["error"]
                    if isinstance(err, dict):
                        cod = int(err.get("code", 500))
                        msg = err.get("message") or str(err)
                    else:
                        cod, msg = 500, str(err)
                    raise rede.erro_por_status(cod, msg, self.provedor, seg)
                content, calls, ultimo_on_text, fr, u, mod = _processar_chunk_sse(
                    pedaco, content, calls, req.on_text, ultimo_on_text)
                if fr is not None:
                    finish_reason = fr
                if u is not None:
                    usage = u
                if mod is not None:
                    modelo = mod
        if req.on_text and content:
            req.on_text(content)
        lista_calls = [_normalizar_tool_calls([calls[k]])[0] for k in sorted(calls)]
        return resultado(content=content, tool_calls=lista_calls, usage=usage,
                         modelo=modelo, finish_reason=finish_reason)

    def listar_modelos(self, timeout: float = 15) -> list:
        _exigir_chave(self)
        fonte = (self.provedor.modelos or {}).get("fonte")
        if not fonte:
            return []
        caminho = fonte.get("caminho", "/models")
        url = rede.juntar(self.provedor.base_url, caminho)
        cab = _cabecalhos(self.provedor, self.chave)
        seg = (self.chave,) if self.chave else ()
        dados = rede.json_get(
            url, timeout=timeout, provedor=self.provedor, segredos=seg, cabecalhos=cab)
        formato = (self.provedor.modelos or {}).get("formato", "openai")
        if formato == "openrouter":
            return _modelos_openrouter(dados)
        if formato == "gemini":
            return _modelos_gemini(dados)
        return _modelos_openai(dados)

    def testar(self, timeout: float = 15) -> dict:
        if self.provedor.precisa_chave and not self.chave:
            return teste(False, f"Falta a chave de {self.provedor.nome}. Salve em Provedores de IA.")
        auth = self.provedor.auth or {}
        teste_cfg = auth.get("teste")
        cab = _cabecalhos(self.provedor, self.chave)
        seg = (self.chave,) if self.chave else ()
        try:
            if teste_cfg:
                url = rede.juntar(self.provedor.base_url, teste_cfg.get("caminho", "/key"))
                metodo = teste_cfg.get("metodo", "GET")
                dados = rede.ler_json(
                    rede.abrir(url, metodo=metodo, timeout=timeout, provedor=self.provedor,
                               segredos=seg, cabecalhos=cab),
                    self.provedor, seg)
                caminho = teste_cfg.get("caminho", "")
                if "/key" in caminho:
                    return _teste_openrouter_key(dados)
                formato = (self.provedor.modelos or {}).get("formato", "openai")
                if formato == "openrouter":
                    n = len(_modelos_openrouter(dados))
                elif formato == "gemini":
                    n = len(_modelos_gemini(dados))
                else:
                    n = len(_modelos_openai(dados))
                return teste(True, f"Conectado. {n} modelos disponíveis.")
            fonte = (self.provedor.modelos or {}).get("fonte")
            if not fonte:
                return teste(True, "Conectado.")
            lista = self.listar_modelos(timeout=timeout)
            return teste(True, f"Conectado. {len(lista)} modelos disponíveis.")
        except erros.ErroProvedor as e:
            return teste(False, e.mensagem)


def _teste_openrouter_key(dados):
    info = (dados or {}).get("data") or {}
    limite = info.get("limit")
    restante = info.get("limit_remaining")
    uso_val = info.get("usage")
    gratis = info.get("is_free_tier")
    if gratis:
        msg = "Chave válida (plano gratuito)."
    elif limite is not None and uso_val is not None:
        msg = (f"Chave válida. Usou US$ {uso_val:.2f} de US$ {limite:.2f}."
               .replace(".", ","))
    else:
        msg = "Chave válida."
    return teste(
        True, msg, uso=uso_val, limite=limite, restante=restante, gratis=bool(gratis))


def _preco_por_milhao(texto):
    if texto is None:
        return None
    try:
        return float(texto) * 1_000_000
    except (TypeError, ValueError):
        return None


def _modelos_openrouter(dados):
    saida = []
    for item in (dados or {}).get("data") or []:
        arch = item.get("architecture") or {}
        saidas = arch.get("output_modalities") or []
        if "text" not in saidas:
            continue
        mid = item.get("id") or ""
        pricing = item.get("pricing") or {}
        pe = _preco_por_milhao(pricing.get("prompt"))
        ps = _preco_por_milhao(pricing.get("completion"))
        gratis = mid.endswith(":free") or (pe == 0 and ps == 0)
        params = item.get("supported_parameters") or []
        entradas = arch.get("input_modalities") or []
        saida.append(modelo_info(
            mid,
            nome=item.get("name") or mid,
            contexto=item.get("context_length"),
            gratis=gratis,
            tools="tools" in params,
            visao="image" in entradas,
            entrada=pe,
            saida=ps,
        ))
    return saida


def _modelos_openai(dados):
    if isinstance(dados, list):
        itens = dados
    else:
        itens = (dados or {}).get("data") or []
    saida = []
    for item in itens:
        mid = item.get("id") if isinstance(item, dict) else str(item)
        if not mid or _NAO_CHAT.search(mid):
            continue
        visao = _VISAO_HEUR.search(mid) is not None
        nome = item.get("name", mid) if isinstance(item, dict) else mid
        saida.append(modelo_info(mid, nome=nome, tools=None, visao=visao if visao else None))
    return saida


def _modelos_gemini(dados):
    saida = []
    for item in (dados or {}).get("data") or []:
        mid = (item.get("id") or "").removeprefix("models/")
        if not mid:
            continue
        lower = mid.lower()
        if any(x in lower for x in ("embed", "aqa", "imagen", "veo", "tts")):
            continue
        saida.append(modelo_info(mid, nome=item.get("name") or mid, tools=True, visao=True))
    return saida