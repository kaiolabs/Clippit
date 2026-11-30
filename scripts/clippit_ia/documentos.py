"""Índice local de documentos (RAG): extração, trechos, busca híbrida e pergunta."""

from __future__ import annotations

import hashlib
import html
import json
import os
import re
import shutil
import sqlite3
import threading
import time
import zipfile
import xml.etree.ElementTree as ET
from html.parser import HTMLParser
from typing import Callable

from clippit_ia import busca_hibrida, vetores_util

_DOCS_DIRNAME = "docs"
_MAX_TEXTO_ARQUIVO = 5 * 1024 * 1024
_MAX_PROFUNDIDADE = 10
_MAX_ARQUIVOS = 8000
_TAMANHO_TRECHO = 800
_SOBREPOSICAO = 120
_LOTE_EMBED = 10
_IGNORAR_DIRS = {".git", "node_modules", "__pycache__", ".venv", "venv"}
_EXT_TEXTO = {
    ".txt", ".md", ".rst", ".org", ".csv", ".json", ".py", ".js", ".ts", ".jsx", ".tsx",
    ".c", ".h", ".cpp", ".hpp", ".rs", ".go", ".java", ".kt", ".sh", ".bash", ".zsh",
    ".toml", ".yaml", ".yml", ".ini", ".conf", ".xml", ".html", ".htm",
}
_EXT_ZIP = {".docx", ".odt", ".epub"}
_EXT_PDF = {".pdf"}

_INDEX_LOCK = threading.Lock()
_INDEX_POR_DIR: dict[str, "IndiceDocumentos"] = {}


class _StripHtml(HTMLParser):
    def __init__(self):
        super().__init__()
        self._partes: list[str] = []

    def handle_data(self, data):
        self._partes.append(data)

    def texto(self) -> str:
        return " ".join(self._partes)


def _limpar_xml(texto: str) -> str:
    return re.sub(r"\s+", " ", html.unescape(ET.tostring(ET.fromstring(texto), method="text", encoding="unicode")))


def extrair_html(bruto: bytes) -> str:
    try:
        s = bruto.decode("utf-8", errors="replace")
    except Exception:
        return ""
    p = _StripHtml()
    try:
        p.feed(s)
    except Exception:
        return re.sub(r"<[^>]+>", " ", s)
    return p.texto()


def extrair_docx(caminho: str) -> str:
    try:
        with zipfile.ZipFile(caminho) as z:
            xml = z.read("word/document.xml")
        root = ET.fromstring(xml)
        ns = {"w": "http://schemas.openxmlformats.org/wordprocessingml/2006/main"}
        partes = []
        for t in root.iter("{http://schemas.openxmlformats.org/wordprocessingml/2006/main}t"):
            if t.text:
                partes.append(t.text)
        return " ".join(partes)
    except Exception:
        return ""


def extrair_odt(caminho: str) -> str:
    try:
        with zipfile.ZipFile(caminho) as z:
            xml = z.read("content.xml")
        root = ET.fromstring(xml)
        return " ".join(root.itertext())
    except Exception:
        return ""


def extrair_epub(caminho: str) -> str:
    try:
        with zipfile.ZipFile(caminho) as z:
            partes = []
            for nome in z.namelist():
                if nome.lower().endswith((".xhtml", ".html", ".htm")):
                    partes.append(extrair_html(z.read(nome)))
            return "\n".join(partes)
    except Exception:
        return ""


def extrair_pdf(caminho: str) -> tuple[str, str | None]:
    exe = shutil.which("pdftotext")
    if not exe:
        return "", "sem_pdftotext"
    try:
        import subprocess

        out = subprocess.run([exe, "-enc", "UTF-8", caminho, "-"], capture_output=True, text=True, timeout=60)
        if out.returncode != 0:
            return "", "pdftotext_erro"
        return (out.stdout or "").strip(), None
    except (OSError, subprocess.TimeoutExpired):
        return "", "pdftotext_erro"


def extrair_texto_arquivo(caminho: str) -> tuple[str, str | None]:
    ext = os.path.splitext(caminho)[1].lower()
    try:
        if ext in _EXT_PDF:
            return extrair_pdf(caminho)
        if ext in _EXT_ZIP:
            if ext == ".docx":
                return extrair_docx(caminho), None
            if ext == ".odt":
                return extrair_odt(caminho), None
            if ext == ".epub":
                return extrair_epub(caminho), None
        if ext in _EXT_TEXTO or ext == "":
            with open(caminho, "rb") as f:
                bruto = f.read(_MAX_TEXTO_ARQUIVO + 1)
            if len(bruto) > _MAX_TEXTO_ARQUIVO:
                return "", "muito_grande"
            if ext in (".html", ".htm"):
                return extrair_html(bruto), None
            try:
                return bruto.decode("utf-8"), None
            except UnicodeDecodeError:
                return bruto.decode("latin-1", errors="replace"), None
    except OSError:
        return "", "erro_leitura"
    return "", "formato_ignorado"


def dividir_trechos(texto: str) -> list[str]:
    texto = re.sub(r"\r\n?", "\n", (texto or "").strip())
    if not texto:
        return []
    blocos = re.split(r"\n\s*\n", texto)
    trechos: list[str] = []
    buf = ""
    for bloco in blocos:
        bloco = bloco.strip()
        if not bloco:
            continue
        if len(bloco) <= _TAMANHO_TRECHO:
            candidato = (buf + "\n\n" + bloco).strip() if buf else bloco
            if len(candidato) <= _TAMANHO_TRECHO:
                buf = candidato
                continue
            if buf:
                trechos.append(buf)
            buf = bloco
            continue
        if buf:
            trechos.append(buf)
            buf = ""
        pos = 0
        while pos < len(bloco):
            fim = min(pos + _TAMANHO_TRECHO, len(bloco))
            pedaco = bloco[pos:fim]
            trechos.append(pedaco)
            if fim >= len(bloco):
                break
            pos = max(fim - _SOBREPOSICAO, pos + 1)
    if buf:
        trechos.append(buf)
    return trechos


def _dentro_pastas(caminho: str, pastas: list[str]) -> bool:
    real = os.path.realpath(caminho)
    for p in pastas:
        base = os.path.realpath(os.path.expanduser(p.strip()))
        if not base or not os.path.isdir(base):
            continue
        try:
            if os.path.commonpath([real, base]) == base:
                return True
        except ValueError:
            continue
    return False


def _deve_ignorar(caminho: str, secret_re) -> bool:
    partes = caminho.split(os.sep)
    if any(p.startswith(".") and p not in (".", "..") for p in partes):
        return True
    if any(p in _IGNORAR_DIRS for p in partes):
        return True
    if secret_re and secret_re.search(caminho):
        return True
    return False


class IndiceDocumentos:
    def __init__(
        self,
        base_dir: str,
        pastas: list[str],
        embed_fn: Callable[[list[str]], list[list[float]] | None],
        secret_re=None,
    ):
        self.base_dir = base_dir
        self.pastas = [os.path.expanduser(p.strip()) for p in pastas if p.strip()]
        self.embed_fn = embed_fn
        self.secret_re = secret_re
        self.db_path = os.path.join(base_dir, "indice.db")
        self.vec_path = os.path.join(base_dir, "vetores-trechos.json")
        self._lock = threading.Lock()
        self._indexando = False
        self._vetores: dict[str, list[float]] = {}
        os.makedirs(base_dir, mode=0o700, exist_ok=True)
        self._init_db()
        self._carregar_vetores()

    def _init_db(self) -> None:
        with sqlite3.connect(self.db_path) as con:
            con.execute(
                "CREATE TABLE IF NOT EXISTS arquivos ("
                "path TEXT PRIMARY KEY, mtime REAL, size INTEGER, status TEXT, motivo TEXT)"
            )
            con.execute(
                "CREATE TABLE IF NOT EXISTS trechos ("
                "id INTEGER PRIMARY KEY AUTOINCREMENT, path TEXT, ordem INTEGER, texto TEXT, hash TEXT)"
            )
            con.execute(
                "CREATE VIRTUAL TABLE IF NOT EXISTS trechos_fts USING fts5("
                "texto, content='trechos', content_rowid='id', tokenize='unicode61')"
            )
            con.commit()

    def _carregar_vetores(self) -> None:
        try:
            with open(self.vec_path, encoding="utf-8") as f:
                self._vetores = {str(k): v for k, v in json.load(f).items()}
        except (OSError, ValueError, TypeError):
            self._vetores = {}

    def _salvar_vetores(self) -> None:
        vetores_util.gravar_json_atomico(self.vec_path, self._vetores)

    def _listar_arquivos(self) -> list[str]:
        saida: list[str] = []
        for pasta in self.pastas:
            if not os.path.isdir(pasta):
                continue
            for raiz, dirs, nomes in os.walk(pasta):
                dirs[:] = [d for d in dirs if d not in _IGNORAR_DIRS and not d.startswith(".")]
                prof = raiz[len(pasta) :].count(os.sep)
                if prof > _MAX_PROFUNDIDADE:
                    dirs.clear()
                    continue
                for nome in nomes:
                    if nome.startswith("."):
                        continue
                    caminho = os.path.join(raiz, nome)
                    if not _dentro_pastas(caminho, self.pastas):
                        continue
                    if _deve_ignorar(caminho, self.secret_re):
                        continue
                    saida.append(caminho)
                    if len(saida) >= _MAX_ARQUIVOS:
                        return saida
        return saida

    def status(self) -> dict:
        with sqlite3.connect(self.db_path) as con:
            arquivos = con.execute("SELECT COUNT(*) FROM arquivos WHERE status='ok'").fetchone()[0]
            trechos = con.execute("SELECT COUNT(*) FROM trechos").fetchone()[0]
        return {
            "ativo": True,
            "pastas": self.pastas,
            "arquivos": arquivos,
            "trechos": trechos,
            "indexando": self._indexando,
            "ultima": time.strftime("%Y-%m-%dT%H:%M:%S", time.localtime(self._mtime_indice())),
            "pdftotext": bool(shutil.which("pdftotext")),
        }

    def _mtime_indice(self) -> float:
        try:
            return os.path.getmtime(self.db_path)
        except OSError:
            return 0.0

    def indexar(self, *, segundo_plano: bool = True) -> None:
        if segundo_plano:
            if self._indexando:
                return
            threading.Thread(target=self._indexar_corpo, daemon=True).start()
            return
        self._indexar_corpo()

    def _indexar_corpo(self) -> None:
        self._indexando = True
        try:
            vivos = set(self._listar_arquivos())
            with self._lock, sqlite3.connect(self.db_path) as con:
                for (apagado,) in con.execute("SELECT path FROM arquivos"):
                    if apagado not in vivos:
                        ids = [r[0] for r in con.execute("SELECT id FROM trechos WHERE path=?", (apagado,))]
                        for tid in ids:
                            con.execute("DELETE FROM trechos_fts WHERE rowid=?", (tid,))
                            con.execute("DELETE FROM trechos WHERE id=?", (tid,))
                            self._vetores.pop(str(tid), None)
                        con.execute("DELETE FROM arquivos WHERE path=?", (apagado,))
                con.commit()
            for caminho in vivos:
                self._indexar_arquivo(caminho)
            self._salvar_vetores()
            ids_validos = set()
            with sqlite3.connect(self.db_path) as con:
                for (tid,) in con.execute("SELECT id FROM trechos"):
                    ids_validos.add(str(tid))
            self._vetores = {k: v for k, v in self._vetores.items() if k in ids_validos}
            self._salvar_vetores()
        finally:
            self._indexando = False

    def _indexar_arquivo(self, caminho: str) -> None:
        try:
            st = os.stat(caminho)
        except OSError:
            return
        with sqlite3.connect(self.db_path) as con:
            ant = con.execute(
                "SELECT mtime, size FROM arquivos WHERE path=?", (caminho,)
            ).fetchone()
            if ant and ant[0] == st.st_mtime and ant[1] == st.st_size:
                return
        texto, motivo = extrair_texto_arquivo(caminho)
        status = "ok" if texto else "ignorado"
        with sqlite3.connect(self.db_path) as con:
            antigos = [r[0] for r in con.execute("SELECT id FROM trechos WHERE path=?", (caminho,))]
            for tid in antigos:
                con.execute("DELETE FROM trechos_fts WHERE rowid=?", (tid,))
                con.execute("DELETE FROM trechos WHERE id=?", (tid,))
                self._vetores.pop(str(tid), None)
            con.execute(
                "INSERT INTO arquivos(path,mtime,size,status,motivo) VALUES(?,?,?,?,?) "
                "ON CONFLICT(path) DO UPDATE SET mtime=excluded.mtime,size=excluded.size,"
                "status=excluded.status,motivo=excluded.motivo",
                (caminho, st.st_mtime, st.st_size, status, motivo or ""),
            )
            if not texto:
                con.commit()
                return
            trechos = dividir_trechos(texto)
            novos_ids = []
            for ordem, pedaco in enumerate(trechos):
                h = hashlib.sha1(pedaco.encode()).hexdigest()[:12]
                cur = con.execute(
                    "INSERT INTO trechos(path,ordem,texto,hash) VALUES(?,?,?,?)",
                    (caminho, ordem, pedaco, h),
                )
                tid = cur.lastrowid
                con.execute("INSERT INTO trechos_fts(rowid, texto) VALUES(?,?)", (tid, pedaco))
                novos_ids.append((tid, pedaco))
            con.commit()
        pendentes = []
        for tid, pedaco in novos_ids:
            chave = str(tid)
            if chave in self._vetores:
                continue
            pendentes.append((chave, pedaco))
        for off in range(0, len(pendentes), _LOTE_EMBED):
            lote = pendentes[off : off + _LOTE_EMBED]
            vecs = self.embed_fn([t[:4000] for _, t in lote])
            if vecs is None:
                break
            for (chave, _), v in zip(lote, vecs):
                self._vetores[chave] = [round(x, 5) for x in v]

    def buscar(self, consulta: str, limite: int = 8) -> list[dict]:
        consulta = (consulta or "").strip()
        if not consulta:
            return []
        limite = max(1, min(limite, 30))
        candidatos: dict[int, dict] = {}
        with sqlite3.connect(self.db_path) as con:
            try:
                for rowid, texto, path in con.execute(
                    "SELECT t.id, t.texto, t.path FROM trechos_fts f "
                    "JOIN trechos t ON t.id=f.rowid WHERE trechos_fts MATCH ? LIMIT ?",
                    (consulta.replace('"', '""'), limite * 4),
                ):
                    candidatos[rowid] = {"arquivo": path, "trecho": texto, "bm25": 1.0}
            except sqlite3.OperationalError:
                pass
            for rowid, texto, path in con.execute(
                "SELECT id, texto, path FROM trechos WHERE texto LIKE ? LIMIT ?",
                (f"%{consulta[:200]}%", limite * 4),
            ):
                candidatos.setdefault(rowid, {"arquivo": path, "trecho": texto, "bm25": 0.5})
        ids = list(candidatos)
        textos = [candidatos[i]["trecho"] for i in ids]
        vetores = [self._vetores.get(str(i)) for i in ids]
        qv = None
        emb = self.embed_fn([consulta[-600:]])
        if emb:
            qv = emb[0]
        ranking = busca_hibrida.ranking_hibrido(consulta, textos, vetores, qv, limiar_score=0.05)
        if not ranking and ids:
            ranking = [(0.5, i) for i in range(min(len(ids), limite))]
        saida = []
        for score, idx in ranking[:limite]:
            i = ids[idx]
            c = candidatos[i]
            saida.append({
                "arquivo": c["arquivo"],
                "trecho": c["trecho"][:600],
                "score": round(float(score), 4),
                "pagina": None,
            })
        return saida

    def montar_prompt(self, pergunta: str, trechos: list[dict]) -> list[dict]:
        if not trechos:
            bloco = "(Nenhum trecho relevante foi encontrado nos seus documentos.)"
        else:
            partes = []
            for n, t in enumerate(trechos, 1):
                partes.append(f"[{n}] Arquivo: {t['arquivo']}\n{t['trecho'][:900]}")
            bloco = "\n\n".join(partes)
        sistema = (
            "Você responde perguntas usando SOMENTE os trechos de documentos abaixo. "
            "Se a resposta não estiver nos trechos, diga claramente: "
            "\"Não encontrei isso nos seus documentos.\" "
            "Cite os números [n] das fontes usadas. Responda em português do Brasil, de forma curta."
        )
        usuario = f"Trechos:\n{bloco}\n\nPergunta: {pergunta.strip()}"
        return [{"role": "system", "content": sistema}, {"role": "user", "content": usuario[:14000]}]


def obter_indice(
    data_dir: str,
    pastas: list[str],
    embed_fn: Callable[[list[str]], list[list[float]] | None],
    secret_re=None,
) -> IndiceDocumentos:
    base = os.path.join(data_dir, _DOCS_DIRNAME)
    chave = base + "\0".join(pastas)
    with _INDEX_LOCK:
        if chave not in _INDEX_POR_DIR:
            _INDEX_POR_DIR[chave] = IndiceDocumentos(base, pastas, embed_fn, secret_re)
        return _INDEX_POR_DIR[chave]


def docs_pastas_de_cfg(cfg: dict) -> list[str]:
    raw = str(cfg.get("docs_pastas", "") or "").strip()
    if not raw:
        return []
    return [p for p in raw.split(":") if p.strip()]


def docs_ativo(cfg: dict) -> bool:
    v = str(cfg.get("docs_ativo", "false")).strip().lower()
    return v in ("true", "1", "sim", "yes", "ligado", "on")


def documentos_status(data_dir: str, cfg: dict, embed_fn, secret_re) -> dict:
    if not docs_ativo(cfg):
        pastas = docs_pastas_de_cfg(cfg)
        return {
            "ativo": False,
            "pastas": pastas,
            "arquivos": 0,
            "trechos": 0,
            "indexando": False,
            "ultima": None,
        }
    pastas = docs_pastas_de_cfg(cfg)
    if not pastas:
        return {
            "ativo": True,
            "pastas": [],
            "arquivos": 0,
            "trechos": 0,
            "indexando": False,
            "ultima": None,
        }
    idx = obter_indice(data_dir, pastas, embed_fn, secret_re)
    return idx.status()


def documentos_indexar(data_dir: str, cfg: dict, embed_fn, secret_re) -> dict:
    if not docs_ativo(cfg):
        return {"ok": False, "motivo": "desligado"}
    pastas = docs_pastas_de_cfg(cfg)
    if not pastas:
        return {"ok": False, "motivo": "sem_pastas"}
    idx = obter_indice(data_dir, pastas, embed_fn, secret_re)
    idx.indexar(segundo_plano=True)
    return {"ok": True}


def documentos_buscar(data_dir: str, cfg: dict, consulta: str, limite: int, embed_fn, secret_re) -> dict:
    if not docs_ativo(cfg):
        return {"itens": [], "motivo": "desligado"}
    pastas = docs_pastas_de_cfg(cfg)
    if not pastas:
        return {"itens": []}
    idx = obter_indice(data_dir, pastas, embed_fn, secret_re)
    return {"itens": idx.buscar(consulta, limite)}


def documentos_perguntar(
    data_dir: str,
    cfg: dict,
    pergunta: str,
    embed_fn,
    secret_re,
    *,
    ia_ligada: bool,
    completar_chat: Callable[[list[dict]], str],
) -> dict:
    if not docs_ativo(cfg):
        return {"resposta": "Os documentos estão desligados (docs_ativo = false no corretor.conf).", "fontes": []}
    if not ia_ligada:
        return {"resposta": "A IA está desligada nas configurações.", "fontes": []}
    pastas = docs_pastas_de_cfg(cfg)
    if not pastas:
        return {
            "resposta": "Defina docs_pastas no corretor.conf (pastas separadas por dois pontos).",
            "fontes": [],
        }
    idx = obter_indice(data_dir, pastas, embed_fn, secret_re)
    trechos = idx.buscar(pergunta, 8)
    fontes = [{"arquivo": t["arquivo"], "trecho": t["trecho"], "pagina": t.get("pagina")} for t in trechos]
    if not trechos:
        return {"resposta": "Não encontrei isso nos seus documentos.", "fontes": []}
    mensagens = idx.montar_prompt(pergunta, trechos)
    try:
        resposta = completar_chat(mensagens)
    except Exception as e:
        return {"resposta": f"Não consegui falar com a IA: {e}", "fontes": fontes}
    if not (resposta or "").strip():
        resposta = "Não encontrei isso nos seus documentos."
    return {"resposta": resposta.strip(), "fontes": fontes}