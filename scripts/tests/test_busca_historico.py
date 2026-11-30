#!/usr/bin/env -S python3 -I
"""Testes do contrato C6 em scripts/clippit-busca."""

import importlib.util
import json
import os
import sqlite3
import sys
import tempfile
import unittest
from datetime import datetime, timedelta, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def load_busca():
    from importlib.machinery import SourceFileLoader

    path = str(ROOT / "clippit-busca")
    loader = SourceFileLoader("clippit_busca", path)
    spec = importlib.util.spec_from_loader("clippit_busca", loader)
    mod = importlib.util.module_from_spec(spec)
    loader.exec_module(mod)
    return mod


def schema_novo(db_path):
    con = sqlite3.connect(db_path)
    con.executescript(
        """
        CREATE TABLE clipboard_history (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            content_type TEXT NOT NULL,
            content_text TEXT,
            image_path TEXT,
            ocr_text TEXT,
            timestamp TEXT NOT NULL
        );
        CREATE TABLE clipboard_meta (
            entry_id INTEGER PRIMARY KEY,
            source_app_id TEXT,
            source_wm_class TEXT,
            source_title TEXT,
            formats TEXT,
            files TEXT,
            html TEXT
        );
        """
    )
    con.close()


def schema_antigo(db_path):
    con = sqlite3.connect(db_path)
    con.execute(
        """
        CREATE TABLE clipboard_history (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            content_type TEXT NOT NULL,
            content_text TEXT,
            image_path TEXT,
            ocr_text TEXT,
            timestamp TEXT NOT NULL
        )
        """
    )
    con.close()


class TestBuscaHistorico(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.data = self.tmp.name
        self.db = os.path.join(self.data, "history.db")
        os.environ["CLIPPIT_DATA_DIR"] = self.data
        schema_novo(self.db)
        self.busca = load_busca()
        self.busca.DATA = self.data
        self.busca.DB = self.db
        self.busca.FIXADOS = os.path.join(self.data, "fixados.json")
        self.busca.FIXADOS_DIR = os.path.join(self.data, "fixados")
        now = datetime.now(timezone.utc).isoformat()
        con = sqlite3.connect(self.db)
        con.execute(
            "INSERT INTO clipboard_history (content_type, content_text, timestamp) VALUES (?, ?, ?)",
            ("text", "https://example.com", now),
        )
        eid = con.execute("SELECT last_insert_rowid()").fetchone()[0]
        con.execute(
            "INSERT INTO clipboard_meta (entry_id, source_app_id, source_wm_class, formats, files) "
            "VALUES (?, ?, ?, ?, ?)",
            (eid, "org.mozilla.firefox", "firefox", '["text/plain"]', "[]"),
        )
        con.execute(
            "INSERT INTO clipboard_history (content_type, content_text, timestamp) VALUES (?, ?, ?)",
            ("text", "#ff8800", now),
        )
        con.execute(
            "INSERT INTO clipboard_history (content_type, content_text, timestamp) VALUES (?, ?, ?)",
            ("text", "ola\nmundo", now),
        )
        con.execute(
            "INSERT INTO clipboard_history (content_type, content_text, timestamp) VALUES (?, ?, ?)",
            (
                "text",
                "def foo():\n    x = 1\n    return x\n",
                now,
            ),
        )
        con.commit()
        con.close()

    def tearDown(self):
        self.tmp.cleanup()
        os.environ.pop("CLIPPIT_DATA_DIR", None)

    def test_classificacao(self):
        itens = self.busca._historico(limit=20)
        by_text = {i["texto"]: i["formato"] for i in itens}
        self.assertEqual(by_text["https://example.com"], "url")
        self.assertEqual(by_text["#ff8800"], "cor")
        self.assertEqual(by_text["ola\nmundo"], "texto")
        codigo = next(i for i in itens if i.get("formato") == "codigo")
        self.assertIn("def foo", codigo["texto"])

    def test_falso_positivo_codigo(self):
        self.assertEqual(self.busca.classificar_formato("text", "Apenas uma linha com ;"), "texto")

    def test_flags_e_origem(self):
        itens = self.busca.historico("--colecao", "links", limit=10) if False else self.busca.historico("", 10)
        link = next(i for i in itens if i.get("formato") == "url")
        self.assertIn("origem", link)
        self.assertEqual(link["origem"].get("app_id"), "org.mozilla.firefox")

    def test_parse_historico_argv(self):
        q, col, app, lim = self.busca.parse_historico_argv(
            ["foo", "--colecao=links", "--app=org.mozilla.firefox", "--limite", "5"]
        )
        self.assertEqual(q, "foo")
        self.assertEqual(col, "links")
        self.assertEqual(app, "org.mozilla.firefox")
        self.assertEqual(lim, 5)
        q2, _, _, lim2 = self.busca.parse_historico_argv(["--limite=3", "bar"])
        self.assertEqual(q2, "bar")
        self.assertEqual(lim2, 3)

    def test_colecoes(self):
        cols = self.busca.colecoes()
        ids = {c["id"] for c in cols}
        self.assertIn("links", ids)
        self.assertIn("hoje", ids)

    def test_banco_sem_meta(self):
        db2 = os.path.join(self.tmp.name, "old.db")
        schema_antigo(db2)
        now = datetime.now(timezone.utc).isoformat()
        con = sqlite3.connect(db2)
        con.execute(
            "INSERT INTO clipboard_history (content_type, content_text, timestamp) VALUES (?, ?, ?)",
            ("text", "user@example.com", now),
        )
        con.commit()
        con.close()
        old_data = os.path.join(self.tmp.name, "olddata")
        os.makedirs(old_data)
        os.replace(db2, os.path.join(old_data, "history.db"))
        self.busca.DATA = old_data
        self.busca.DB = os.path.join(old_data, "history.db")
        itens = self.busca._historico(limit=5)
        self.assertEqual(itens[0]["formato"], "email")
        self.assertNotIn("origem", itens[0])

    def test_fixar_guarda_metadados(self):
        with sqlite3.connect(self.db) as c:
            eid = c.execute("SELECT id FROM clipboard_history LIMIT 1").fetchone()[0]
        self.assertTrue(self.busca.fixar(eid))
        pins = self.busca._pins()
        self.assertIn("formato", pins[0])
        self.assertIn("origem", pins[0])


if __name__ == "__main__":
    unittest.main()