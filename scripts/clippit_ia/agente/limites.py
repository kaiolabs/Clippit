"""Cache dos limites da assinatura (`limites-<provedor>.json` em state)."""

from __future__ import annotations

import json
import os
import re
import time
from typing import Optional

_PROVEDOR = re.compile(r"^[a-z0-9][a-z0-9_.-]{0,40}$")
_CAMPOS_LIMITE = ("id", "nome", "usado_pct", "reinicia_em", "janela_min")


def _caminho(state_dir: str, provedor: str) -> Optional[str]:
    if not _PROVEDOR.match(provedor or ""):
        return None
    return os.path.join(state_dir, f"limites-{provedor}.json")


def _sanitizar_limites(limites: list) -> list:
    saida = []
    for item in limites or []:
        if not isinstance(item, dict):
            continue
        limpo = {}
        for chave in _CAMPOS_LIMITE:
            val = item.get(chave)
            if chave == "id":
                limpo[chave] = str(val or "").strip()[:80]
            elif chave == "nome":
                limpo[chave] = str(val or "").strip()[:200]
            elif chave == "usado_pct":
                if val is None:
                    limpo[chave] = None
                else:
                    try:
                        pct = float(val)
                        limpo[chave] = pct if 0 <= pct <= 100 else None
                    except (TypeError, ValueError):
                        limpo[chave] = None
            elif chave in ("reinicia_em", "janela_min"):
                if val is None:
                    limpo[chave] = None
                else:
                    try:
                        limpo[chave] = int(val)
                    except (TypeError, ValueError):
                        limpo[chave] = None
        if limpo.get("id"):
            saida.append(limpo)
    return saida


def gravar(
    state_dir: str,
    provedor: str,
    limites: list,
    plano: str = "",
    agora=time.time,
) -> None:
    if not limites and not (plano or "").strip():
        return
    caminho = _caminho(state_dir, provedor)
    if not caminho:
        return
    os.makedirs(state_dir, mode=0o700, exist_ok=True)
    dados = {
        "limites": _sanitizar_limites(limites),
        "plano": str(plano or "").strip()[:80],
        "atualizado": int(agora() if callable(agora) else agora),
    }
    tmp = caminho + f".{os.getpid()}.tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(dados, f, ensure_ascii=False)
        f.write("\n")
    os.chmod(tmp, 0o600)
    os.replace(tmp, caminho)
    try:
        os.chmod(caminho, 0o600)
    except OSError:
        pass


def ler(
    state_dir: str,
    provedor: str,
    max_idade: Optional[float] = None,
    agora=time.time,
) -> Optional[dict]:
    caminho = _caminho(state_dir, provedor)
    if not caminho:
        return None
    try:
        with open(caminho, encoding="utf-8") as f:
            dados = json.load(f)
    except (OSError, json.JSONDecodeError, TypeError, ValueError):
        return None
    if not isinstance(dados, dict):
        return None
    ts = dados.get("atualizado")
    try:
        atualizado = int(ts)
    except (TypeError, ValueError):
        return None
    agora_val = agora() if callable(agora) else agora
    if max_idade is not None and agora_val - atualizado > max_idade:
        return None
    return {
        "limites": _sanitizar_limites(dados.get("limites")),
        "plano": str(dados.get("plano") or "").strip(),
        "atualizado": atualizado,
    }