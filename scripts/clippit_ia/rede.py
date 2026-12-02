"""HTTP dos provedores.

Só biblioteca padrão (o script roda com `python3 -I`, sem pacotes de fora). Aqui ficam o que
todo adaptador precisa: abrir a conexão, traduzir erro HTTP/rede em erro do Clippit (com
mensagem em pt-BR), ler JSON, ler SSE, exigir https fora da rede local e tirar chaves de texto.
"""

from __future__ import annotations

import email.utils
import http.client
import ipaddress
import json
import re
import socket
import ssl
import time
import urllib.error
import urllib.parse
import urllib.request

from . import erros

USER_AGENT = "Clippit"

# Um provedor com defeito (ou um endereço apontado para o lugar errado) não pode encher a memória.
_JSON_MAXIMO = 32 << 20  # bytes de uma resposta JSON inteira
_LINHA_SSE_MAXIMA = 1 << 20  # bytes de uma linha de stream
_STREAM_MAXIMO = 64 << 20  # bytes de um stream inteiro

# Chaves que valem mascarar mesmo sem saber qual é a chave exata.
_PADRAO_CHAVE = re.compile(r"(?:sk-|gsk_|xai-|pplx-|AIza)[A-Za-z0-9_\-]{8,}")


def redigir(texto, *segredos):
    """Troca por *** as chaves informadas e tudo que parece chave de API."""
    texto = str(texto)
    for s in segredos:
        if s and len(s) >= 6:
            texto = texto.replace(s, "***")
    return _PADRAO_CHAVE.sub("***", texto)


def _nome(provedor):
    return getattr(provedor, "nome", None) or "o provedor"


def _id(provedor):
    return getattr(provedor, "id", None)


def host_local(url):
    """True se o endereço é deste computador ou da rede local (localhost, 127.x, 192.168.x, 10.x...)."""
    host = (urllib.parse.urlsplit(url).hostname or "").lower()
    if host == "localhost" or host.endswith(".localhost"):
        return True
    try:
        ip = ipaddress.ip_address(host)
    except ValueError:
        return False
    return ip.is_loopback or (ip.is_private and not ip.is_link_local)


def validar_url(url, provedor=None):
    """Só http(s); http só para este computador ou a rede local."""
    partes = urllib.parse.urlsplit(url or "")
    if partes.scheme not in ("http", "https") or not partes.hostname:
        raise erros.ErroConfiguracao(f"Endereço inválido para {_nome(provedor)}: {url!r}.", provedor=_id(provedor))
    if partes.username or partes.password:
        raise erros.ErroConfiguracao(
            f"Endereço inválido para {_nome(provedor)}: não use usuário e senha na URL.",
            provedor=_id(provedor),
        )
    if partes.scheme == "http" and not host_local(url):
        raise erros.ErroConfiguracao(
            f"{_nome(provedor)} precisa de https (http só vale para este computador ou a rede local).",
            provedor=_id(provedor))


def juntar(base_url, caminho):
    """('https://x/api/v1/', '/models') -> 'https://x/api/v1/models'."""
    return base_url.rstrip("/") + "/" + caminho.lstrip("/")


def _texto_do_erro(corpo):
    try:
        dados = json.loads(corpo)
    except ValueError:
        return corpo.decode("utf-8", "replace").strip()[:300]
    if isinstance(dados, list) and dados:  # a Gemini devolve uma lista
        dados = dados[0]
    msg = None
    if isinstance(dados, dict):
        erro = dados.get("error", dados)
        if isinstance(erro, dict):
            msg = erro.get("message") or erro.get("detail") or erro.get("type")
        elif isinstance(erro, str):
            msg = erro
        else:
            msg = dados.get("message") or dados.get("detail")
    return str(msg if msg is not None else dados)[:300]


def _retry_after(cabecalhos):
    valor = cabecalhos.get("Retry-After") if cabecalhos else None
    if not valor:
        return None
    try:
        return max(0.0, float(valor))
    except ValueError:
        pass
    try:
        return max(0.0, email.utils.parsedate_to_datetime(valor).timestamp() - time.time())
    except (TypeError, ValueError):
        return None


def _sem_ferramentas(texto):
    return ("tool" in texto or "function" in texto) and any(
        p in texto for p in ("support", "no endpoints", "unsupported", "not available", "not enabled"))


def erro_por_status(codigo, detalhe="", provedor=None, segredos=(), retry_after=None):
    """Código HTTP (ou o `code` de um erro dentro do corpo, que a OpenRouter e a Anthropic usam) ->
    erro do Clippit com a mensagem para a pessoa. `detalhe` é o texto que o provedor mandou."""
    detalhe = redigir(detalhe or "", *segredos)
    nome = _nome(provedor)
    kw = {"provedor": _id(provedor), "status": codigo, "detalhe": detalhe}
    if 300 <= codigo < 400:  # só chega aqui um redirecionamento que o `_SoMesmaOrigem` recusou
        return erros.ErroConfiguracao(
            f"{nome} mandou o pedido para outro endereço ({codigo}). Por segurança a chave não foi enviada: "
            "confira o endereço do provedor.", **kw)
    if codigo in (401, 403):
        return erros.ErroAutenticacao(
            f"{nome} recusou a chave ({codigo}). "
            "Confira a chave em Configurações → Inteligência artificial → Nuvem e assinaturas.", **kw)
    if codigo == 402:
        return erros.ErroCredito(f"Acabaram os créditos em {nome} (402). Recarregue ou use um modelo gratuito.", **kw)
    if codigo == 429:
        return erros.ErroLimite(f"{nome} limitou os pedidos (429). Tente de novo em instantes.",
                                retry_after=retry_after, **kw)
    if codigo in (408, 425) or codigo >= 500:
        return erros.ErroServidor(f"{nome} está com problema ({codigo}). Tente de novo em instantes.", **kw)
    if codigo in (400, 404, 422) and _sem_ferramentas(detalhe.lower()):
        return erros.ErroSemFerramentas(f"Este modelo não usa ferramentas em {nome}.", **kw)
    if codigo == 404:
        return erros.ErroModelo(f"Modelo não encontrado ou indisponível em {nome} (404). {detalhe}".strip(), **kw)
    return erros.ErroConteudo(f"{nome} recusou o pedido ({codigo}): {detalhe}".strip(" :"), **kw)


def erro_http(e, provedor=None, segredos=()):
    """Erro HTTP (urllib.error.HTTPError) -> erro do Clippit."""
    try:
        corpo = e.read(65536)
    except Exception:  # noqa: BLE001 - o corpo é só um bônus
        corpo = b""
    return erro_por_status(e.code, _texto_do_erro(corpo), provedor, segredos, _retry_after(e.headers))


def erro_rede(e, provedor=None, segredos=()):
    """Falha de conexão (DNS, timeout, TLS, queda no meio da resposta) -> ErroRede."""
    nome = _nome(provedor)
    causa = getattr(e, "reason", e)
    kw = {"provedor": _id(provedor), "detalhe": redigir(causa, *segredos)}
    if isinstance(e, (socket.timeout, TimeoutError)) or isinstance(causa, (socket.timeout, TimeoutError)):
        return erros.ErroRede(f"{nome} demorou demais para responder.", **kw)
    if isinstance(causa, ssl.SSLError):
        return erros.ErroRede(f"Não consegui confirmar o certificado de {nome} (confira a data e os certificados do sistema).", **kw)
    return erros.ErroRede(f"Sem conexão com {nome}.", **kw)


_ERROS_DE_REDE = (urllib.error.URLError, socket.timeout, TimeoutError, ConnectionError,
                  http.client.HTTPException, ssl.SSLError, OSError)


def _origem(url):
    """(esquema, host, porta): quem pode receber a chave junto com o pedido."""
    partes = urllib.parse.urlsplit(url)
    try:
        porta = partes.port or {"http": 80, "https": 443}.get(partes.scheme)
    except ValueError:  # porta fora do intervalo
        porta = -1
    return partes.scheme, (partes.hostname or "").lower(), porta


class _SoMesmaOrigem(urllib.request.HTTPRedirectHandler):
    """Segue redirecionamento só dentro da mesma origem.

    O urllib repete no endereço novo todos os cabeçalhos do pedido, inclusive `Authorization` e
    `x-api-key`: um 30x para outro host entregaria a chave a quem não devia recebê-la. Recusado, o
    urllib levanta HTTPError(30x) e `erro_por_status` explica.
    """

    def redirect_request(self, req, fp, code, msg, headers, newurl):
        destino = urllib.parse.urljoin(req.full_url, newurl)
        if _origem(destino) != _origem(req.full_url):
            return None
        return super().redirect_request(req, fp, code, msg, headers, destino)


class _SoHttps(urllib.request.HTTPRedirectHandler):
    """Para baixar algo público (sem chave): segue o redirecionamento para outro host, que é o que os sites
    dos instaladores fazem (claude.ai -> downloads.claude.ai), mas só para https e nunca para este
    computador ou a rede local."""

    def redirect_request(self, req, fp, code, msg, headers, newurl):
        destino = urllib.parse.urljoin(req.full_url, newurl)
        partes = urllib.parse.urlsplit(destino)
        if partes.scheme != "https" or not partes.hostname or host_local(destino):
            return None
        return super().redirect_request(req, fp, code, msg, headers, destino)


_ABRIDOR = urllib.request.build_opener(_SoMesmaOrigem)
_ABRIDOR_PUBLICO = urllib.request.build_opener(_SoHttps)
_CABECALHOS_DE_CREDENCIAL = ("authorization", "x-api-key", "cookie", "proxy-authorization")


def abrir(url, *, metodo="POST", corpo=None, cabecalhos=None, timeout=60, provedor=None, segredos=(),
          publico=False):
    """Abre a conexão e devolve a resposta (use com `with`). Qualquer falha vira ErroProvedor.
    `corpo` pode ser dict/list (vira JSON) ou bytes. `publico=True` é para baixar algo aberto a todos:
    segue o redirecionamento para outro host (https) e, por isso, recusa levar qualquer credencial."""
    validar_url(url, provedor)
    if isinstance(corpo, (dict, list)):
        corpo = json.dumps(corpo).encode()
    cab = {"User-Agent": USER_AGENT, "Accept": "application/json"}
    if corpo is not None:
        cab["Content-Type"] = "application/json"
    cab.update(cabecalhos or {})
    if publico and any(nome.lower() in _CABECALHOS_DE_CREDENCIAL for nome in cab):
        raise ValueError("pedido público não pode levar credencial")
    req = urllib.request.Request(url, data=corpo, headers=cab, method=metodo)
    try:
        return (_ABRIDOR_PUBLICO if publico else _ABRIDOR).open(req, timeout=timeout)
    except urllib.error.HTTPError as e:
        raise erro_http(e, provedor, segredos) from None
    except _ERROS_DE_REDE as e:
        raise erro_rede(e, provedor, segredos) from None


def ler_json(resp, provedor=None, segredos=()):
    try:
        with resp:
            corpo = resp.read(_JSON_MAXIMO + 1)
        if len(corpo) > _JSON_MAXIMO:
            raise erros.ErroConteudo(f"A resposta de {_nome(provedor)} é grande demais.", provedor=_id(provedor))
        return json.loads(corpo)
    except ValueError:
        raise erros.ErroConteudo(f"Resposta inesperada de {_nome(provedor)} (não é JSON).",
                                 provedor=_id(provedor)) from None
    except _ERROS_DE_REDE as e:
        raise erro_rede(e, provedor, segredos) from None


def ler_bytes(resp, limite, provedor=None, segredos=()):
    """O corpo da resposta, no máximo `limite` bytes: passou disso, ErroConteudo (nada de encher a memória)."""
    try:
        with resp:
            corpo = resp.read(limite + 1)
    except _ERROS_DE_REDE as e:
        raise erro_rede(e, provedor, segredos) from None
    if len(corpo) > limite:
        raise erros.ErroConteudo(f"A resposta de {_nome(provedor)} é grande demais.", provedor=_id(provedor))
    return corpo


def json_post(url, corpo, **kw):
    return ler_json(abrir(url, metodo="POST", corpo=corpo, **kw), kw.get("provedor"), kw.get("segredos", ()))


def json_get(url, **kw):
    return ler_json(abrir(url, metodo="GET", **kw), kw.get("provedor"), kw.get("segredos", ()))


def eventos_sse(resp, cancel_check=None, provedor=None, segredos=()):
    """Gera (evento, dados) de uma resposta text/event-stream, uma tupla por linha `data:`.
    `evento` é o último `event:` visto (None se não houver). Para em `[DONE]`.
    `cancel_check` roda a cada linha: se levantar, o stream é abandonado."""
    evento = None
    total = 0
    try:
        for bruto in iter(lambda: resp.readline(_LINHA_SSE_MAXIMA + 1), b""):
            total += len(bruto)
            if len(bruto) > _LINHA_SSE_MAXIMA or total > _STREAM_MAXIMO:
                raise erros.ErroConteudo(f"A resposta de {_nome(provedor)} é grande demais; interrompi.",
                                         provedor=_id(provedor))
            if cancel_check:
                cancel_check()
            linha = bruto.decode("utf-8", "replace").rstrip("\r\n")
            if not linha:
                evento = None
                continue
            if linha.startswith(":"):  # comentário (ex.: ": OPENROUTER PROCESSING")
                continue
            campo, _, valor = linha.partition(":")
            valor = valor.lstrip(" ")
            if campo == "event":
                evento = valor
            elif campo == "data":
                if valor.strip() == "[DONE]":
                    return
                yield evento, valor
    except _ERROS_DE_REDE as e:
        raise erro_rede(e, provedor, segredos) from None
