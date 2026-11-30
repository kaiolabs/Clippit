"""Índice local de documentos (RAG): extração, trechos, busca híbrida e pergunta."""

from __future__ import annotations

import hashlib
import heapq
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

from clippit_ia import busca_hibrida, redacao_documentos, vetores_util

trecho_tem_segredo = redacao_documentos.trecho_tem_segredo
redigir_segredos = redacao_documentos.redigir_segredos

_DOCS_DIRNAME = "docs"
_MAX_TEXTO_ARQUIVO = 5 * 1024 * 1024
# Documentos em zip (docx/odt/epub): cada parte descomprimida vale o mesmo que um arquivo de texto, e um
# livro inteiro (todas as partes de HTML somadas) no máximo isto. Zip bomb de poucos KB pede GB na memória.
_MAX_TOTAL_ZIP = 32 * 1024 * 1024
_MAX_PROFUNDIDADE = 10
_MAX_ARQUIVOS = 8000
_TAMANHO_TRECHO = 800
_SOBREPOSICAO = 120
_LOTE_EMBED = 10
_SALVAR_VETORES_ARQUIVOS = 8
_SALVAR_VETORES_SEGUNDOS = 5.0
_VARREDURA_VETORES = 20000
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


class _MuitoGrande(Exception):
    """Uma parte do zip descomprimida passa do limite: o arquivo não é indexado."""


def _ler_parte_zip(z: zipfile.ZipFile, nome: str, limite: int | None = None) -> bytes:
    """Lê uma parte do zip sem nunca descomprimir mais que `limite` bytes (padrão: o de arquivo de texto)."""
    limite = _MAX_TEXTO_ARQUIVO if limite is None else limite
    info = z.getinfo(nome)
    # O tamanho do cabeçalho já recusa o óbvio sem descomprimir nada…
    if info.file_size > limite:
        raise _MuitoGrande(nome)
    # …e a leitura é limitada de qualquer jeito, caso o cabeçalho minta.
    with z.open(info) as f:
        dados = f.read(limite + 1)
    if len(dados) > limite:
        raise _MuitoGrande(nome)
    return dados


def extrair_docx(caminho: str) -> str:
    try:
        with zipfile.ZipFile(caminho) as z:
            xml = _ler_parte_zip(z, "word/document.xml")
        root = ET.fromstring(xml)
        ns = {"w": "http://schemas.openxmlformats.org/wordprocessingml/2006/main"}
        partes = []
        for t in root.iter("{http://schemas.openxmlformats.org/wordprocessingml/2006/main}t"):
            if t.text:
                partes.append(t.text)
        return " ".join(partes)
    except _MuitoGrande:
        raise
    except Exception:
        return ""


def extrair_odt(caminho: str) -> str:
    try:
        with zipfile.ZipFile(caminho) as z:
            xml = _ler_parte_zip(z, "content.xml")
        root = ET.fromstring(xml)
        return " ".join(root.itertext())
    except _MuitoGrande:
        raise
    except Exception:
        return ""


def extrair_epub(caminho: str) -> str:
    try:
        with zipfile.ZipFile(caminho) as z:
            partes = []
            restante = _MAX_TOTAL_ZIP
            for nome in z.namelist():
                if nome.lower().endswith((".xhtml", ".html", ".htm")):
                    bruto = _ler_parte_zip(z, nome, min(_MAX_TEXTO_ARQUIVO, restante))
                    restante -= len(bruto)
                    partes.append(extrair_html(bruto))
            return "\n".join(partes)
    except _MuitoGrande:
        raise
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
            try:
                if ext == ".docx":
                    return extrair_docx(caminho), None
                if ext == ".odt":
                    return extrair_odt(caminho), None
                if ext == ".epub":
                    return extrair_epub(caminho), None
            except _MuitoGrande:
                return "", "muito_grande"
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


def _bases(pastas: list[str]) -> list[str]:
    """Pastas escolhidas, normalizadas (sem barra final), para comparar caminhos sem tocar no disco."""
    return [os.path.normpath(os.path.expanduser(p.strip())) for p in pastas if p and p.strip()]


def _sob_pastas(caminho: str, bases: list[str]) -> bool:
    """Filtro LEXICAL (sem realpath): os caminhos guardados no índice já foram validados ao indexar.
    Serve para esconder o que sobrou de pastas que o usuário tirou da lista; é barato para listas grandes."""
    c = os.path.normpath(caminho or "")
    return any(c == b or c.startswith(b.rstrip(os.sep) + os.sep) for b in bases)


def _relativo(caminho: str, raiz: str | None) -> str:
    """Caminho abaixo da pasta que o usuário escolheu: o nome das pastas ACIMA dela não conta como sensível
    (quem escolheu `~/privado/docs` quer ler `docs`; só o que há dentro é avaliado pelo nome)."""
    if raiz:
        try:
            return os.path.relpath(caminho, raiz)
        except ValueError:
            pass
    return caminho


def _deve_ignorar_arquivo(caminho: str, secret_re, pastas: list[str], raiz: str | None = None) -> bool:
    partes = caminho.split(os.sep)
    if any(p.startswith(".") and p not in (".", "..") for p in partes):
        return True
    if any(p in _IGNORAR_DIRS for p in partes):
        return True
    if secret_re and secret_re.search(caminho):
        return True
    if os.path.islink(caminho):
        try:
            destino = os.path.realpath(caminho)
        except OSError:
            return True
        if not _dentro_pastas(destino, pastas):
            return True
        # O nome do alvo também conta: um link com nome inocente para `senhas.txt` não pode passar.
        if not redacao_documentos.caminho_indexavel(os.path.basename(destino)):
            return True
    if not redacao_documentos.caminho_indexavel(_relativo(caminho, raiz)):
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
        self._bases = _bases(self.pastas)
        self._db_inicializado = False
        self._ao_progredir: Callable[[], None] | None = None
        if os.path.isfile(self.db_path):
            self._garantir_pasta_e_db()

    def _garantir_pasta_e_db(self) -> None:
        os.makedirs(self.base_dir, mode=0o700, exist_ok=True)
        if not self._db_inicializado:
            self._init_db()
            self._carregar_vetores()
            self._db_inicializado = True

    def _chmod_arquivos_db(self) -> None:
        for caminho in (self.db_path, self.db_path + "-wal", self.db_path + "-shm"):
            if os.path.exists(caminho):
                try:
                    os.chmod(caminho, 0o600)
                except OSError:
                    pass

    def _init_db(self) -> None:
        novato = not os.path.exists(self.db_path)
        if novato:
            fd = os.open(self.db_path, os.O_RDWR | os.O_CREAT, 0o600)
            os.close(fd)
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
            con.execute(
                "CREATE TABLE IF NOT EXISTS meta (chave TEXT PRIMARY KEY, valor INTEGER)"
            )
            con.commit()
        self._chmod_arquivos_db()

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
                    if _deve_ignorar_arquivo(caminho, self.secret_re, self.pastas, pasta):
                        continue
                    saida.append(caminho)
                    if len(saida) >= _MAX_ARQUIVOS:
                        return saida
        return saida

    def _ler_meta(self, chave: str) -> int:
        with sqlite3.connect(self.db_path) as con:
            row = con.execute("SELECT valor FROM meta WHERE chave=?", (chave,)).fetchone()
            return int(row[0]) if row else 0

    def _gravar_meta(self, chave: str, valor: int) -> None:
        with sqlite3.connect(self.db_path) as con:
            con.execute(
                "INSERT INTO meta(chave,valor) VALUES(?,?) "
                "ON CONFLICT(chave) DO UPDATE SET valor=excluded.valor",
                (chave, valor),
            )
            con.commit()

    def _contar_visivel(self) -> tuple[int, int]:
        if not os.path.isfile(self.db_path):
            return 0, 0
        arquivos = trechos = 0
        try:
            with sqlite3.connect(self.db_path) as con:
                for (path,) in con.execute("SELECT path FROM arquivos WHERE status='ok'"):
                    if _sob_pastas(path, self._bases):
                        arquivos += 1
                for path, n in con.execute("SELECT path, COUNT(*) FROM trechos GROUP BY path"):
                    if _sob_pastas(path, self._bases):
                        trechos += n
        except sqlite3.Error:
            return 0, 0
        return arquivos, trechos

    def status(self) -> dict:
        trechos_ignorados = 0
        if os.path.isfile(self.db_path):
            try:
                with sqlite3.connect(self.db_path) as con:
                    ignorados = con.execute(
                        "SELECT valor FROM meta WHERE chave='trechos_ignorados'"
                    ).fetchone()
                    trechos_ignorados = int(ignorados[0]) if ignorados else 0
            except sqlite3.Error:
                pass
        arquivos, trechos = self._contar_visivel()
        ultima = self._mtime_indice()
        return {
            "ativo": True,
            "pastas": self.pastas,
            "arquivos": arquivos,
            "trechos": trechos,
            "trechos_ignorados": trechos_ignorados,
            "indexando": self._indexando,
            "ultima": (
                time.strftime("%Y-%m-%dT%H:%M:%S", time.localtime(ultima)) if ultima > 0 else None
            ),
            "pdftotext": bool(shutil.which("pdftotext")),
        }

    def _mtime_indice(self) -> float:
        try:
            return os.path.getmtime(self.db_path)
        except OSError:
            return 0.0

    def _progredir(self) -> None:
        cb = self._ao_progredir
        if cb:
            try:
                cb()
            except Exception:
                pass

    def indexar(self, *, segundo_plano: bool = True, ao_progredir: Callable[[], None] | None = None) -> None:
        if ao_progredir is not None:
            self._ao_progredir = ao_progredir
        with self._lock:
            if self._indexando:
                return
            self._indexando = True
        if segundo_plano:
            threading.Thread(target=self._indexar_corpo, daemon=True).start()
            return
        try:
            self._indexar_corpo()
        except Exception:
            self._indexando = False
            raise

    def _completar_vetores_pendentes(self) -> None:
        pendentes: list[tuple[str, str]] = []
        with sqlite3.connect(self.db_path) as con:
            for tid, texto in con.execute("SELECT id, texto FROM trechos"):
                chave = str(tid)
                if chave not in self._vetores:
                    pendentes.append((chave, texto))
        if not pendentes:
            return
        for off in range(0, len(pendentes), _LOTE_EMBED):
            lote = pendentes[off : off + _LOTE_EMBED]
            vecs = self.embed_fn([t[:4000] for _, t in lote])
            if vecs is None:
                return
            for (chave, _), v in zip(lote, vecs):
                self._vetores[chave] = [round(x, 5) for x in v]

    def _indexar_corpo(self) -> None:
        ignorados_nesta = 0
        ultimo_salvar = time.monotonic()
        arquivos_desde_salvar = 0
        try:
            self._garantir_pasta_e_db()
            self._completar_vetores_pendentes()
            self._salvar_vetores()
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
                ignorados_nesta += self._indexar_arquivo(caminho)
                arquivos_desde_salvar += 1
                self._progredir()
                if (
                    arquivos_desde_salvar >= _SALVAR_VETORES_ARQUIVOS
                    or time.monotonic() - ultimo_salvar >= _SALVAR_VETORES_SEGUNDOS
                ):
                    self._salvar_vetores()
                    ultimo_salvar = time.monotonic()
                    arquivos_desde_salvar = 0
            self._salvar_vetores()
            if ignorados_nesta:
                total_ign = self._ler_meta("trechos_ignorados") + ignorados_nesta
                self._gravar_meta("trechos_ignorados", total_ign)
            ids_validos = set()
            with sqlite3.connect(self.db_path) as con:
                for (tid,) in con.execute("SELECT id FROM trechos"):
                    ids_validos.add(str(tid))
            self._vetores = {k: v for k, v in self._vetores.items() if k in ids_validos}
            self._salvar_vetores()
        finally:
            self._indexando = False

    def _indexar_arquivo(self, caminho: str) -> int:
        """Devolve quantos trechos foram descartados por conterem segredo."""
        try:
            st = os.stat(caminho)
        except OSError:
            return 0
        with sqlite3.connect(self.db_path) as con:
            ant = con.execute(
                "SELECT mtime, size FROM arquivos WHERE path=?", (caminho,)
            ).fetchone()
            if ant and ant[0] == st.st_mtime and ant[1] == st.st_size:
                return 0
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
                return 0
            texto_limpo, ign_prep = redacao_documentos.preparar_texto_para_trechos(texto)
            trechos = dividir_trechos(texto_limpo)
            novos_ids = []
            ignorados = ign_prep
            for ordem, pedaco in enumerate(trechos):
                if trecho_tem_segredo(pedaco):
                    ignorados += 1
                    continue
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
        return ignorados

    def _candidatos_por_vetores(
        self, qv: list[float], limite: int, ja: set[int], con: sqlite3.Connection
    ) -> dict[int, dict]:
        if not qv or not self._vetores:
            return {}
        pares: list[tuple[int, list[float]]] = []
        for chave, vec in self._vetores.items():
            try:
                tid = int(chave)
            except ValueError:
                continue
            if tid in ja:
                continue
            pares.append((tid, vec))
        pares.sort(key=lambda x: -x[0])
        pares = pares[:_VARREDURA_VETORES]
        ranqueados = [
            (busca_hibrida.cosseno(qv, v), tid) for tid, v in pares
        ]
        top = heapq.nlargest(limite * 4, ranqueados)
        saida: dict[int, dict] = {}
        for score, tid in top:
            if score <= 0.05:
                continue
            row = con.execute(
                "SELECT texto, path FROM trechos WHERE id=?", (tid,)
            ).fetchone()
            if not row:
                continue
            texto, path = row
            if not _sob_pastas(path, self._bases):
                continue
            saida[tid] = {"arquivo": path, "trecho": texto, "bm25": 0.3, "sem": score}
        return saida

    def buscar(self, consulta: str, limite: int = 8) -> list[dict]:
        consulta = (consulta or "").strip()
        if not consulta:
            return []
        if not os.path.isfile(self.db_path):
            return []
        limite = max(1, min(limite, 30))
        candidatos: dict[int, dict] = {}
        fts_q = busca_hibrida.consulta_fts5(consulta)
        qv = None
        try:
            with sqlite3.connect(self.db_path) as con:
                if fts_q:
                    try:
                        for rowid, texto, path in con.execute(
                            "SELECT t.id, t.texto, t.path FROM trechos_fts f "
                            "JOIN trechos t ON t.id=f.rowid WHERE trechos_fts MATCH ? "
                            "ORDER BY bm25(trechos_fts) LIMIT ?",
                            (fts_q, limite * 8),
                        ):
                            if _sob_pastas(path, self._bases):
                                candidatos[rowid] = {"arquivo": path, "trecho": texto, "bm25": 1.0}
                    except sqlite3.OperationalError:
                        pass
                for rowid, texto, path in con.execute(
                    "SELECT id, texto, path FROM trechos WHERE texto LIKE ? LIMIT ?",
                    (f"%{consulta[:200]}%", limite * 8),
                ):
                    if not _sob_pastas(path, self._bases):
                        continue
                    candidatos.setdefault(rowid, {"arquivo": path, "trecho": texto, "bm25": 0.5})
                emb = self.embed_fn([consulta[-600:]])
                if emb:
                    qv = emb[0]
                if qv:
                    for tid, meta in self._candidatos_por_vetores(
                        qv, limite, set(candidatos), con
                    ).items():
                        candidatos.setdefault(tid, meta)
        except sqlite3.Error:
            return []
        candidatos = {
            k: v for k, v in candidatos.items() if _sob_pastas(v["arquivo"], self._bases)
        }
        ids = list(candidatos)
        textos = [candidatos[i]["trecho"] for i in ids]
        vetores = [self._vetores.get(str(i)) for i in ids]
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
        trechos = [t for t in trechos if _sob_pastas(t.get("arquivo", ""), self._bases)]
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
    *,
    ao_progredir: Callable[[], None] | None = None,
) -> IndiceDocumentos:
    base = os.path.join(data_dir, _DOCS_DIRNAME)
    chave = base + "\0".join(pastas)
    with _INDEX_LOCK:
        idx = _INDEX_POR_DIR.get(chave)
        if idx is not None and not os.path.isfile(idx.db_path):
            del _INDEX_POR_DIR[chave]
            idx = None
        if idx is None:
            idx = IndiceDocumentos(base, pastas, embed_fn, secret_re)
            _INDEX_POR_DIR[chave] = idx
        if ao_progredir is not None:
            idx._ao_progredir = ao_progredir
        return idx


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


def documentos_indexar(
    data_dir: str,
    cfg: dict,
    embed_fn,
    secret_re,
    *,
    ao_progredir: Callable[[], None] | None = None,
) -> dict:
    if not docs_ativo(cfg):
        return {"ok": False, "motivo": "desligado"}
    pastas = docs_pastas_de_cfg(cfg)
    if not pastas:
        return {"ok": False, "motivo": "sem_pastas"}
    idx = obter_indice(data_dir, pastas, embed_fn, secret_re, ao_progredir=ao_progredir)
    idx.indexar(segundo_plano=True, ao_progredir=ao_progredir)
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
    meta_chat: Callable[[], tuple[str, bool]] | None = None,
) -> dict:
    def _meta():
        if meta_chat:
            try:
                return meta_chat()
            except Exception:
                pass
        return "IA local", False

    if not docs_ativo(cfg):
        return {
            "resposta": "Os documentos estão desligados (docs_ativo = false no corretor.conf).",
            "fontes": [],
            "modelo": _meta()[0],
            "nuvem": False,
        }
    if not ia_ligada:
        return {
            "resposta": "A IA está desligada nas configurações.",
            "fontes": [],
            "modelo": _meta()[0],
            "nuvem": False,
        }
    pastas = docs_pastas_de_cfg(cfg)
    if not pastas:
        modelo, _ = _meta()
        return {
            "resposta": "Defina docs_pastas no corretor.conf (pastas separadas por dois pontos).",
            "fontes": [],
            "modelo": modelo,
            "nuvem": False,
        }
    idx = obter_indice(data_dir, pastas, embed_fn, secret_re)
    trechos = idx.buscar(pergunta, 8)
    fontes = [{"arquivo": t["arquivo"], "trecho": t["trecho"], "pagina": t.get("pagina")} for t in trechos]
    modelo, nuvem = _meta()
    if not trechos:
        return {
            "resposta": "Não encontrei isso nos seus documentos.",
            "fontes": [],
            "modelo": modelo,
            "nuvem": nuvem,
        }
    mensagens = idx.montar_prompt(pergunta, trechos)
    try:
        resposta = completar_chat(mensagens)
    except Exception as e:
        return {
            "resposta": f"Não consegui falar com a IA: {e}",
            "fontes": fontes,
            "modelo": modelo,
            "nuvem": nuvem,
        }
    if not (resposta or "").strip():
        resposta = "Não encontrei isso nos seus documentos."
    return {"resposta": resposta.strip(), "fontes": fontes, "modelo": modelo, "nuvem": nuvem}