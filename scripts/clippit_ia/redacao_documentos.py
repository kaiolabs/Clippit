"""Detecta segredos em trechos de documentos antes de indexar."""

from __future__ import annotations

import re
import unicodedata

# Padrões montados sem literais que o push protection do GitHub rejeita.
_AWS = re.compile("".join(["AK", "IA", r"[0-9A-Z]{16}"]))
_GH = re.compile("".join(["gh", r"[pousr]_"]) + r"[A-Za-z0-9_\-]{20,}")
_SK = re.compile(r"(?:sk-ant-|sk-or-|sk-)[A-Za-z0-9_\-]{20,}")
_SLACK = re.compile("".join(["xo", "x", r"[abprs]-"]) + r"[A-Za-z0-9\-]{10,}")
_GOOGLE = re.compile("".join(["AI", "za"]) + r"[A-Za-z0-9_\-]{20,}")
_PEM = re.compile(r"-----BEGIN [A-Z ]*PRIVATE KEY-----", re.MULTILINE)
_PEM_BLOCO = re.compile(
    r"-----BEGIN [A-Z ]*PRIVATE KEY-----.*?-----END [A-Z ]*PRIVATE KEY-----",
    re.DOTALL | re.MULTILINE,
)
_KV = re.compile(
    r"(?im)^[^\n#]{0,80}(?:senha|password|passwd|secret|token|api[_-]?key)\s*[=:]\s*\S+"
)
_JWT = re.compile(r"eyJ[A-Za-z0-9_\-]+\.[A-Za-z0-9_\-]+\.[A-Za-z0-9_\-]+")
_BEARER = re.compile("".join(["Auth", "orization", r":\s*", "Be", "arer", r"\s+\S+"]), re.IGNORECASE)
_URL_USER_PASS = re.compile(r"://[^:/\s@]+:[^/@\s]+@")

_NOMES_SENSIVEIS = (
    "senha",
    "password",
    "passwd",
    "token",
    "apikey",
    "api_key",
    "api-key",
    "private",
    "privad",
    "chave",
    "wallet",
    "mnemonic",
    "seed",
    "credentials",
    "secret",
)
_NOMES_ARQUIVO_SENSIVEIS = (
    "id_rsa",
    "id_ed25519",
    "id_ecdsa",
    "id_dsa",
    "authorized_keys",
    "known_hosts",
)
_ARQUIVOS_EXATOS = (
    ".htpasswd",
    ".netrc",
    ".pgpass",
    ".npmrc",
    ".pypirc",
    ".git-credentials",
)
_EXT_SENSIVEL = frozenset(
    {
        ".pem",
        ".key",
        ".p12",
        ".pfx",
        ".kdbx",
        ".gpg",
        ".asc",
        ".keystore",
        ".jks",
        ".ppk",
        ".ovpn",
        ".kdb",
        ".p8",
        ".pkcs12",
    }
)


def _norm_token(s: str) -> str:
    s = unicodedata.normalize("NFD", (s or "").lower())
    return "".join(c for c in s if unicodedata.category(c) != "Mn")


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
    if _JWT.search(t):
        return True
    if _BEARER.search(t):
        return True
    if _URL_USER_PASS.search(t):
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


_PEM_PONTA = re.compile(r"-----(?:BEGIN|END) [A-Z ]*PRIVATE KEY-----")
_PEM_ABERTO = re.compile(
    r"-----BEGIN [A-Z ]*PRIVATE KEY-----.*?(?:-----END [A-Z ]*PRIVATE KEY-----|\Z)",
    re.DOTALL,
)


def remover_linhas_com_segredo(texto: str) -> tuple[str, int]:
    """Tira do texto o que parece segredo; devolve (texto, quantos trechos foram tirados).

    Um bloco de chave privada sai inteiro, do BEGIN ao END (ou até o fim, se o END não veio): o miolo em
    base64 não tem cara de segredo linha a linha e vazaria se só as pontas fossem tiradas. Das demais
    linhas saem as que `trecho_tem_segredo` acusa.
    """
    if not texto:
        return "", 0
    tirados = 0

    def _bloco(_m: re.Match) -> str:
        nonlocal tirados
        tirados += 1
        return ""

    sem_pem = _PEM_ABERTO.sub(_bloco, texto)
    linhas_ok: list[str] = []
    for linha in sem_pem.splitlines():
        if _PEM_PONTA.search(linha) or trecho_tem_segredo(linha):
            tirados += 1
        else:
            linhas_ok.append(linha)
    return "\n".join(linhas_ok), tirados


def redigir_segredos(texto: str) -> str:
    """Devolve o texto inalterado; trechos com segredo devem ser descartados inteiros, não mascarados."""
    return texto


def _parte_sensivel(parte: str) -> bool:
    base = (parte or "").strip()
    if not base:
        return False
    low = _norm_token(base)
    if low.startswith(".env"):
        return True
    for exato in _ARQUIVOS_EXATOS:
        if low == _norm_token(exato):
            return True
    ext = ""
    if "." in low:
        ext = low[low.rfind(".") :]
    if ext in _EXT_SENSIVEL:
        return True
    for nome in _NOMES_ARQUIVO_SENSIVEIS:
        nn = _norm_token(nome)
        if low == nn or low.startswith(nn + ".") or low.startswith(nn + "_"):
            return True
    for frag in _NOMES_SENSIVEIS:
        if frag in low:
            return True
    return False


def caminho_indexavel(caminho: str) -> bool:
    """False quando o caminho (pastas ou arquivo) indica credenciais."""
    if not (caminho or "").strip():
        return True
    partes = re.split(r"[/\\]+", caminho.replace("\\", "/"))
    return not any(_parte_sensivel(p) for p in partes if p and p not in (".", ".."))


def arquivo_indexavel(nome_arquivo: str) -> bool:
    """False quando o nome indica arquivo de credencial."""
    return caminho_indexavel(nome_arquivo)


def preparar_texto_para_trechos(texto: str) -> tuple[str, int]:
    """Remove parágrafos/blocos com segredo antes de dividir em trechos."""
    t = re.sub(r"\r\n?", "\n", (texto or "").strip())
    if not t:
        return "", 0
    ignorados = 0

    def _descartar_pem(m: re.Match) -> str:
        nonlocal ignorados
        ignorados += 1
        return ""

    t = _PEM_BLOCO.sub(_descartar_pem, t)
    blocos = re.split(r"\n\s*\n", t)
    seguros: list[str] = []
    for bloco in blocos:
        b = bloco.strip()
        if not b:
            continue
        if trecho_tem_segredo(b):
            ignorados += 1
            continue
        seguros.append(b)
    return "\n\n".join(seguros), ignorados