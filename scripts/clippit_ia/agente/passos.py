"""Normaliza os passos que o chat mostra ao vivo."""

from __future__ import annotations

import re
import time
from typing import Optional

_MAX_DETALHE = 120
_MAX_RESUMO = 140
_MAX_SAIDA = 4000


def truncar(texto: str, limite: int, *, quebrar_palavra: bool = True) -> str:
    texto = (texto or "").replace("\n", " ").strip()
    if len(texto) <= limite:
        return texto
    if not quebrar_palavra:
        return texto[: limite - 1] + "…"
    corte = texto[: limite - 1]
    espaco = corte.rfind(" ")
    if espaco > limite // 2:
        corte = corte[:espaco]
    return corte + "…"


def novo_passo(
    ferramenta: str,
    titulo: str,
    detalhe: str = "",
    *,
    estado: str = "rodando",
    segundos: float = 0.0,
    resumo: str = "",
) -> dict:
    return {
        "ferramenta": ferramenta,
        "titulo": titulo,
        "detalhe": truncar(detalhe, _MAX_DETALHE),
        "estado": estado,
        "segundos": round(float(segundos), 1),
        "resumo": truncar(resumo, _MAX_RESUMO, quebrar_palavra=False),
    }


def passo_info(titulo: str, detalhe: str = "") -> dict:
    return novo_passo("info", titulo, detalhe, estado="info", segundos=0.0)


def limitar_saida(texto: str) -> str:
    texto = texto or ""
    if len(texto) <= _MAX_SAIDA:
        return texto
    return texto[: _MAX_SAIDA - 20] + "\n…(saída truncada)"


def resumo_comando(codigo, saida: str) -> str:
    saida = limitar_saida(saida)
    linha = ""
    for ln in saida.splitlines():
        if ln.strip():
            linha = ln.strip()
            break
    cod = codigo if codigo is not None else "?"
    if linha:
        return truncar(f"código {cod} · {linha}", _MAX_RESUMO, quebrar_palavra=False)
    return f"código {cod}"


class RegistroPassos:
    """Mapeia ids do programa para passos na lista viva."""

    def __init__(self):
        self.passos: list = []
        self._inicios: dict = {}
        self._por_id: dict = {}

    def iniciar(self, chave: str, ferramenta: str, titulo: str, detalhe: str = "") -> dict:
        passo = novo_passo(ferramenta, titulo, detalhe)
        self.passos.append(passo)
        self._inicios[chave] = time.monotonic()
        self._por_id[chave] = passo
        return passo

    def obter(self, chave: str) -> Optional[dict]:
        return self._por_id.get(chave)

    def atualizar_tempo(self, chave: str) -> None:
        passo = self._por_id.get(chave)
        inicio = self._inicios.get(chave)
        if passo is not None and inicio is not None:
            passo["segundos"] = round(time.monotonic() - inicio, 1)

    def concluir(
        self,
        chave: str,
        *,
        estado: str = "feito",
        resumo: str = "",
        detalhe: Optional[str] = None,
    ) -> None:
        passo = self._por_id.get(chave)
        if passo is None:
            return
        self.atualizar_tempo(chave)
        passo["estado"] = estado
        if resumo:
            passo["resumo"] = truncar(resumo, _MAX_RESUMO, quebrar_palavra=False)
        if detalhe is not None:
            passo["detalhe"] = truncar(detalhe, _MAX_DETALHE)
        self._inicios.pop(chave, None)

    def adicionar(self, passo: dict) -> None:
        self.passos.append(passo)


_RE_MCP = re.compile(r"^mcp__([^_]+)__")