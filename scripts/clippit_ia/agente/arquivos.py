"""Arquivos que o agente gera ou cita no turno: o que os passos do chat mostram como miniatura ou atalho."""

from __future__ import annotations

import os
import re
from typing import Iterator, Optional
from urllib.parse import unquote, urlparse

from . import passos

EXT_IMAGEM = frozenset({".png", ".jpg", ".jpeg", ".webp", ".gif", ".bmp", ".svg"})
# Acima disso a imagem vira atalho: a tela decodifica a miniatura no processo que desenha o chat.
MAX_IMAGEM_BYTES = 20 * 1024 * 1024
_MARGEM_MTIME = 5.0  # segundos: o relógio do arquivo e o do início do turno podem destoar um pouco
_MAX_DO_TEXTO = 4

_RE_MD_IMAGEM = re.compile(r"!\[([^\]]*)\]\(([^)]*)\)")
_RE_CAMINHO = re.compile(r"(?:~|/)[^\s`)\],;]+")
_RE_CRASE = re.compile(r"`([^`]+)`")
_PONTUACAO_FINAL = ".:!?\"'”’»"  # "Salvei em /tmp/a.png." não leva o ponto final junto
_ACAO_MUDANCA = {"add": "criado", "update": "editado"}


def eh_imagem(caminho: str) -> bool:
    return os.path.splitext((caminho or "").lower())[1] in EXT_IMAGEM


def arquivo(caminho: str, acao: str = "", *, base: str = "") -> Optional[dict]:
    """O arquivo como o passo o carrega (caminho absoluto, nome, tipo, ação); None se não existir."""
    bruto = os.path.expanduser((caminho or "").strip())
    if not bruto:
        return None
    if not os.path.isabs(bruto) and base:
        bruto = os.path.join(base, bruto)
    bruto = os.path.normpath(os.path.abspath(bruto))
    try:
        if not os.path.isfile(bruto):
            return None
        grande = os.path.getsize(bruto) > MAX_IMAGEM_BYTES
    except OSError:
        return None
    tipo = "imagem" if eh_imagem(bruto) and not grande else "arquivo"
    return {"caminho": bruto, "nome": os.path.basename(bruto), "tipo": tipo, "acao": acao}


def de_mudancas(changes, *, base: str = "") -> list:
    """Os arquivos que um `fileChange` do Codex criou ou editou (um renomeado conta pelo destino)."""
    achados = []
    for mudanca in changes or ():
        if not isinstance(mudanca, dict):
            continue
        kind = mudanca.get("kind")
        tipo = kind.get("type") if isinstance(kind, dict) else kind
        acao = _ACAO_MUDANCA.get(passos.normalizar_status(tipo))
        if not acao:
            continue
        destino = kind.get("move_path") if isinstance(kind, dict) else None
        arq = arquivo(destino or mudanca.get("path") or "", acao, base=base)
        if arq:
            achados.append(arq)
    return achados


def _url_com_host(alvo: str) -> bool:
    if not alvo.lower().startswith(("http://", "https://")):
        return False
    try:
        return bool(urlparse(alvo).netloc)
    except ValueError:
        return False


def _caminho_do_alvo(alvo: str) -> str:
    if alvo.lower().startswith("file://"):
        return unquote(urlparse(alvo).path)
    return alvo


def _recente(caminho: str, desde: float) -> bool:
    try:
        return os.path.getmtime(caminho) >= desde - _MARGEM_MTIME
    except OSError:
        return False


def _caminhos_citados(texto: str) -> Iterator[str]:
    for m in _RE_CRASE.finditer(texto):
        citado = m.group(1).strip()
        if citado.startswith(("~", "/")):
            yield citado  # dentro de crases o caminho pode ter espaços
    for m in _RE_CAMINHO.finditer(texto):
        yield m.group(0).rstrip(_PONTUACAO_FINAL)


def do_texto(texto: str, *, desde: float, base: str = "") -> tuple:
    """O texto final do agente sem os `![alt](alvo)` que não levam a lugar nenhum (o Codex chegou a mandar
    `![…](https://)`), mais as imagens que ele citou e que foram escritas neste turno (`desde`)."""
    texto = texto or ""
    achados: list = []

    def citar(caminho: str) -> None:
        if len(achados) >= _MAX_DO_TEXTO or not eh_imagem(caminho):
            return
        arq = arquivo(caminho, "gerado", base=base)
        if arq and _recente(arq["caminho"], desde) and all(a["caminho"] != arq["caminho"] for a in achados):
            achados.append(arq)

    def sem_imagem_quebrada(m: re.Match) -> str:
        alt, alvo = m.group(1), m.group(2).strip()
        if _url_com_host(alvo):
            return m.group(0)
        citar(_caminho_do_alvo(alvo))
        return alt

    saida = _RE_MD_IMAGEM.sub(sem_imagem_quebrada, texto)
    for caminho in _caminhos_citados(texto):
        citar(caminho)
    return saida, achados


def passo_imagens(imagens: list) -> dict:
    """O passo que mostra imagens que o texto citou e que nenhum passo tinha produzido."""
    titulo = "Imagem salva" if len(imagens) == 1 else "Imagens salvas"
    nomes = ", ".join(a["nome"] for a in imagens)
    return passos.novo_passo("imagem", titulo, nomes, estado="feito", arquivos=imagens)
