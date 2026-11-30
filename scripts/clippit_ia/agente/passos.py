"""Normaliza os passos que o chat mostra ao vivo."""

from __future__ import annotations

import os
import re
import shlex
import time
from datetime import datetime
from typing import Optional

from .. import rede

_MAX_DETALHE = 120
_MAX_RESUMO = 140
_MAX_SAIDA = 4000
MAX_ARQUIVOS_POR_PASSO = 6
_SHELLS = frozenset({"sh", "bash", "zsh", "dash", "ksh", "fish"})
_FLAGS_DE_COMANDO = frozenset({"-c", "-lc", "-cl", "-ic", "-ci", "-ilc", "-lic"})


def comando_legivel(comando: str) -> str:
    """O comando sem o `zsh -lc '…'` que o Codex põe em volta de tudo: é o que a pessoa lê para decidir se deixa
    rodar. Se não for exatamente "shell, flag de comando, script", devolve o texto como veio."""
    texto = (comando or "").strip()
    try:
        partes = shlex.split(texto)
    except ValueError:
        return texto
    if len(partes) == 3 and os.path.basename(partes[0]) in _SHELLS and partes[1] in _FLAGS_DE_COMANDO:
        return partes[2].strip() or texto
    return texto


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


def normalizar_status(status) -> str:
    """`inProgress`, `in_progress` e `in-progress` viram `inprogress`: o Codex mistura os dois estilos."""
    return re.sub(r"[-_]", "", str(status or "").lower())


def novo_passo(
    ferramenta: str,
    titulo: str,
    detalhe: str = "",
    *,
    estado: str = "rodando",
    segundos: float = 0.0,
    resumo: str = "",
    arquivos=None,
) -> dict:
    passo = {
        "ferramenta": ferramenta,
        "titulo": titulo,
        "detalhe": truncar(detalhe, _MAX_DETALHE),
        "estado": estado,
        "segundos": round(float(segundos), 1),
        "resumo": truncar(resumo, _MAX_RESUMO, quebrar_palavra=False),
    }
    if arquivos:
        passo["arquivos"] = list(arquivos)
    return passo


def passo_info(titulo: str, detalhe: str = "") -> dict:
    return novo_passo("info", titulo, detalhe, estado="info", segundos=0.0)


def limitar_saida(texto: str) -> str:
    texto = texto or ""
    if len(texto) <= _MAX_SAIDA:
        return texto
    return texto[: _MAX_SAIDA - 20] + "\n…(saída truncada)"


def texto_passo(texto: str) -> str:
    """Detalhe curto ao vivo: redige o que parece segredo, depois corta."""
    return truncar(rede.redigir(texto or ""), _MAX_DETALHE)


def saida_para_resumo(texto: str) -> str:
    return limitar_saida(rede.redigir(texto or ""))


def resumo_tool(texto: str) -> str:
    return truncar(rede.redigir(texto or ""), _MAX_RESUMO, quebrar_palavra=False)


def resumo_comando(codigo, saida: str) -> str:
    saida = saida_para_resumo(saida)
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

    def caminhos_atribuidos(self) -> set:
        vistos: set = set()
        for passo in self.passos:
            for arq in passo.get("arquivos") or ():
                cam = arq.get("caminho")
                if cam:
                    vistos.add(cam)
        return vistos

    def anexar_arquivos(self, chave: str, lista) -> None:
        """Pendura arquivos no passo, sem repetir caminho e até `MAX_ARQUIVOS_POR_PASSO`."""
        passo = self._por_id.get(chave)
        if passo is None:
            return
        atuais = list(passo.get("arquivos") or ())
        vistos = {a.get("caminho") for a in atuais}
        for item in lista or ():
            if len(atuais) >= MAX_ARQUIVOS_POR_PASSO:
                break
            caminho = item.get("caminho") if isinstance(item, dict) else None
            if caminho and caminho not in vistos:
                vistos.add(caminho)
                atuais.append(item)
        if atuais:
            passo["arquivos"] = atuais


_RE_MCP = re.compile(r"^mcp__([^_]+)__")


def caminhos_mudanca(changes) -> str:
    if not isinstance(changes, list):
        return truncar(str(changes or ""), _MAX_DETALHE)
    paths = []
    for c in changes:
        if isinstance(c, dict):
            p = c.get("path")
            if p:
                paths.append(str(p))
        elif c:
            paths.append(str(c))
    if not paths:
        return ""
    if len(paths) <= 5:
        return ", ".join(paths)
    return ", ".join(paths[:5]) + f" e mais {len(paths) - 5}"


def concluir_execucao(status, exit_code, saida: str = "") -> tuple:
    st = normalizar_status(status)
    if st == "declined":
        return "erro", "negado por você"
    if st == "failed":
        return "erro", resumo_tool((saida or "").strip())
    if st == "completed" or not st:
        if exit_code not in (None, 0):
            return "erro", resumo_comando(exit_code, saida)
        return "feito", resumo_comando(exit_code, saida)
    if st == "inprogress":
        return "rodando", ""
    if exit_code not in (None, 0):
        return "erro", resumo_comando(exit_code, saida)
    return "feito", resumo_comando(exit_code, saida)


def concluir_arquivo(status) -> tuple:
    st = normalizar_status(status)
    if st == "declined":
        return "erro", "negado por você"
    if st == "failed":
        return "erro", ""
    if st == "inprogress":
        return "rodando", ""
    return "feito", ""


def concluir_mcp(status, error: str = "") -> tuple:
    st = normalizar_status(status)
    if st in ("failed", "error") or error:
        return "erro", resumo_tool(str(error or ""))
    if st == "declined":
        return "erro", "negado por você"
    if st == "inprogress":
        return "rodando", ""
    return "feito", ""


_IMAGEM_FALHOU = frozenset({"failed", "error", "declined", "cancelled", "incomplete"})
_IMAGEM_EM_ANDAMENTO = frozenset({"inprogress", "generating", "pending", "running"})


def _resumo_falha_imagem(failure) -> str:
    if not isinstance(failure, dict) or normalizar_status(failure.get("type")) != "usagelimitexceeded":
        return ""
    resumo = "limite de imagens atingido"
    try:
        hora = datetime.fromtimestamp(float(failure.get("resetsAt"))).strftime("%H:%M")
    except (OSError, OverflowError, TypeError, ValueError):
        return resumo
    return f"{resumo} (renova às {hora})"


def concluir_imagem(status, failure=None) -> tuple:
    st = normalizar_status(status)
    if st in _IMAGEM_FALHOU or failure:
        return "erro", _resumo_falha_imagem(failure)
    if st in _IMAGEM_EM_ANDAMENTO:
        return "rodando", ""
    return "feito", ""


def caminho_da_entrada_claude(entrada) -> str:
    """O arquivo que uma ferramenta do Claude Code (Read, Edit, Write, NotebookEdit…) recebeu."""
    if not isinstance(entrada, dict):
        return ""
    return str(entrada.get("file_path") or entrada.get("path") or entrada.get("notebook_path") or "")


def detalhe_ferramenta_claude(nome: str, entrada: dict) -> str:
    if not isinstance(entrada, dict):
        return texto_passo(str(entrada or ""))
    nome = nome or ""
    if nome == "Bash":
        return texto_passo(str(entrada.get("command") or ""))
    if nome in ("Read", "Edit", "Write", "MultiEdit", "NotebookEdit"):
        base = texto_passo(caminho_da_entrada_claude(entrada))
        extra = entrada.get("new_string") or entrada.get("content") or ""
        if nome != "Read" and extra:
            trecho = truncar(rede.redigir(str(extra)), 80, quebrar_palavra=False)
            return texto_passo(f"{base}\n{trecho}" if base else trecho)
        return base
    if nome == "Glob":
        det = str(entrada.get("pattern") or "")
        if entrada.get("path"):
            det += f" em {entrada.get('path')}"
        return texto_passo(det)
    if nome == "Grep":
        det = str(entrada.get("pattern") or "")
        if entrada.get("path"):
            det += f" · {entrada.get('path')}"
        return texto_passo(det)
    if nome == "LS":
        return texto_passo(str(entrada.get("path") or ""))
    if nome in ("WebSearch",):
        return texto_passo(str(entrada.get("query") or ""))
    if nome == "WebFetch":
        return texto_passo(str(entrada.get("url") or ""))
    if nome.startswith("mcp__"):
        partes = nome.split("__")
        return texto_passo(partes[-1] if len(partes) > 2 else nome)
    if nome in ("Task", "Agent"):
        return texto_passo(str(entrada.get("description") or ""))
    for v in entrada.values():
        if isinstance(v, str) and v.strip():
            return texto_passo(v)
    return texto_passo(str(entrada)[:200])


def detalhe_edicao_aprovacao(nome: str, entrada: dict) -> str:
    caminho = detalhe_ferramenta_claude(nome, entrada)
    if nome not in ("Edit", "Write", "MultiEdit"):
        return caminho
    extra = entrada.get("new_string") or entrada.get("content") or ""
    if extra:
        trecho = rede.redigir(str(extra))[:300]
        if len(str(extra)) > 300:
            trecho += "…"
        return (caminho + "\n" + trecho).strip()[:2000]
    return caminho