#!/usr/bin/env python3
"""Testes do subcomando navegador (perfis falsos, sem encostar em ~/.mozilla)."""

import json
import os
import sqlite3
import stat
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parents[1]
BUSCA = SCRIPTS / "clippit-busca"


def _ambiente_base():
    """Ambiente mínimo do processo filho: nada do usuário (HOME, XDG_*, CLIPPIT_*) vaza para o teste."""
    return {"PATH": os.environ.get("PATH", "/usr/bin:/bin"), "LANG": "C.UTF-8"}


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
            INSERT INTO moz_places VALUES (6, 'javascript:alert(1)', 'Bookmarklet perigoso', 1, 0);
            INSERT INTO moz_places VALUES (7, 'file:///etc/hostname', 'Arquivo local perigoso', 1, 0);
            INSERT INTO moz_bookmarks VALUES (1, 1, 0, 0, 'Python', 1);
            INSERT INTO moz_bookmarks VALUES (2, 1, 0, 1, 'Auth', 3);
            INSERT INTO moz_bookmarks VALUES (3, 1, 0, 2, 'Bookmarklet perigoso', 6);
            INSERT INTO moz_bookmarks VALUES (4, 1, 0, 3, 'Arquivo local perigoso', 7);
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
            **_ambiente_base(),
            "CLIPPIT_NAVEGADOR_RAIZ": str(self.raiz),
            "XDG_CONFIG_HOME": str(self.conf.parent),
            "HOME": str(self.raiz),
        }

    def test_desligado_por_padrao(self):
        vazio = Path(self.tmp.name) / "config-sem-clippit"
        vazio.mkdir()
        env = {**_ambiente_base(), "XDG_CONFIG_HOME": str(vazio), "CLIPPIT_NAVEGADOR_RAIZ": str(self.raiz),
               "HOME": self.tmp.name}
        r = subprocess.run(
            [sys.executable, str(BUSCA), "navegador", "python"],
            capture_output=True,
            text=True,
            env=env,
            check=False,
            timeout=30,
        )
        self.assertEqual(json.loads(r.stdout.strip()), [])

    def test_favoritos_e_historico(self):
        r = subprocess.run(
            [sys.executable, str(BUSCA), "navegador", "python", "--limite", "10"],
            capture_output=True,
            text=True,
            env=self._env(),
            check=False,
            timeout=30,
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


class SoPaginasWebTest(unittest.TestCase):
    """O lançador abre o resultado com o programa padrão do sistema: só http e https passam."""

    def test_esquemas_que_nao_sao_web_sao_descartados(self):
        sys.path.insert(0, str(SCRIPTS))
        from clippit_ia.navegador_busca import url_segura

        for ruim in ("javascript:alert(document.cookie)", "file:///etc/passwd", "chrome://settings", "about:blank",
                     "data:text/html,<b>x</b>", "ftp://exemplo.org/arquivo", "view-source:https://exemplo.org/",
                     "https:///sem-dominio"):
            self.assertFalse(url_segura(ruim), ruim)
        self.assertTrue(url_segura("HTTP://EXEMPLO.ORG/ok"))
        self.assertTrue(url_segura("http://localhost:8080/"))

    def test_favorito_perigoso_nao_aparece_na_busca(self):
        with tempfile.TemporaryDirectory() as tmp:
            fx = Path(tmp) / ".mozilla" / "firefox" / "perfil.default"
            fx.mkdir(parents=True)
            _firefox_db(fx)
            env = {**_ambiente_base(), "CLIPPIT_NAVEGADOR_RAIZ": tmp, "XDG_RUNTIME_DIR": tmp, "HOME": tmp}
            conf = Path(tmp) / "config" / "clippit"
            conf.mkdir(parents=True)
            (conf / "corretor.conf").write_text("navegador_busca = true\n", encoding="utf-8")
            env["XDG_CONFIG_HOME"] = str(conf.parent)
            r = subprocess.run([sys.executable, str(BUSCA), "navegador", "perigoso"],
                               capture_output=True, text=True, env=env, check=False, timeout=30)
            self.assertEqual(r.returncode, 0, r.stderr)
            self.assertEqual(json.loads(r.stdout.strip()), [])


class CopiaTemporariaTest(unittest.TestCase):
    """O banco do navegador é copiado para ler (ele fica trancado): a cópia é privada e some no fim."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.raiz = Path(self.tmp.name) / "home"
        fx = self.raiz / ".mozilla" / "firefox" / "perfil.default"
        fx.mkdir(parents=True)
        _firefox_db(fx)  # deixa o original com modo 0644 de propósito
        self.runtime = Path(self.tmp.name) / "run"
        self.runtime.mkdir(mode=0o700)
        sys.path.insert(0, str(SCRIPTS))

    def test_copia_fica_em_pasta_privada_e_nao_sobra_nada(self):
        import shutil
        from unittest import mock

        from clippit_ia import navegador_busca

        pastas = []
        orig = shutil.copyfile

        def espia(origem, destino, *a, **kw):
            pastas.append(stat.S_IMODE(Path(destino).parent.stat().st_mode))
            return orig(origem, destino, *a, **kw)

        env = {"CLIPPIT_NAVEGADOR_RAIZ": str(self.raiz), "XDG_RUNTIME_DIR": str(self.runtime)}
        with mock.patch.dict(os.environ, env), mock.patch("shutil.copyfile", espia):
            itens = navegador_busca.buscar("python", historico=True)
        self.assertTrue(itens, "a busca deveria achar o favorito de teste")
        self.assertTrue(pastas, "o banco deveria ter sido copiado")
        self.assertTrue(all(m == 0o700 for m in pastas), "a pasta da cópia precisa ser só da pessoa")
        sobras = [p for p in self.runtime.rglob("*") if p.name != "clippit-corretor"]
        self.assertEqual(sobras, [], "nenhuma cópia pode sobrar depois da consulta")

    def test_limite_invalido_nao_derruba_a_busca(self):
        env = {**_ambiente_base(), "CLIPPIT_NAVEGADOR_RAIZ": str(self.raiz), "XDG_RUNTIME_DIR": str(self.runtime),
               "HOME": str(self.raiz)}
        conf = Path(self.tmp.name) / "config" / "clippit"
        conf.mkdir(parents=True)
        (conf / "corretor.conf").write_text("navegador_busca = true\n", encoding="utf-8")
        env["XDG_CONFIG_HOME"] = str(conf.parent)
        r = subprocess.run(
            [sys.executable, str(BUSCA), "navegador", "python", "--limite", "abc"],
            capture_output=True, text=True, env=env, check=False, timeout=30,
        )
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertTrue(json.loads(r.stdout.strip()))


if __name__ == "__main__":
    unittest.main()