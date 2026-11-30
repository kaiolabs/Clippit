#!/usr/bin/env -S python3 -I
"""Testes do contrato C6 em scripts/clippit-busca."""

import importlib.util
import json
import os
import sqlite3
import sys
import tempfile
import time
import unittest
from datetime import datetime, timedelta, timezone
from pathlib import Path
from unittest import mock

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
        # `patch.dict` devolve o ambiente como estava, inclusive variáveis que um teste definir depois
        # (CLIPPIT_APRENDIZADO), sem apagar uma CLIPPIT_DATA_DIR que já existisse fora do teste.
        patcher = mock.patch.dict(os.environ, {"CLIPPIT_DATA_DIR": self.data})
        patcher.start()
        self.addCleanup(patcher.stop)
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
        self.busca._nome_app.cache_clear()
        self.busca._desktop_name.cache_clear()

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
        itens = self.busca.historico("", 10)
        link = next(i for i in itens if i.get("formato") == "url")
        self.assertIn("origem", link)
        self.assertEqual(link["origem"].get("app_id"), "org.mozilla.firefox")

    def test_parse_historico_argv(self):
        q, col, app, lim, ids = self.busca.parse_historico_argv(
            ["foo", "--colecao=links", "--app=org.mozilla.firefox", "--limite", "5"]
        )
        self.assertEqual(q, "foo")
        self.assertEqual(col, "links")
        self.assertEqual(app, "org.mozilla.firefox")
        self.assertEqual(lim, 5)
        self.assertIsNone(ids)
        q2, _, _, lim2, ids2 = self.busca.parse_historico_argv(["--limite=3", "bar", "--ids", "1,2"])
        self.assertEqual(q2, "bar")
        self.assertEqual(lim2, 3)
        self.assertEqual(ids2, "1,2")

    def test_parse_historico_argv_dois_hifens_encerram_as_opcoes(self):
        # Depois de "--" tudo é texto da busca: nada de virar opção por acidente.
        q, col, app, lim, ids = self.busca.parse_historico_argv(
            ["--limite", "5", "--app", "a.b", "--", "-foo", "--ids=1,2", "--colecao=links"]
        )
        self.assertEqual(q, "-foo --ids=1,2 --colecao=links")
        self.assertIsNone(col)
        self.assertEqual(app, "a.b")
        self.assertEqual(lim, 5)
        self.assertIsNone(ids)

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

    def test_fixar_item_com_fonte_nao_quebra_historico(self):
        # "origem" é a fonte da cópia (dict); o id da entrada original fica em "origem_id".
        with sqlite3.connect(self.db) as c:
            eid = c.execute(
                "SELECT id FROM clipboard_history WHERE content_text = 'https://example.com'"
            ).fetchone()[0]
        self.assertTrue(self.busca.fixar(eid))
        pins = self.busca._pins()
        self.assertEqual(pins[0]["origem_id"], eid)
        self.assertEqual(pins[0]["origem"]["app_id"], "org.mozilla.firefox")
        itens = self.busca.historico("", 20)
        textos = [i["texto"] for i in itens]
        self.assertEqual(textos.count("https://example.com"), 1, "o original não pode aparecer junto com o fixado")
        self.assertTrue(itens[0]["fixado"])
        self.assertEqual(itens[0]["origem"]["app_id"], "org.mozilla.firefox")
        links = self.busca.historico("", 20, "links")
        self.assertEqual([i["texto"] for i in links].count("https://example.com"), 1)
        self.assertEqual(self.busca.historico("", 20, None, "org.mozilla.firefox")[0]["texto"], "https://example.com")

    def test_fixar_de_novo_substitui_o_fixado_da_mesma_entrada(self):
        with sqlite3.connect(self.db) as c:
            eid = c.execute("SELECT id FROM clipboard_history LIMIT 1").fetchone()[0]
        self.assertTrue(self.busca.fixar(eid))
        time.sleep(0.005)
        self.assertTrue(self.busca.fixar(eid))
        self.assertEqual(len(self.busca._pins()), 1)

    def test_fixados_antigos_com_origem_numerica(self):
        with sqlite3.connect(self.db) as c:
            eid = c.execute(
                "SELECT id FROM clipboard_history WHERE content_text = 'https://example.com'"
            ).fetchone()[0]
        with open(self.busca.FIXADOS, "w", encoding="utf-8") as f:
            json.dump(
                [
                    {
                        "id": "p1",
                        "origem": eid,
                        "tipo": "text",
                        "texto": "https://example.com",
                        "ocr": "",
                        "imagem": "",
                        "quando": "2026-01-01T00:00:00+00:00",
                    },
                    "lixo",
                ],
                f,
            )
        pins = self.busca._pins()
        self.assertEqual(len(pins), 1)
        self.assertEqual(pins[0]["origem_id"], eid)
        self.assertNotIn("origem", pins[0])
        textos = [i["texto"] for i in self.busca.historico("", 20)]
        self.assertEqual(textos.count("https://example.com"), 1)

    def test_parse_quando_frac_longa(self):
        ts = "2026-11-30T05:23:43.172799228+00:00"
        d = self.busca._parse_quando(ts)
        self.assertIsNotNone(d)
        self.assertEqual(d.microsecond, 172799)

    def test_hoje_fuso_local(self):
        try:
            import time as time_mod

            time_mod.tzset()
        except AttributeError:
            self.skipTest("time.tzset indisponível")
        with mock.patch.dict(os.environ, {"TZ": "America/Sao_Paulo"}):
            try:
                time.tzset()
            except AttributeError:
                self.skipTest("time.tzset indisponível")
            agora_local = datetime(2026, 11, 30, 10, 0, tzinfo=timezone(timedelta(hours=-3)))
            ontem_utc = datetime(2026, 11, 30, 2, 0, tzinfo=timezone.utc)
            hoje_local_tar = datetime(2026, 11, 30, 23, 30, tzinfo=timezone(timedelta(hours=-3)))
            with sqlite3.connect(self.db) as c:
                c.execute(
                    "INSERT INTO clipboard_history (content_type, content_text, timestamp) VALUES (?,?,?)",
                    ("text", "item-02utc", ontem_utc.isoformat()),
                )
                c.execute(
                    "INSERT INTO clipboard_history (content_type, content_text, timestamp) VALUES (?,?,?)",
                    ("text", "item-2330loc", hoje_local_tar.isoformat()),
                )
            with mock.patch.object(self.busca, "_agora_local", return_value=agora_local):
                itens = self.busca.historico("", 60, "hoje")
                textos = {i["texto"] for i in itens}
            self.assertNotIn("item-02utc", textos)
            self.assertIn("item-2330loc", textos)

    def test_colecao_cores_5000(self):
        con = sqlite3.connect(self.db)
        base = datetime(2020, 1, 1, tzinfo=timezone.utc)
        for i in range(5000):
            ts = (base + timedelta(seconds=i)).isoformat()
            con.execute(
                "INSERT INTO clipboard_history (content_type, content_text, timestamp) VALUES (?,?,?)",
                ("text", f"ruido-{i}", ts),
            )
        for i in range(30):
            ts = (base + timedelta(seconds=i)).isoformat()
            con.execute(
                "INSERT INTO clipboard_history (content_type, content_text, timestamp) VALUES (?,?,?)",
                ("text", "#aabbcc", ts),
            )
        con.commit()
        con.close()
        t0 = time.perf_counter()
        itens = self.busca.historico("", 25, "cores")
        dt = (time.perf_counter() - t0) * 1000
        self.assertEqual(len(itens), 25)
        self.assertTrue(all(i["formato"] == "cor" for i in itens))
        self.assertLess(dt, 400, f"colecao cores levou {dt:.0f} ms")

    def test_colecoes_5000_tempo(self):
        con = sqlite3.connect(self.db)
        base = datetime(2020, 1, 1, tzinfo=timezone.utc)
        for i in range(5000):
            ts = (base + timedelta(seconds=i)).isoformat()
            con.execute(
                "INSERT INTO clipboard_history (content_type, content_text, timestamp) VALUES (?,?,?)",
                ("text", f"x-{i}", ts),
            )
        con.commit()
        con.close()
        t0 = time.perf_counter()
        self.busca.colecoes()
        dt = (time.perf_counter() - t0) * 1000
        self.assertLess(dt, 800)

    def test_historico_ids(self):
        with sqlite3.connect(self.db) as c:
            ids = [r[0] for r in c.execute("SELECT id FROM clipboard_history ORDER BY id").fetchall()]
        ordem = f"{ids[2]},{ids[0]}"
        itens = self.busca.historico("", 60, ids=ordem)
        self.assertEqual([i["id"] for i in itens], [ids[2], ids[0]])

    def test_texto_comando(self):
        with sqlite3.connect(self.db) as c:
            eid = c.execute("SELECT id FROM clipboard_history WHERE content_text LIKE 'ola%'").fetchone()[0]
        t = self.busca.texto_item(eid)
        self.assertEqual(t["texto"], "ola\nmundo")
        self.assertEqual(self.busca.texto_item(99999), {"texto": ""})

    def test_wl_copy_arquivos_uma_chamada(self):
        with mock.patch.object(self.busca.subprocess, "Popen") as pop:
            pop.return_value.communicate.return_value = (b"", None)
            self.busca._wl_copy_files(["/etc/hostname"])
            self.assertEqual(pop.call_count, 1)
            args = pop.call_args[0][0]
            self.assertEqual(args, ["wl-copy", "--type", "text/uri-list"])

    def test_save_pins_permissoes(self):
        self.busca._save_pins([])
        st = os.stat(self.busca.FIXADOS)
        self.assertEqual(oct(st.st_mode & 0o777), oct(0o600))
        st_d = os.stat(self.busca.DATA)
        self.assertEqual(oct(st_d.st_mode & 0o777), oct(0o700))

    def test_apagar_remove_vetor_do_cache(self):
        aprend = os.path.join(self.data, "aprendizado")
        os.makedirs(aprend, exist_ok=True)
        os.environ["CLIPPIT_APRENDIZADO"] = aprend
        cache = os.path.join(aprend, "vetores-historico.json")
        now = datetime.now(timezone.utc).isoformat()
        con = sqlite3.connect(self.db)
        con.execute("DELETE FROM clipboard_history")
        con.execute("DELETE FROM clipboard_meta")
        for i in range(1, 6):
            con.execute(
                "INSERT INTO clipboard_history (id, content_type, content_text, timestamp) VALUES (?, 'text', ?, ?)",
                (i, f"conteudo {i}", now),
            )
        con.commit()
        con.close()
        with open(cache, "w", encoding="utf-8") as f:
            json.dump({str(i): {"h": f"h{i}", "v": [0.1 * i]} for i in range(1, 6)}, f)
        os.chmod(cache, 0o600)
        self.assertTrue(self.busca.apagar(3))
        with open(cache, encoding="utf-8") as f:
            restante = json.load(f)
        self.assertNotIn("3", restante)
        for i in (1, 2, 4, 5):
            self.assertIn(str(i), restante)
        self.assertEqual(oct(os.stat(cache).st_mode & 0o777), oct(0o600))


if __name__ == "__main__":
    unittest.main()