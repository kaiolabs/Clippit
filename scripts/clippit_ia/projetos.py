"""Projetos do chat: leitura de `projetos.json` e qual pasta vale para cada pedido."""

from __future__ import annotations

import json
import os
import re
from typing import Optional

from . import base
from .agente import acesso as agente_acesso

_MODELO = re.compile(r"^[A-Za-z0-9_.:/@+|-]{1,120}$")
_INSTRUCOES_MAX = 2000


def caminho_arquivo(config_dir: str) -> str:
    return os.path.join(config_dir, "projetos.json")


def proibido(caminho: str, home: Optional[str] = None) -> bool:
    """Pastas onde o agente não deve trabalhar (segredos ou sistema inteiro)."""
    try:
        cam = os.path.realpath(caminho)
    except OSError:
        return True
    home_real = os.path.realpath(home or os.path.expanduser("~"))
    if cam == "/":
        return True
    if cam == home_real:
        return True
    raizes_sistema = ("/etc", "/proc", "/sys", "/dev", "/boot", "/root", "/usr", "/var", "/run")
    for raiz in raizes_sistema:
        if cam == raiz or cam.startswith(raiz + os.sep):
            return True
    sensiveis = (
        os.path.join(home_real, ".ssh"),
        os.path.join(home_real, ".gnupg"),
        os.path.join(home_real, ".aws"),
        os.path.join(home_real, ".kube"),
        os.path.join(home_real, ".config", "gcloud"),
        os.path.join(home_real, ".codex"),
        os.path.join(home_real, ".claude"),
        os.path.join(home_real, ".local", "share", "keyrings"),
    )
    for pasta in sensiveis:
        try:
            pasta = os.path.realpath(pasta)
        except OSError:
            continue
        if cam == pasta or cam.startswith(pasta + os.sep):
            return True
    return False


def _instrucoes_validas(texto: str) -> str:
    saida = []
    for ch in str(texto or ""):
        o = ord(ch)
        if o < 32 and ch not in "\n\t":
            continue
        saida.append(ch)
        if len(saida) >= _INSTRUCOES_MAX:
            break
    return "".join(saida)


def _item_valido(item: dict, home: str, vistos: set) -> Optional[dict]:
    if not isinstance(item, dict):
        return None
    bruto = str(item.get("caminho") or "").strip()
    if not bruto or not os.path.isabs(bruto):
        return None
    try:
        cam = os.path.realpath(bruto)
    except OSError:
        return None
    if not os.path.isdir(cam) or proibido(cam, home) or cam in vistos:
        return None
    vistos.add(cam)
    nome = str(item.get("nome") or "").strip() or os.path.basename(cam) or cam
    acc = str(item.get("acesso") or "").strip()
    if acc and acc not in agente_acesso.ACESSOS:
        acc = ""
    esf = base.esforco_valido(item.get("esforco"))
    mod = str(item.get("modelo") or "").strip()
    if mod and not _MODELO.match(mod):
        mod = ""
    return {
        "caminho": cam,
        "nome": nome,
        "acesso": acc,
        "esforco": esf,
        "modelo": mod,
        "instrucoes": _instrucoes_validas(item.get("instrucoes")),
    }


def carregar(config_dir: str, home: Optional[str] = None) -> list[dict]:
    home_real = home or os.path.expanduser("~")
    caminho = caminho_arquivo(config_dir)
    try:
        with open(caminho, encoding="utf-8") as f:
            dados = json.load(f)
    except (OSError, json.JSONDecodeError, TypeError, ValueError):
        return []
    itens = dados.get("projetos") if isinstance(dados, dict) else dados
    if not isinstance(itens, list):
        return []
    vistos: set = set()
    saida = []
    for item in itens:
        ok = _item_valido(item, home_real, vistos)
        if ok:
            saida.append(ok)
    return saida


def _contem_pasta(pasta: str, alvo: str) -> bool:
    """`pasta` contém `alvo` como pasta ou arquivo dentro (sem confundir prefixo)."""
    pasta = os.path.realpath(pasta)
    alvo = os.path.realpath(alvo)
    if alvo == pasta:
        return True
    return alvo.startswith(pasta + os.sep)


def _caminho_anexo(anexo: dict) -> str:
    if not isinstance(anexo, dict):
        return ""
    return str(anexo.get("caminho") or "").strip()


def resolver(
    projetos: list,
    anexos=None,
    explicito: str = "",
    home: Optional[str] = None,
) -> Optional[dict]:
    home = home or os.path.expanduser("~")
    exp = str(explicito or "").strip()
    if exp:
        try:
            exp = os.path.realpath(exp)
        except OSError:
            return None
        melhor_exp = None
        for proj in projetos:
            cam = proj.get("caminho") or ""
            # Projetos um dentro do outro: vale o mais específico (o de maior caminho), como nos anexos.
            if cam and _contem_pasta(cam, exp) and (melhor_exp is None or len(cam) > len(melhor_exp["caminho"])):
                melhor_exp = proj
        return melhor_exp
    melhor = None
    melhor_len = -1
    for proj in projetos:
        cam = proj.get("caminho") or ""
        if not cam:
            continue
        for anexo in anexos or []:
            ac = _caminho_anexo(anexo)
            if not ac:
                continue
            try:
                ac = os.path.realpath(ac)
            except OSError:
                continue
            if _contem_pasta(cam, ac) and len(cam) > melhor_len:
                melhor = proj
                melhor_len = len(cam)
    return melhor


def efetivo(projeto: dict, acessos_oferecidos: list) -> dict:
    acc = str(projeto.get("acesso") or "").strip()
    if acc not in (acessos_oferecidos or []):
        acc = ""
    return {
        "nome": projeto.get("nome") or "",
        "cwd": projeto.get("caminho") or "",
        "acesso": acc,
        "esforco": projeto.get("esforco") or "",
        "modelo": projeto.get("modelo") or "",
        "instrucoes": projeto.get("instrucoes") or "",
    }