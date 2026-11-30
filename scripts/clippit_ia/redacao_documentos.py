"""Detecta segredos em trechos de documentos antes de indexar."""

from __future__ import annotations

import re

# Padrões montados sem literais que o push protection do GitHub rejeita.
_AWS = re.compile("".join(["AK", "IA", r"[0-9A-Z]{16}"]))
_GH = re.compile("".join(["gh", r"[pousr]_"]) + r"[A-Za-z0-9_\-]{20,}")
_SK = re.compile(r"(?:sk-ant-|sk-or-|sk-)[A-Za-z0-9_\-]{20,}")
_SLACK = re.compile("".join(["xo", "x", r"[abprs]-"]) + r"[A-Za-z0-9\-]{10,}")
_GOOGLE = re.compile("".join(["AI", "za"]) + r"[A-Za-z0-9_\-]{20,}")
_PEM = re.compile(r"-----BEGIN [A-Z ]*PRIVATE KEY-----", re.MULTILINE)
_KV = re.compile(
    r"(?im)^[^\n#]{0,80}(?:senha|password|passwd|secret|token|api[_-]?key)\s*[=:]\s*\S+"
)


def _luhn_ok(digitos: str) -> bool:
    if len(digitos) < 13 or len(digitos) > 19:
        return False
    soma = 0
    par = False
    for ch in reversed(digitos):
        if not ch.isdigit():
            return False
        n = int(ch)
        if par:
            n *= 2
            if n > 9:
                n -= 9
        soma += n
        par = not par
    return soma % 10 == 0


def _tem_cartao(texto: str) -> bool:
    for m in re.finditer(r"\b(?:\d[ -]*?){13,19}\b", texto):
        bruto = m.group(0)
        digitos = re.sub(r"\D", "", bruto)
        if 13 <= len(digitos) <= 19 and _luhn_ok(digitos):
            return True
    return False


def trecho_tem_segredo(texto: str) -> bool:
    t = texto or ""
    if not t.strip():
        return False
    if _PEM.search(t):
        return True
    if _AWS.search(t):
        return True
    if _GH.search(t):
        return True
    if _SK.search(t):
        return True
    if _SLACK.search(t):
        return True
    if _GOOGLE.search(t):
        return True
    if _KV.search(t):
        return True
    if _tem_cartao(t):
        return True
    return False


def redigir_segredos(texto: str) -> str:
    """Devolve o texto inalterado; trechos com segredo devem ser descartados inteiros, não mascarados."""
    return texto


_EXT_SENSIVEL = frozenset({".pem", ".key", ".p12", ".pfx", ".kdbx", ".gpg", ".asc"})


def arquivo_indexavel(nome_arquivo: str) -> bool:
    """False quando o nome indica arquivo de credencial."""
    base = (nome_arquivo or "").strip()
    if not base:
        return True
    low = base.lower()
    if low.startswith(".env"):
        return False
    ext = ""
    if "." in low:
        ext = low[low.rfind(".") :]
    if ext in _EXT_SENSIVEL:
        return False
    if low.startswith("id_rsa") or low == "id_rsa":
        return False
    if "credentials" in low or "secret" in low:
        return False
    return True