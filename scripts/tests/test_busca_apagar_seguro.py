#!/usr/bin/env -S python3 -I
"""Prova que apagar remove bytes do SQLite e do WAL com o daemon simulado aberto."""

import os
import sqlite3
import tempfile
import unittest
from datetime import datetime, timezone
from unittest import mock

from tests.test_busca_historico import load_busca

# Origem: crates/clippit-core/src/storage.rs (tabela, FTS5 e triggers ~linhas 34–147)
DDL_HISTORICO_DAEMON = """
CREATE TABLE clipboard_history (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    content_type TEXT NOT NULL,
    content_text TEXT,
    content_data BLOB,
    image_path TEXT,
    thumbnail_data BLOB,
    timestamp TEXT NOT NULL,
    image_width INTEGER,
    image_height INTEGER,
    ocr_text TEXT
);
CREATE INDEX IF NOT EXISTS idx_timestamp ON clipboard_history(timestamp DESC);
CREATE VIRTUAL TABLE IF NOT EXISTS clipboard_history_fts
    USING fts5(content_text, ocr_text);
CREATE TRIGGER IF NOT EXISTS clipboard_history_ai
    AFTER INSERT ON clipboard_history BEGIN
        INSERT INTO clipboard_history_fts(rowid, content_text, ocr_text)
        VALUES (new.id, COALESCE(new.content_text, ''), COALESCE(new.ocr_text, ''));
    END;
CREATE TRIGGER IF NOT EXISTS clipboard_history_au
    AFTER UPDATE ON clipboard_history BEGIN
        DELETE FROM clipboard_history_fts WHERE rowid = old.id;
        INSERT INTO clipboard_history_fts(rowid, content_text, ocr_text)
        VALUES (new.id, COALESCE(new.content_text, ''), COALESCE(new.ocr_text, ''));
    END;
CREATE TRIGGER IF NOT EXISTS clipboard_history_ad
    AFTER DELETE ON clipboard_history BEGIN
        DELETE FROM clipboard_history_fts WHERE rowid = old.id;
    END;
"""

TS = "2026-01-01T00:00:00+00:00"


def contar_restos(caminho_db: str, marcador: str) -> dict[str, tuple[int, int]]:
    alto = marcador.encode("utf-8")
    baixo = marcador.lower().encode("utf-8")
    saida: dict[str, tuple[int, int]] = {}
    for sufixo in ("", "-wal"):
        arq = caminho_db + sufixo
        if not os.path.exists(arq):
            continue
        with open(arq, "rb") as f:
            dados = f.read()
        chave = ".db" if not sufixo else sufixo
        saida[chave] = (dados.count(alto), dados.count(baixo))
    return saida


def limpo(restos: dict[str, tuple[int, int]]) -> bool:
    return all(par == (0, 0) for par in restos.values())


def marcador_tempo() -> str:
    return "MARC" + "K" * 36


class CenarioApagar:
    """Banco com conexão do 'daemon' aberta em WAL e centenas de linhas no índice."""

    def __init__(
        self,
        nenche: int = 300,
        texto_marcador: str | None = None,
        checkpoint_inicial: bool = True,
    ):
        self.tmp = tempfile.TemporaryDirectory()
        self.data = self.tmp.name
        self.db = os.path.join(self.data, "history.db")
        self.marcador = texto_marcador or marcador_tempo()
        self.daemon = sqlite3.connect(self.db, timeout=5)
        self.daemon.execute("PRAGMA journal_mode=WAL")
        self.daemon.executescript(DDL_HISTORICO_DAEMON)
        enchimento = "palavra de enchimento comum para segmentar o indice fts " * 6
        for i in range(nenche):
            self.daemon.execute(
                "INSERT INTO clipboard_history (content_type, content_text, timestamp) VALUES (?, ?, ?)",
                ("text", f"{enchimento} numero {i}", TS),
            )
        self.daemon.execute(
            "INSERT INTO clipboard_history (content_type, content_text, timestamp) VALUES (?, ?, ?)",
            ("text", self.marcador, TS),
        )
        self.eid = self.daemon.execute(
            "SELECT id FROM clipboard_history WHERE content_text = ?", (self.marcador,)
        ).fetchone()[0]
        self.daemon.commit()
        if checkpoint_inicial:
            self.daemon.execute("PRAGMA wal_checkpoint(TRUNCATE)")

    def restos(self) -> dict[str, tuple[int, int]]:
        return contar_restos(self.db, self.marcador)

    def fechar_daemon(self) -> None:
        self.daemon.close()

    def encerrar(self) -> None:
        try:
            self.daemon.close()
        except Exception:
            pass
        self.tmp.cleanup()


def apagar_passos(
    db_path: str,
    eid: int,
    *,
    secure_delete: bool = True,
    fts_secure_delete: bool = True,
    faz_delete: bool = True,
    checkpoint: bool = True,
    rebuild_sem_fts: bool = True,
) -> None:
    """Réplica mínima dos passos de `clippit-busca.apagar` (para mutações no teste)."""
    with sqlite3.connect(db_path, timeout=5, isolation_level=None) as c:
        if secure_delete:
            c.execute("PRAGMA secure_delete=ON")
        fts_ok = False
        if fts_secure_delete:
            try:
                c.execute(
                    "INSERT INTO clipboard_history_fts(clipboard_history_fts, rank) "
                    "VALUES('secure-delete', 1)"
                )
                fts_ok = True
            except sqlite3.OperationalError:
                fts_ok = False
        if faz_delete:
            c.execute("DELETE FROM clipboard_history WHERE id = ?", (eid,))
        if not fts_ok and rebuild_sem_fts:
            try:
                c.execute("INSERT INTO clipboard_history_fts(clipboard_history_fts) VALUES('rebuild')")
            except sqlite3.OperationalError:
                pass
        if checkpoint:
            c.execute("PRAGMA wal_checkpoint(TRUNCATE)")


class TestApagarSeguro(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.data = self._tmp.name
        os.environ["CLIPPIT_DATA_DIR"] = self.data
        self.db = os.path.join(self.data, "history.db")
        self.busca = load_busca()
        self.busca.DATA = self.data
        self.busca.DB = self.db
        self.busca.FIXADOS = os.path.join(self.data, "fixados.json")
        self.busca.FIXADOS_DIR = os.path.join(self.data, "fixados")

    def tearDown(self):
        self._tmp.cleanup()
        os.environ.pop("CLIPPIT_DATA_DIR", None)

    def test_apagar_seguro_com_daemon_aberto(self):
        cenario = CenarioApagar()
        try:
            self.busca.DB = cenario.db
            self.assertGreater(cenario.restos().get(".db", (0, 0))[0], 0)
            self.assertTrue(self.busca.apagar(cenario.eid))
            self.assertTrue(limpo(cenario.restos()))
        finally:
            cenario.encerrar()

    def test_controle_delete_simples_deixa_marcador(self):
        cenario = CenarioApagar()
        try:
            with sqlite3.connect(cenario.db, timeout=5) as c:
                c.execute("DELETE FROM clipboard_history WHERE id = ?", (cenario.eid,))
                c.commit()
            restos = cenario.restos()
            self.assertFalse(limpo(restos))
            self.assertGreater(sum(par[0] + par[1] for par in restos.values()), 0)
        finally:
            cenario.encerrar()

    def test_plano_b_rebuild_sem_secure_delete_fts(self):
        cenario = CenarioApagar()
        try:
            apagar_passos(
                cenario.db,
                cenario.eid,
                fts_secure_delete=False,
                rebuild_sem_fts=True,
            )
            self.assertTrue(limpo(cenario.restos()))
        finally:
            cenario.encerrar()

    def test_texto_grande_overflow_some(self):
        grande = "G" * (21 * 1024)
        cenario = CenarioApagar(texto_marcador=grande, nenche=50)
        try:
            self.busca.DB = cenario.db
            self.assertTrue(self.busca.apagar(cenario.eid))
            self.assertTrue(limpo(cenario.restos()))
        finally:
            cenario.encerrar()

    def test_sem_fts_secure_delete_nem_rebuild_reprova(self):
        cenario = CenarioApagar()
        try:
            apagar_passos(
                cenario.db,
                cenario.eid,
                fts_secure_delete=False,
                rebuild_sem_fts=False,
            )
            self.assertFalse(limpo(cenario.restos()))
        finally:
            cenario.encerrar()

    def test_mutacao_sem_pragma_secure_delete_nem_fts(self):
        cenario = CenarioApagar()
        try:
            apagar_passos(
                cenario.db,
                cenario.eid,
                secure_delete=False,
                fts_secure_delete=False,
                rebuild_sem_fts=False,
            )
            self.assertFalse(limpo(cenario.restos()))
        finally:
            cenario.encerrar()

    def test_controle_secure_delete_sem_fts_deixa_minusculas(self):
        """Só PRAGMA + checkpoint: cópia some, termo minúsculo do FTS fica (evidência exp2)."""
        cenario = CenarioApagar()
        try:
            apagar_passos(
                cenario.db,
                cenario.eid,
                fts_secure_delete=False,
                rebuild_sem_fts=False,
            )
            restos = cenario.restos().get(".db", (0, 0))
            self.assertEqual(restos[0], 0)
            self.assertGreater(restos[1], 0)
        finally:
            cenario.encerrar()

    def test_mutacao_sem_fts_secure_delete(self):
        cenario = CenarioApagar()
        try:
            apagar_passos(
                cenario.db,
                cenario.eid,
                fts_secure_delete=False,
                rebuild_sem_fts=False,
            )
            self.assertFalse(limpo(cenario.restos()))
        finally:
            cenario.encerrar()

    def test_mutacao_sem_checkpoint(self):
        cenario = CenarioApagar(checkpoint_inicial=False)
        try:
            apagar_passos(cenario.db, cenario.eid, checkpoint=False)
            restos = cenario.restos()
            wal = restos.get("-wal", (0, 0))
            self.assertGreater(wal[0] + wal[1], 0, "esperado marcador no -wal sem checkpoint")
        finally:
            cenario.encerrar()

    def test_fixado_reescrito_sem_texto(self):
        self.busca.DB = os.path.join(self.data, "history.db")
        schema_path = self.busca.DB
        cenario = CenarioApagar(nenche=0)
        cenario.encerrar()
        with sqlite3.connect(schema_path) as con:
            con.executescript(DDL_HISTORICO_DAEMON)
            con.execute(
                "INSERT INTO clipboard_history (content_type, content_text, timestamp) VALUES (?, ?, ?)",
                ("text", "outro", datetime.now(timezone.utc).isoformat()),
            )
            eid = con.execute("SELECT last_insert_rowid()").fetchone()[0]
            con.commit()
        self.busca.DB = schema_path
        self.busca.fixar(eid)
        pin = marcador_tempo()
        pins = self.busca._pins()
        pid = pins[0]["id"]
        pins[0]["texto"] = pin
        self.busca._save_pins(pins)
        fix_path = self.busca.FIXADOS
        with open(fix_path, "rb") as f:
            self.assertIn(pin.encode(), f.read())
        self.busca.desafixar(pid)
        if os.path.exists(fix_path):
            with open(fix_path, "rb") as f:
                self.assertNotIn(pin.encode(), f.read())

    def test_plano_b_via_modulo_busca(self):
        cenario = CenarioApagar()
        try:
            self.busca.DB = cenario.db
            with mock.patch.object(self.busca, "_fts_secure_delete", return_value=False):
                self.assertTrue(self.busca.apagar(cenario.eid))
            self.assertTrue(limpo(cenario.restos()))
        finally:
            cenario.encerrar()