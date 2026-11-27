"""Adaptador da API nativa da Anthropic (Messages)."""

from __future__ import annotations

import json
import re
import time

from .. import base, erros, rede
from ..base import adaptador, Adaptador, Requisicao, mesclar, modelo_info, resultado, teste, uso

_VERSAO = "2023-06-01"

# tipo do erro Anthropic -> código HTTP para erro_por_status
_CODIGO_ERRO = {
    "overloaded_error": 529,
    "rate_limit_error": 429,
    "authentication_error": 401,
    "permission_error": 403,
    "not_found_error": 404,
    "request_too_large": 413,
    "invalid_request_error": 400,
    "api_error": 500,
}

_STOP_PARA_FINISH = {
    "tool_use": "tool_calls",
    "end_turn": "stop",
    "stop_sequence": "stop",
    "max_tokens": "length",
}


def _cabecalhos(provedor, chave):
    auth = provedor.auth or {}
    cab = {"anthropic-version": _VERSAO, **(provedor.cabecalhos or {})}
    if auth.get("tipo", "header") == "header" and chave:
        cab[auth.get("cabecalho", "x-api-key")] = chave
    elif auth.get("tipo") == "bearer" and chave:
        cab["Authorization"] = f"Bearer {chave}"
    return cab


def _exigir_chave(adaptador):
    if adaptador.provedor.precisa_chave and not adaptador.chave:
        raise erros.ErroConfiguracao(
            f"Falta a chave de {adaptador.provedor.nome}. Salve em Provedores de IA.",
            provedor=adaptador.provedor.id,
        )


def _parte_imagem(parte):
    url = (parte.get("image_url") or {}).get("url") or ""
    if url.startswith("data:"):
        m = re.match(r"data:([^;]+);base64,(.+)", url, re.DOTALL)
        if m:
            return {"type": "image", "source": {"type": "base64", "media_type": m.group(1), "data": m.group(2)}}
    if url.startswith("http://") or url.startswith("https://"):
        return {"type": "image", "source": {"type": "url", "url": url}}
    return None


def _conteudo_usuario(content):
    if isinstance(content, str):
        return [{"type": "text", "text": content}] if content else []
    blocos = []
    for parte in content or []:
        if parte.get("type") == "text" and parte.get("text"):
            blocos.append({"type": "text", "text": parte["text"]})
        elif parte.get("type") == "image_url":
            img = _parte_imagem(parte)
            if img:
                blocos.append(img)
    return blocos


def _conteudo_assistant(msg):
    blocos = []
    content = msg.get("content")
    if isinstance(content, str) and content:
        blocos.append({"type": "text", "text": content})
    elif isinstance(content, list):
        blocos.extend(_conteudo_usuario(content))
    for tc in msg.get("tool_calls") or []:
        fn = tc.get("function") or {}
        args_raw = fn.get("arguments") or "{}"
        try:
            entrada = json.loads(args_raw) if isinstance(args_raw, str) else args_raw
        except ValueError:
            entrada = {}
        blocos.append({
            "type": "tool_use",
            "id": tc.get("id") or "",
            "name": fn.get("name") or "",
            "input": entrada if isinstance(entrada, dict) else {},
        })
    return blocos


def _traduzir_mensagens(mensagens):
    """OpenAI chat -> mensagens Anthropic + campo system."""
    sistema = []
    saida = []
    pendentes_tool = []

    def flush_tools():
        nonlocal pendentes_tool
        if pendentes_tool:
            saida.append({"role": "user", "content": list(pendentes_tool)})
            pendentes_tool = []

    for msg in mensagens or []:
        role = msg.get("role")
        if role == "system":
            texto = msg.get("content") or ""
            if isinstance(texto, list):
                texto = " ".join(
                    p.get("text", "") for p in texto if p.get("type") == "text")
            if texto:
                sistema.append(texto)
            continue
        if role == "tool":
            pendentes_tool.append({
                "type": "tool_result",
                "tool_use_id": msg.get("tool_call_id") or "",
                "content": msg.get("content") or "",
            })
            continue
        flush_tools()
        if role == "user":
            blocos = _conteudo_usuario(msg.get("content"))
            if blocos:
                saida.append({"role": "user", "content": blocos})
        elif role == "assistant":
            blocos = _conteudo_assistant(msg)
            if blocos:
                saida.append({"role": "assistant", "content": blocos})
    flush_tools()

    if saida and saida[0].get("role") != "user":
        saida.insert(0, {"role": "user", "content": [{"type": "text", "text": "(inicio da conversa)"}]})

    system = "\n\n".join(sistema) if sistema else None
    return system, saida


def _traduzir_ferramentas(ferramentas):
    saida = []
    for t in ferramentas or []:
        fn = t.get("function") or {}
        saida.append({
            "name": fn.get("name") or "",
            "description": fn.get("description") or "",
            "input_schema": fn.get("parameters") or {"type": "object", "properties": {}},
        })
    return saida


def _montar_corpo(req: Requisicao, provedor):
    system, mensagens = _traduzir_mensagens(req.mensagens)
    corpo = {
        "model": req.modelo,
        "messages": mensagens,
        "max_tokens": req.max_tokens if req.max_tokens is not None else 1024,
    }
    if system:
        corpo["system"] = system
    if req.temperatura is not None:
        corpo["temperature"] = min(1.0, req.temperatura)
    if req.ferramentas:
        corpo["tools"] = _traduzir_ferramentas(req.ferramentas)
    if req.stream:
        corpo["stream"] = True
    return mesclar(mesclar(corpo, provedor.extras or {}), req.extras or {})


def _interpretar_resposta(dados):
    content_texto = []
    tool_calls = []
    for bloco in dados.get("content") or []:
        if bloco.get("type") == "text":
            content_texto.append(bloco.get("text") or "")
        elif bloco.get("type") == "tool_use":
            tool_calls.append({
                "id": bloco.get("id") or "",
                "type": "function",
                "function": {
                    "name": bloco.get("name") or "",
                    "arguments": json.dumps(bloco.get("input") or {}),
                },
            })
    usage = dados.get("usage") or {}
    u = uso(usage.get("input_tokens"), usage.get("output_tokens"))
    stop = dados.get("stop_reason")
    return resultado(
        content="".join(content_texto),
        tool_calls=tool_calls,
        usage=u,
        modelo=dados.get("model"),
        finish_reason=_STOP_PARA_FINISH.get(stop, stop),
    )


@adaptador("anthropic")
class AdaptadorAnthropic(Adaptador):
    def executar(self, req: Requisicao) -> dict:
        _exigir_chave(self)
        url = rede.juntar(self.provedor.base_url, "/v1/messages")
        corpo = _montar_corpo(req, self.provedor)
        cab = _cabecalhos(self.provedor, self.chave)
        seg = (self.chave,) if self.chave else ()
        kw = dict(timeout=req.timeout, provedor=self.provedor, segredos=seg, cabecalhos=cab)
        if not req.stream:
            return _interpretar_resposta(rede.json_post(url, corpo, **kw))
        return self._executar_stream(url, corpo, req, kw, seg)

    def _executar_stream(self, url, corpo, req, kw, seg):
        content = ""
        tool_calls = []  # ordem dos blocos
        blocos = {}  # index -> {kind, id, name, arguments}
        ordem_blocos = []
        ultimo_on_text = 0.0
        finish_reason = None
        modelo = None
        usage = None
        input_tokens = 0

        with rede.abrir(url, corpo=corpo, **kw) as resp:
            for _evento, pedaco in rede.eventos_sse(
                    resp, cancel_check=req.cancel_check, provedor=self.provedor, segredos=seg):
                try:
                    ev = json.loads(pedaco)
                except ValueError:
                    continue
                tipo = ev.get("type")
                if tipo == "error":
                    err = ev.get("error") or {}
                    cod = _CODIGO_ERRO.get(err.get("type", ""), 500)
                    raise rede.erro_por_status(
                        cod, err.get("message") or str(err), self.provedor, seg)
                if tipo == "ping":
                    continue
                if tipo == "message_start":
                    msg = ev.get("message") or {}
                    modelo = msg.get("model") or modelo
                    u = (msg.get("usage") or {})
                    input_tokens = u.get("input_tokens") or input_tokens
                elif tipo == "content_block_start":
                    idx = ev.get("index", len(ordem_blocos))
                    cb = ev.get("content_block") or {}
                    if cb.get("type") == "text":
                        blocos[idx] = {"kind": "text", "text": cb.get("text") or ""}
                        ordem_blocos.append(idx)
                    elif cb.get("type") == "tool_use":
                        blocos[idx] = {
                            "kind": "tool",
                            "id": cb.get("id") or "",
                            "name": cb.get("name") or "",
                            "arguments": "",
                        }
                        ordem_blocos.append(idx)
                elif tipo == "content_block_delta":
                    idx = ev.get("index", 0)
                    delta = ev.get("delta") or {}
                    if delta.get("type") == "text_delta":
                        pedaco_texto = delta.get("text") or ""
                        if idx in blocos and blocos[idx]["kind"] == "text":
                            blocos[idx]["text"] = blocos[idx].get("text", "") + pedaco_texto
                        content += pedaco_texto
                        if req.on_text and time.time() - ultimo_on_text > 0.12:
                            ultimo_on_text = time.time()
                            req.on_text(content)
                    elif delta.get("type") == "input_json_delta":
                        if idx in blocos and blocos[idx]["kind"] == "tool":
                            blocos[idx]["arguments"] += delta.get("partial_json") or ""
                elif tipo == "message_delta":
                    d = ev.get("delta") or {}
                    stop = d.get("stop_reason")
                    if stop:
                        finish_reason = _STOP_PARA_FINISH.get(stop, stop)
                    u = ev.get("usage") or {}
                    if u.get("output_tokens") is not None:
                        usage = uso(input_tokens, u.get("output_tokens"))
                elif tipo == "message_stop":
                    pass

        if req.on_text and content:
            req.on_text(content)
        for idx in ordem_blocos:
            b = blocos.get(idx) or {}
            if b.get("kind") == "tool":
                tool_calls.append({
                    "id": b.get("id") or "",
                    "type": "function",
                    "function": {"name": b.get("name") or "", "arguments": b.get("arguments") or "{}"},
                })
        if usage is None and input_tokens:
            usage = uso(input_tokens, 0)
        return resultado(
            content=content, tool_calls=tool_calls, usage=usage,
            modelo=modelo, finish_reason=finish_reason)

    def listar_modelos(self, timeout: float = 15) -> list:
        _exigir_chave(self)
        url = rede.juntar(self.provedor.base_url, "/v1/models") + "?limit=1000"
        cab = _cabecalhos(self.provedor, self.chave)
        seg = (self.chave,) if self.chave else ()
        dados = rede.json_get(
            url, timeout=timeout, provedor=self.provedor, segredos=seg, cabecalhos=cab)
        saida = []
        for item in (dados or {}).get("data") or []:
            mid = item.get("id") or ""
            saida.append(modelo_info(
                mid,
                nome=item.get("display_name") or mid,
                tools=True,
                visao=True,
            ))
        return saida

    def testar(self, timeout: float = 15) -> dict:
        if self.provedor.precisa_chave and not self.chave:
            return teste(False, f"Falta a chave de {self.provedor.nome}. Salve em Provedores de IA.")
        url = rede.juntar(self.provedor.base_url, "/v1/models") + "?limit=1"
        cab = _cabecalhos(self.provedor, self.chave)
        seg = (self.chave,) if self.chave else ()
        try:
            rede.json_get(url, timeout=timeout, provedor=self.provedor, segredos=seg, cabecalhos=cab)
            return teste(True, "Conectado.")
        except erros.ErroProvedor as e:
            return teste(False, e.mensagem)