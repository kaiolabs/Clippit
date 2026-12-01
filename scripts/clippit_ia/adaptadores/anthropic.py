"""Adaptador da API nativa da Anthropic (Messages).

Traduz o formato interno (OpenAI chat) para `POST /v1/messages` e de volta: `system` vira campo
próprio, `tool_calls` viram blocos `tool_use`, mensagens `tool` viram `tool_result` num turno de
usuário, e o stream (SSE por `type`) é remontado numa resposta só.
"""

from __future__ import annotations

import json
import re
import time

from .. import erros, rede
from ..base import adaptador, Adaptador, Requisicao, mesclar, modelo_info, resultado, teste, uso

_VERSAO = "2023-06-01"
_MAX_TOKENS_PADRAO = 1024  # a API exige max_tokens
_INTERVALO_ON_TEXT = 0.12

# tipo do erro Anthropic -> status HTTP para erro_por_status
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
    tipo = auth.get("tipo", "header")
    if tipo == "header" and chave:
        cab[auth.get("cabecalho", "x-api-key")] = chave
    elif tipo == "bearer" and chave:
        cab["Authorization"] = f"Bearer {chave}"
    return cab


def _parte_imagem(parte):
    url = (parte.get("image_url") or {}).get("url") or ""
    if url.startswith("data:"):
        m = re.match(r"data:([^;]+);base64,(.+)", url, re.DOTALL)
        if m:
            return {"type": "image", "source": {"type": "base64", "media_type": m.group(1), "data": m.group(2)}}
    if url.startswith(("http://", "https://")):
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
        args = fn.get("arguments") or "{}"
        try:
            entrada = json.loads(args) if isinstance(args, str) else args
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
    """OpenAI chat -> (texto do `system`, mensagens Anthropic)."""
    sistema = []
    saida = []
    resultados_pendentes = []  # mensagens `tool` seguidas viram um único turno de usuário

    def despejar_resultados():
        if resultados_pendentes:
            saida.append({"role": "user", "content": list(resultados_pendentes)})
            resultados_pendentes.clear()

    for msg in mensagens or []:
        papel = msg.get("role")
        if papel == "system":
            texto = msg.get("content") or ""
            if isinstance(texto, list):
                texto = " ".join(p.get("text", "") for p in texto if p.get("type") == "text")
            if texto:
                sistema.append(texto)
        elif papel == "tool":
            resultados_pendentes.append({
                "type": "tool_result",
                "tool_use_id": msg.get("tool_call_id") or "",
                "content": msg.get("content") or "",
            })
        else:
            despejar_resultados()
            blocos = _conteudo_usuario(msg.get("content")) if papel == "user" else (
                _conteudo_assistant(msg) if papel == "assistant" else [])
            if blocos:
                saida.append({"role": papel, "content": blocos})
    despejar_resultados()

    if saida and saida[0]["role"] != "user":  # a API exige começar pelo usuário
        saida.insert(0, {"role": "user", "content": [{"type": "text", "text": "(início da conversa)"}]})
    return ("\n\n".join(sistema) if sistema else None), saida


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
        "max_tokens": req.max_tokens if req.max_tokens is not None else _MAX_TOKENS_PADRAO,
    }
    if system:
        corpo["system"] = system
    if req.temperatura is not None:
        corpo["temperature"] = min(1.0, req.temperatura)  # a escala da Anthropic vai só até 1
    if req.ferramentas:
        corpo["tools"] = _traduzir_ferramentas(req.ferramentas)
    if req.stream:
        corpo["stream"] = True
    return mesclar(mesclar(corpo, provedor.extras or {}), req.extras or {})


def _chamada(id, nome, argumentos):
    return {"id": id or "", "type": "function", "function": {"name": nome or "", "arguments": argumentos}}


def _interpretar_resposta(dados):
    texto, chamadas = [], []
    for bloco in dados.get("content") or []:
        if bloco.get("type") == "text":
            texto.append(bloco.get("text") or "")
        elif bloco.get("type") == "tool_use":
            chamadas.append(_chamada(bloco.get("id"), bloco.get("name"), json.dumps(bloco.get("input") or {})))
    usage = dados.get("usage") or {}
    stop = dados.get("stop_reason")
    return resultado(
        content="".join(texto),
        tool_calls=chamadas,
        usage=uso(usage.get("input_tokens"), usage.get("output_tokens")),
        modelo=dados.get("model"),
        finish_reason=_STOP_PARA_FINISH.get(stop, stop),
    )


class _Acumulador:
    """Junta os eventos SSE da Anthropic numa resposta só."""

    def __init__(self, on_text, provedor, segredos):
        self.on_text = on_text
        self.provedor = provedor
        self.segredos = segredos
        self.content = ""
        self.ferramentas = {}  # index do bloco -> {"id", "name", "arguments"}, na ordem em que apareceram
        self.finish_reason = None
        self.modelo = None
        self.entrada = 0
        self.usage = None
        self._ultimo_on_text = 0.0

    def adicionar(self, ev):
        tipo = ev.get("type")
        if tipo == "error":
            err = ev.get("error") or {}
            raise rede.erro_por_status(_CODIGO_ERRO.get(err.get("type", ""), 500),
                                       err.get("message") or str(err), self.provedor, self.segredos)
        if tipo == "message_start":
            msg = ev.get("message") or {}
            self.modelo = msg.get("model") or self.modelo
            self.entrada = (msg.get("usage") or {}).get("input_tokens") or self.entrada
        elif tipo == "content_block_start":
            bloco = ev.get("content_block") or {}
            if bloco.get("type") == "tool_use":
                self.ferramentas[ev.get("index", len(self.ferramentas))] = {
                    "id": bloco.get("id") or "", "name": bloco.get("name") or "", "arguments": ""}
        elif tipo == "content_block_delta":
            delta = ev.get("delta") or {}
            if delta.get("type") == "text_delta":
                self._texto(delta.get("text") or "")
            elif delta.get("type") == "input_json_delta" and ev.get("index") in self.ferramentas:
                self.ferramentas[ev["index"]]["arguments"] += delta.get("partial_json") or ""
        elif tipo == "message_delta":
            stop = (ev.get("delta") or {}).get("stop_reason")
            if stop:
                self.finish_reason = _STOP_PARA_FINISH.get(stop, stop)
            saida = (ev.get("usage") or {}).get("output_tokens")
            if saida is not None:
                self.usage = uso(self.entrada, saida)

    def _texto(self, pedaco):
        self.content += pedaco
        agora = time.time()
        if self.on_text and agora - self._ultimo_on_text > _INTERVALO_ON_TEXT:
            self._ultimo_on_text = agora
            self.on_text(self.content)

    def resultado(self):
        if self.on_text and self.content:
            self.on_text(self.content)  # o último pedaço pode ter caído no intervalo do limitador
        chamadas = [_chamada(f["id"], f["name"], f["arguments"] or "{}") for f in self.ferramentas.values()]
        usage = self.usage or (uso(self.entrada, 0) if self.entrada else None)
        return resultado(content=self.content, tool_calls=chamadas, usage=usage,
                         modelo=self.modelo, finish_reason=self.finish_reason)


@adaptador("anthropic")
class AdaptadorAnthropic(Adaptador):
    def executar(self, req: Requisicao) -> dict:
        self.exigir_chave()
        url = rede.juntar(self.provedor.base_url, "/v1/messages")
        corpo = _montar_corpo(req, self.provedor)
        kw = dict(timeout=req.timeout, provedor=self.provedor, segredos=self.segredos,
                  cabecalhos=_cabecalhos(self.provedor, self.chave))
        if not req.stream:
            return _interpretar_resposta(rede.json_post(url, corpo, **kw))
        acumulador = _Acumulador(req.on_text, self.provedor, self.segredos)
        with rede.abrir(url, corpo=corpo, **kw) as resp:
            for _evento, pedaco in rede.eventos_sse(
                    resp, cancel_check=req.cancel_check, provedor=self.provedor, segredos=self.segredos):
                try:
                    ev = json.loads(pedaco)
                except ValueError:
                    continue
                acumulador.adicionar(ev)
        return acumulador.resultado()

    def listar_modelos(self, timeout: float = 15) -> list:
        self.exigir_chave()
        url = rede.juntar(self.provedor.base_url, "/v1/models") + "?limit=1000"
        dados = rede.json_get(url, timeout=timeout, provedor=self.provedor, segredos=self.segredos,
                              cabecalhos=_cabecalhos(self.provedor, self.chave))
        return [modelo_info(item.get("id") or "", nome=item.get("display_name"), tools=True, visao=True)
                for item in (dados or {}).get("data") or []]

    def testar(self, timeout: float = 15) -> dict:
        if self.provedor.precisa_chave and not self.chave:
            return teste(False, f"Falta a chave de {self.provedor.nome}. "
                                "Salve em Configurações → Inteligência artificial → Nuvem e assinaturas.")
        url = rede.juntar(self.provedor.base_url, "/v1/models") + "?limit=1"
        try:
            rede.json_get(url, timeout=timeout, provedor=self.provedor, segredos=self.segredos,
                          cabecalhos=_cabecalhos(self.provedor, self.chave))
            return teste(True, "Conectado.")
        except erros.ErroProvedor as e:
            return teste(False, e.mensagem)
