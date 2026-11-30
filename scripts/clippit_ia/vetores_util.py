"""Embeddings injetáveis (HTTP ou determinísticos por hash)."""

from __future__ import annotations

import hashlib
import json
import os
import urllib.request

_DIM_FALSO = 64
_MAX_TEXTO = 4000


def normalizar(v: list[float]) -> list[float]:
    n = sum(x * x for x in v) ** 0.5 or 1.0
    return [x / n for x in v]


def embed_falso(textos: list[str], dim: int = _DIM_FALSO) -> list[list[float]]:
    out = []
    for t in textos:
        h = hashlib.sha256((t or "").encode()).digest()
        vec = [((h[i % len(h)] - 128) / 128.0) for i in range(dim)]
        out.append(normalizar(vec))
    return out


def embed_http(textos: list[str], url_base: str, timeout: float = 30.0) -> list[list[float]] | None:
    if not textos:
        return []
    cortados = [(t or "")[:_MAX_TEXTO] for t in textos]
    try:
        body = json.dumps({"input": cortados}).encode()
        req = urllib.request.Request(
            f"{url_base.rstrip('/')}/v1/embeddings", body, {"Content-Type": "application/json"}
        )
        data = json.load(urllib.request.urlopen(req, timeout=timeout))["data"]
    except Exception:
        return None
    out = []
    for d in sorted(data, key=lambda x: x["index"]):
        out.append(normalizar(d["embedding"]))
    return out


def fabrica_embedder(url: str | None = None):
    """None ou URL vazia → vetor falso; senão POST /v1/embeddings."""
    if url:
        return lambda textos: embed_http(textos, url)
    env = os.environ.get("CLIPPIT_EMBED_URL", "").strip()
    if env:
        return lambda textos: embed_http(textos, env)
    return embed_falso


def _garantir_pasta_privada(pasta: str) -> None:
    if not pasta:
        return
    os.makedirs(pasta, mode=0o700, exist_ok=True)
    try:
        if os.stat(pasta).st_mode & 0o777 != 0o700:
            os.chmod(pasta, 0o700)
    except OSError:
        pass


def gravar_json_atomico(caminho: str, dados) -> None:
    pasta = os.path.dirname(caminho) or "."
    _garantir_pasta_privada(pasta)
    tmp = f"{caminho}.{os.getpid()}.tmp"
    fd = os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as f:
            json.dump(dados, f, ensure_ascii=False)
    except Exception:
        try:
            os.unlink(tmp)
        except OSError:
            pass
        raise
    os.replace(tmp, caminho)