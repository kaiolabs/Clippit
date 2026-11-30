"""Busca somente leitura em favoritos e histórico de navegadores (Firefox, Chromium…).

Nunca grava em log URL nem título. URLs com credencial ou parâmetros sensíveis são descartadas.
"""

from __future__ import annotations

import json
import os
import re
import sqlite3
import tempfile
import time
from pathlib import Path
from urllib.parse import parse_qsl, unquote, urlparse

_LIMITE_PADRAO = 20
_TEMPO_MAX_S = 2.0

_PARAM_SENSIVEL = re.compile(
    r"^(token|access_token|api_key|apikey|password|passwd|code|key|secret|session|auth|credential)$",
    re.I,
)
_FRAGMENT_SENSIVEL = re.compile(r"(?:^|&)(access_token|token|api_key)=", re.I)

_OFF = frozenset({"false", "0", "nao", "não", "off", "desligado", "no"})


def _raiz_perfis() -> Path:
    raw = os.environ.get("CLIPPIT_NAVEGADOR_RAIZ")
    return Path(raw).expanduser() if raw else Path.home()


def url_segura(url: str) -> bool:
    if not url or not isinstance(url, str):
        return False
    u = url.strip()
    if not u:
        return False
    try:
        p = urlparse(u)
    except ValueError:
        return False
    # Só páginas da web: favoritos podem ser bookmarklets (javascript:), arquivos locais, chrome://, data:…
    # e o lançador abre o que sobra com o programa padrão do sistema.
    if p.scheme.lower() not in ("http", "https") or not p.netloc:
        return False
    if p.username or p.password:
        return False
    if "@" in (p.netloc or ""):
        antes = (p.netloc or "").split("@", 1)[0]
        if ":" in antes:
            return False
    frag = unquote(p.fragment or "")
    if _FRAGMENT_SENSIVEL.search(frag):
        return False
    for nome, _ in parse_qsl(p.query or "", keep_blank_values=True):
        if _PARAM_SENSIVEL.match(nome.strip()):
            return False
    return True


def _titulo_seguro(t: str | None) -> str:
    if not t:
        return ""
    return str(t).strip()[:200]


def _firefox_perfis(raiz: Path) -> list[tuple[Path, str]]:
    out: list[tuple[Path, str]] = []
    bases = [
        raiz / ".mozilla" / "firefox",
        raiz / "snap" / "firefox" / "common" / ".mozilla" / "firefox",
        raiz / ".var" / "app" / "org.mozilla.firefox" / ".mozilla" / "firefox",
    ]
    for base in bases:
        if not base.is_dir():
            continue
        for prof in base.iterdir():
            if not prof.is_dir():
                continue
            db = prof / "places.sqlite"
            if db.is_file():
                out.append((db, f"Firefox ({prof.name})"))
    return out


def _chromium_perfis(raiz: Path) -> list[tuple[Path, str]]:
    cfg = raiz / ".config"
    defs = [
        ("google-chrome", "Chrome"),
        ("chromium", "Chromium"),
        ("BraveSoftware/Brave-Browser", "Brave"),
        ("microsoft-edge", "Edge"),
        ("vivaldi", "Vivaldi"),
    ]
    out: list[tuple[Path, str]] = []
    for pasta, rotulo in defs:
        root = cfg / pasta
        if not root.is_dir():
            continue
        for prof in root.iterdir():
            if not prof.is_dir():
                continue
            if (prof / "Bookmarks").is_file() or (prof / "History").is_file():
                out.append((prof, f"{rotulo} ({prof.name})"))
    return out


def _pasta_privada() -> Path:
    """Pasta 0700 só desta consulta, para a cópia do banco do navegador (que o navegador mantém trancado).

    Fica no XDG_RUNTIME_DIR (que só a própria pessoa lê) quando existe; a cópia nunca fica em um lugar que outros
    usuários consigam listar, nem por um instante (copiar permissões do original abriria essa janela).
    """
    base = os.environ.get("XDG_RUNTIME_DIR")
    if base and os.path.isdir(base):
        pai = Path(base) / "clippit-corretor"
        try:
            pai.mkdir(mode=0o700, exist_ok=True)
            return Path(tempfile.mkdtemp(prefix="nav-", dir=pai))
        except OSError:
            pass
    return Path(tempfile.mkdtemp(prefix="clippit-nav-"))


def _consulta_sqlite(caminho: Path, sql: str, params: tuple, t0: float) -> list[tuple]:
    import shutil

    if time.monotonic() - t0 > _TEMPO_MAX_S:
        return []
    pasta = None
    try:
        pasta = _pasta_privada()
        copia = pasta / "banco.sqlite"
        shutil.copyfile(caminho, copia)  # só o conteúdo: sem copiar as permissões do original
        os.chmod(copia, 0o600)
        con = sqlite3.connect(f"file:{copia}?mode=ro", uri=True, timeout=0.5)
        try:
            cur = con.execute(sql, params)
            return list(cur.fetchall())
        finally:
            con.close()
    except (OSError, sqlite3.Error):
        return []
    finally:
        if pasta is not None:
            shutil.rmtree(pasta, ignore_errors=True)


def _firefox_favoritos(db: Path, consulta: str, limite: int, t0: float) -> list[dict]:
    q = f"%{consulta}%"
    sql = """
        SELECT p.title, p.url
        FROM moz_bookmarks b
        JOIN moz_places p ON b.fk = p.id
        WHERE b.type = 1 AND p.url NOT LIKE 'place:%'
          AND (p.title LIKE ? OR p.url LIKE ?)
        ORDER BY p.visit_count DESC
        LIMIT ?
    """
    rows = _consulta_sqlite(db, sql, (q, q, limite), t0)
    out = []
    for titulo, url in rows:
        if not url_segura(url):
            continue
        out.append(
            {
                "titulo": _titulo_seguro(titulo) or url.split("://", 1)[-1][:80],
                "url": url,
                "fonte": "",
                "tipo": "favorito",
            }
        )
    return out


def _firefox_historico(db: Path, consulta: str, limite: int, t0: float) -> list[dict]:
    q = f"%{consulta}%"
    sql = """
        SELECT title, url FROM moz_places
        WHERE url NOT LIKE 'place:%' AND hidden = 0
          AND (title LIKE ? OR url LIKE ?)
        ORDER BY visit_count DESC
        LIMIT ?
    """
    rows = _consulta_sqlite(db, sql, (q, q, limite), t0)
    out = []
    for titulo, url in rows:
        if not url_segura(url):
            continue
        out.append(
            {
                "titulo": _titulo_seguro(titulo) or url.split("://", 1)[-1][:80],
                "url": url,
                "fonte": "",
                "tipo": "historico",
            }
        )
    return out


def _chromium_bookmarks_json(arquivo: Path, consulta: str, limite: int, t0: float) -> list[dict]:
    if time.monotonic() - t0 > _TEMPO_MAX_S:
        return []
    try:
        with open(arquivo, encoding="utf-8") as f:
            data = json.load(f)
    except (OSError, ValueError, json.JSONDecodeError):
        return []
    ql = consulta.casefold()
    out: list[dict] = []

    def walk(node):
        nonlocal out
        if time.monotonic() - t0 > _TEMPO_MAX_S or len(out) >= limite:
            return
        if not isinstance(node, dict):
            return
        if node.get("type") == "url":
            url = node.get("url") or ""
            nome = node.get("name") or ""
            if ql in nome.casefold() or ql in url.casefold():
                if url_segura(url):
                    out.append(
                        {
                            "titulo": _titulo_seguro(nome) or url.split("://", 1)[-1][:80],
                            "url": url,
                            "fonte": "",
                            "tipo": "favorito",
                        }
                    )
        for ch in node.get("children") or []:
            walk(ch)

    for root in (data.get("roots") or {}).values():
        walk(root)
    return out[:limite]


def _chromium_historico(db: Path, consulta: str, limite: int, t0: float) -> list[dict]:
    q = f"%{consulta}%"
    sql = """
        SELECT title, url FROM urls
        WHERE hidden = 0 AND (title LIKE ? OR url LIKE ?)
        ORDER BY last_visit_time DESC
        LIMIT ?
    """
    rows = _consulta_sqlite(db, sql, (q, q, limite), t0)
    out = []
    for titulo, url in rows:
        if not url_segura(url):
            continue
        out.append(
            {
                "titulo": _titulo_seguro(titulo) or url.split("://", 1)[-1][:80],
                "url": url,
                "fonte": "",
                "tipo": "historico",
            }
        )
    return out


def _dedup(itens: list[dict]) -> list[dict]:
    visto: set[str] = set()
    out = []
    for it in itens:
        u = it.get("url") or ""
        if u in visto:
            continue
        visto.add(u)
        out.append(it)
    return out


def buscar(consulta: str, *, limite: int = _LIMITE_PADRAO, historico: bool = False) -> list[dict]:
    consulta = (consulta or "").strip()
    if len(consulta) < 2:
        return []
    limite = max(1, min(int(limite), 50))
    t0 = time.monotonic()
    raiz = _raiz_perfis()
    resultados: list[dict] = []

    for db, fonte in _firefox_perfis(raiz):
        if time.monotonic() - t0 > _TEMPO_MAX_S:
            break
        try:
            fav = _firefox_favoritos(db, consulta, limite, t0)
            for it in fav:
                it["fonte"] = fonte
            resultados.extend(fav)
            if historico:
                hist = _firefox_historico(db, consulta, limite, t0)
                for it in hist:
                    it["fonte"] = fonte
                resultados.extend(hist)
        except Exception:
            continue

    for perfil, fonte in _chromium_perfis(raiz):
        if time.monotonic() - t0 > _TEMPO_MAX_S:
            break
        try:
            bm = perfil / "Bookmarks"
            if bm.is_file():
                fav = _chromium_bookmarks_json(bm, consulta, limite, t0)
                for it in fav:
                    it["fonte"] = fonte
                resultados.extend(fav)
            if historico:
                hist_db = perfil / "History"
                if hist_db.is_file():
                    hist = _chromium_historico(hist_db, consulta, limite, t0)
                    for it in hist:
                        it["fonte"] = fonte
                    resultados.extend(hist)
        except Exception:
            continue

    resultados = _dedup(resultados)
    return resultados[:limite]