"""Registro em disco de sessões de agente (Codex / Claude Code) por conversa do chat (contrato C12)."""

from __future__ import annotations

import fcntl
import json
import os
import re
import tempfile
import time
from typing import Callable, Optional

from clippit_ia.agente.quentes import id_conversa_valido, id_sessao_valido

_ESTADOS = frozenset({"trabalhando", "aguardando", "pronta", "erro"})
_AGENTES = frozenset({"codex", "claude"})
_LIMITE_ENTRADAS = 30
_VERSAO = 1
_RE_AGENTE = re.compile(r"^[a-z][a-z0-9_]{0,31}$")


def _dados_padrao() -> str:
    return os.path.expanduser(os.environ.get("CLIPPIT_DATA_DIR", "~/.local/share/clippit"))


def _normalizar_agente(agente: str) -> str:
    texto = str(agente or "").strip().lower()
    if texto in _AGENTES:
        return texto
    if "codex" in texto:
        return "codex"
    if "claude" in texto:
        return "claude"
    if _RE_AGENTE.match(texto):
        return texto[:32]
    return ""


def _normalizar_titulo(titulo: str) -> str:
    t = re.sub(r"\s+", " ", str(titulo or "").strip())
    return t[:90] if t else ""


def _caminhos(dados_dir: Optional[str] = None) -> tuple[str, str, str]:
    base = os.path.expanduser(dados_dir or _dados_padrao())
    pasta = os.path.join(base, "agentes")
    arquivo = os.path.join(pasta, "sessoes.json")
    lock = os.path.join(pasta, "sessoes.lock")
    return pasta, arquivo, lock


def _estado_vazio() -> dict:
    return {"versao": _VERSAO, "sessoes": []}


def _ler_arquivo(arquivo: str) -> dict:
    try:
        with open(arquivo, encoding="utf-8") as f:
            dados = json.load(f)
    except (OSError, json.JSONDecodeError, TypeError):
        return _estado_vazio()
    if not isinstance(dados, dict):
        return _estado_vazio()
    lista = dados.get("sessoes")
    if not isinstance(lista, list):
        return _estado_vazio()
    return {"versao": int(dados.get("versao") or _VERSAO), "sessoes": [x for x in lista if isinstance(x, dict)]}


def _gravar_arquivo(pasta: str, arquivo: str, dados: dict) -> None:
    os.makedirs(pasta, mode=0o700, exist_ok=True)
    fd, tmp = tempfile.mkstemp(prefix=".sessoes-", suffix=".tmp", dir=pasta)
    try:
        try:
            os.fchmod(fd, 0o600)
        except OSError:
            pass
        with os.fdopen(fd, "w", encoding="utf-8") as f:
            json.dump(dados, f, ensure_ascii=False, separators=(",", ":"))
        os.chmod(tmp, 0o600)
        os.replace(tmp, arquivo)
        try:
            os.chmod(arquivo, 0o600)
        except OSError:
            pass
    except BaseException:
        try:
            os.unlink(tmp)
        except OSError:
            pass
        raise


def _com_trava(lock: str, callback: Callable[[], object]) -> object:
    pasta = os.path.dirname(lock)
    os.makedirs(pasta, mode=0o700, exist_ok=True)
    fd = os.open(lock, os.O_WRONLY | os.O_CREAT | os.O_APPEND, 0o600)
    with os.fdopen(fd, "a") as lf:
        fcntl.flock(lf.fileno(), fcntl.LOCK_EX)
        try:
            return callback()
        finally:
            fcntl.flock(lf.fileno(), fcntl.LOCK_UN)


def _podar(sessoes: list[dict], agora_ms: int) -> list[dict]:
    ordenadas = sorted(
        sessoes,
        key=lambda x: int(x.get("atualizado_ms") or 0),
        reverse=True,
    )
    return ordenadas[:_LIMITE_ENTRADAS]


def _indice_conversa(sessoes: list[dict], conversa: str) -> int:
    for i, item in enumerate(sessoes):
        if item.get("conversa") == conversa:
            return i
    return -1


def atualizar(
    conversa,
    *,
    agente: str,
    sessao_id: str = "",
    cwd: str = "",
    titulo: str = "",
    estado: str,
    dados_dir: Optional[str] = None,
    agora_ms: Optional[int] = None,
) -> bool:
    """Cria ou atualiza a entrada da conversa. Devolve False se `conversa` ou `estado` forem inválidos."""
    conversa = id_conversa_valido(conversa)
    estado = str(estado or "").strip().lower()
    ag = _normalizar_agente(agente)
    if not conversa or estado not in _ESTADOS or not ag:
        return False
    sid = id_sessao_valido(sessao_id)
    cwd_txt = str(cwd or "").strip()[:512]
    tit = _normalizar_titulo(titulo)
    ts = int(agora_ms if agora_ms is not None else time.time() * 1000)
    pasta, arquivo, lock = _caminhos(dados_dir)

    def dentro() -> bool:
        dados = _ler_arquivo(arquivo) if os.path.exists(arquivo) else _estado_vazio()
        sessoes = list(dados.get("sessoes") or [])
        entrada = {
            "conversa": conversa,
            "agente": ag,
            "sessao_id": sid,
            "cwd": cwd_txt,
            "titulo": tit,
            "estado": estado,
            "atualizado_ms": ts,
        }
        ix = _indice_conversa(sessoes, conversa)
        if ix >= 0:
            antiga = sessoes[ix]
            if not tit and antiga.get("titulo"):
                entrada["titulo"] = antiga["titulo"]
            if not sid and antiga.get("sessao_id"):
                entrada["sessao_id"] = id_sessao_valido(antiga.get("sessao_id"))
            if not cwd_txt and antiga.get("cwd"):
                entrada["cwd"] = str(antiga.get("cwd") or "")[:512]
            sessoes[ix] = entrada
        else:
            sessoes.append(entrada)
        dados["versao"] = _VERSAO
        dados["sessoes"] = _podar(sessoes, ts)
        _gravar_arquivo(pasta, arquivo, dados)
        return True

    try:
        return bool(_com_trava(lock, dentro))
    except OSError:
        return False


def remover(conversa, dados_dir: Optional[str] = None) -> bool:
    conversa = id_conversa_valido(conversa)
    if not conversa:
        return False
    pasta, arquivo, lock = _caminhos(dados_dir)
    if not os.path.exists(arquivo):
        return False

    def dentro() -> bool:
        dados = _ler_arquivo(arquivo)
        sessoes = list(dados.get("sessoes") or [])
        nova = [x for x in sessoes if x.get("conversa") != conversa]
        if len(nova) == len(sessoes):
            return False
        dados["sessoes"] = nova
        _gravar_arquivo(pasta, arquivo, dados)
        return True

    try:
        return bool(_com_trava(lock, dentro))
    except OSError:
        return False


def listar(dados_dir: Optional[str] = None) -> list[dict]:
    _, arquivo, lock = _caminhos(dados_dir)
    if not os.path.exists(arquivo):
        return []

    def dentro() -> list[dict]:
        dados = _ler_arquivo(arquivo)
        return list(dados.get("sessoes") or [])

    try:
        out = _com_trava(lock, dentro)
        return list(out) if isinstance(out, list) else []
    except OSError:
        return []


def obter(conversa, dados_dir: Optional[str] = None) -> Optional[dict]:
    conversa = id_conversa_valido(conversa)
    if not conversa:
        return None
    for item in listar(dados_dir):
        if item.get("conversa") == conversa:
            return dict(item)
    return None


def sessao_id_para_retomar(conversa, agente: str, dados_dir: Optional[str] = None) -> str:
    """Id de sessão do programa para `--resume` / `exec resume`, se bater com o agente."""
    conversa = id_conversa_valido(conversa)
    ag = _normalizar_agente(agente)
    if not conversa or not ag:
        return ""
    item = obter(conversa, dados_dir)
    if not item or item.get("agente") != ag:
        return ""
    if item.get("estado") == "erro":
        return ""
    return id_sessao_valido(item.get("sessao_id"))