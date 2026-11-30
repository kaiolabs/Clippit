#!/usr/bin/env python3
"""Testes do subcomando navegador (perfis falsos, sem encostar em ~/.mozilla)."""

import json
import os
import sqlite3
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parents[1]
BUSCA = SCRIPTS / "clippit-busca"


def _firefox_db(pasta: Path) -> None:
    db = pasta / "places.sqlite"
    con = sqlite3.connect(db)
    try:
        con.executescript(
            """
            CREATE TABLE moz_places (
                id INTEGER PRIMARY KEY, url TEXT, title TEXT,
                visit_count INTEGER DEFAULT 0, hidden INTEGER DEFAULT 0);
            CREATE TABLE moz_bookmarks (
                id INTEGER PRIMARY KEY, type INTEGER, parent INTEGER,
                position INTEGER, title TEXT, fk INTEGER);
            INSERT INTO moz_places VALUES (1, 'https://docs.python.org/', 'Python Docs', 5, 0);
            INSERT INTO moz_places VALUES (2, 'https://secreto.com/?token=abc', 'Secreto', 1, 0);
            INSERT INTO moz_places VALUES (3, 'https://user:senha@host/', 'Auth', 1, 0);
            INSERT INTO moz_places VALUES (4, 'https://exemplo.dev/guias', 'Guias Dev', 2, 0);
            INSERT INTO moz_places VALUES (5, 'https://historico.python.test/', 'Historico Python', 3, 0);
            INSERT INTO moz_bookmarks VALUES (1, 1, 0, 0, 'Python', 1);
            INSERT INTO moz_bookmarks VALUES (2, 1, 0, 1, 'Auth', 3);
            """
        )
        con.commit()
    finally:
        con.close()
    os.chmod(db, 0o644)


def _chromium_perfil(pasta: Path) -> None:
    bm = {
        "roots": {
            "bookmark_bar": {
                "children": [
                    {"type": "url", "name": "Rust Book", "url": "https://doc.rust-lang.org/book/"},
                    {"type": "url", "name": "Token", "url": "https://x.com/#access_token=secret"},
                ]
            }
        }
    }
    with open(pasta / "Bookmarks", "w", encoding="utf-8") as f:
        json.dump(bm, f)
    hist = pasta / "History"
    con = sqlite3.connect(hist)
    try:
        con.executescript(
            """
            CREATE TABLE urls (
                id INTEGER PRIMARY KEY, url TEXT, title TEXT, visit_count INTEGER DEFAULT 0,
                hidden INTEGER DEFAULT 0, last_visit_time INTEGER NOT NULL DEFAULT 0);
            INSERT INTO urls VALUES (1, 'https://gnome.org/', 'GNOME', 1, 0, 1000);
            INSERT INTO urls VALUES (2, 'https://bad/?api_key=x', 'Bad', 1, 0, 900);
            """
        )
        con.commit()
    finally:
        con.close()


class NavegadorBuscaTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.raiz = Path(self.tmp.name) / "home"
        self.raiz.mkdir()
        fx = self.raiz / ".mozilla" / "firefox" / "perfil-teste.default"
        fx.mkdir(parents=True)
        _firefox_db(fx)
        cr = self.raiz / ".config" / "chromium" / "Default"
        cr.mkdir(parents=True)
        _chromium_perfil(cr)
        self.conf = Path(self.tmp.name) / "config" / "clippit"
        self.conf.mkdir(parents=True)
        with open(self.conf / "corretor.conf", "w", encoding="utf-8") as f:
            f.write("navegador_busca = true\nnavegador_historico = true\n")

    def tearDown(self):
        self.tmp.cleanup()

    def _env(self):
        return {
            **os.environ,
            "CLIPPIT_NAVEGADOR_RAIZ": str(self.raiz),
            "XDG_CONFIG_HOME": str(self.conf.parent),
            "HOME": str(self.raiz),
        }

    def test_desligado_por_padrao(self):
        vazio = Path(self.tmp.name) / "config-sem-clippit"
        vazio.mkdir()
        env = {**os.environ, "XDG_CONFIG_HOME": str(vazio), "CLIPPIT_NAVEGADOR_RAIZ": str(self.raiz)}
        r = subprocess.run(
            [sys.executable, str(BUSCA), "navegador", "python"],
            capture_output=True,
            text=True,
            env=env,
            check=False,
        )
        self.assertEqual(json.loads(r.stdout.strip()), [])

    def test_favoritos_e_historico(self):
        r = subprocess.run(
            [sys.executable, str(BUSCA), "navegador", "python", "--limite", "10"],
            capture_output=True,
            text=True,
            env=self._env(),
            check=False,
        )
        self.assertEqual(r.returncode, 0)
        itens = json.loads(r.stdout.strip())
        urls = {x["url"] for x in itens}
        self.assertIn("https://docs.python.org/", urls)
        self.assertIn("https://historico.python.test/", urls)
        self.assertNotIn("https://secreto.com/?token=abc", urls)
        self.assertNotIn("https://user:senha@host/", urls)
        self.assertNotIn("https://x.com/#access_token=secret", urls)
        self.assertNotIn("https://bad/?api_key=x", urls)
        tipos = {x["tipo"] for x in itens}
        self.assertIn("favorito", tipos)
        self.assertIn("historico", tipos)

    def test_url_segura_modulo(self):
        sys.path.insert(0, str(SCRIPTS))
        from clippit_ia import navegador_busca

        self.assertFalse(navegador_busca.url_segura("https://a:b@c/"))
        self.assertFalse(navegador_busca.url_segura("https://x/?access_token=1"))
        self.assertTrue(navegador_busca.url_segura("https://ok.example/path"))


if __name__ == "__main__":
    unittest.main()