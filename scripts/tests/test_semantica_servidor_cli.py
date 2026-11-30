#!/usr/bin/env python3
"""Roteamento CLI→servidor, embeddings e indexação incremental."""

import json
import os
import sqlite3
import tempfile
import threading
import time
import unittest
from unittest import mock

from clippit_ia import semantica, vetores_util
from tests.test_correct_status import carregar_correct


class EmbedDocsSemTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.correct = carregar_correct()

    def test_sem_env_falso_nao_usa_embed_falso(self):
        env = os.environ.copy()
        env.pop("CLIPPIT_SEMANTICA_FALSO", None)
        env.pop("CLIPPIT_EMBED_URL", None)
        with mock.patch.dict(os.environ, env, clear=True):
            fn = self.correct._embed_docs_sem()
        self.assertIsNot(fn, vetores_util.embed_falso)
        self.assertIsNone(fn(["x"]))


class RotaCliTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.correct = carregar_correct()

    def test_modo_falso_local(self):
        local = mock.Mock(return_value={"pronto": True, "itens": []})
        with mock.patch.dict(os.environ, {"CLIPPIT_SEMANTICA_FALSO": "1"}):
            out = self.correct._rota_cli("/semantica/historico", {}, {}, local, usar_servidor=True)
        local.assert_called_once()
        self.assertTrue(out["pronto"])

    def test_semantica_vai_servidor_quando_ligado(self):
        local = mock.Mock(return_value={})
        post = mock.Mock(return_value={"pronto": True, "itens": [], "indexados": 1, "total": 1, "indexando": False})
        with mock.patch.object(self.correct, "api_json_post", post):
            out = self.correct._rota_cli("/semantica/historico", {"q": "a"}, {}, local, usar_servidor=True)
        post.assert_called_once()
        local.assert_not_called()
        self.assertTrue(out["pronto"])

    def test_semantica_forca_local_sem_usar_servidor(self):
        post = mock.Mock()
        local = mock.Mock(return_value={"pronto": False, "motivo": "ia_desligada", "itens": []})
        with mock.patch.object(self.correct, "api_json_post", post):
            self.correct._rota_cli("/semantica/historico", {}, {}, local, usar_servidor=False)
        post.assert_not_called()
        local.assert_called_once()

    def test_erro_servidor_formato_historico(self):
        with mock.patch.object(self.correct, "_modo_semantica_falso", return_value=False):
            with mock.patch.object(
                self.correct, "api_json_post", side_effect=RuntimeError("timeout")
            ):
                out = self.correct._rota_cli(
                    "/semantica/historico", {"q": "x"}, {}, mock.Mock(), usar_servidor=True,
                )
        self.assertFalse(out["pronto"])
        self.assertEqual(out["motivo"], "erro")
        self.assertEqual(out["itens"], [])

    def test_erro_servidor_formato_perguntar(self):
        with mock.patch.object(self.correct, "_modo_semantica_falso", return_value=False):
            with mock.patch.object(self.correct, "api_json_post", side_effect=OSError("falhou")):
                out = self.correct._rota_cli(
                    "/documentos/perguntar", {}, {}, mock.Mock(), usar_servidor=True,
                )
        self.assertIn("Não consegui falar com a IA", out["resposta"])
        self.assertEqual(out["fontes"], [])


class IndexacaoIncrementalTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        os.environ["CLIPPIT_SEMANTICA_FALSO"] = "1"
        self.addCleanup(lambda: os.environ.pop("CLIPPIT_SEMANTICA_FALSO", None))
        self.db = os.path.join(self.tmp.name, "history.db")
        self.cache = os.path.join(self.tmp.name, "vetores-historico.json")
        con = sqlite3.connect(self.db)
        con.execute(
            "CREATE TABLE clipboard_history "
            "(id INTEGER PRIMARY KEY, content_type TEXT, content_text TEXT, image_path TEXT, ocr_text TEXT, timestamp TEXT)"
        )
        for i in range(1, 30):
            con.execute(
                "INSERT INTO clipboard_history VALUES (?,?,?,?,?,?)",
                (i, "text", f"item numero {i} sobre topicos variados", "", "", "t"),
            )
        con.commit()
        con.close()

    def test_grava_cache_no_meio_da_indexacao(self):
        continuar = threading.Event()
        lotes = []

        def embed_lento(textos):
            lotes.append(len(textos))
            if len(lotes) > 1:
                continuar.wait(timeout=5)
            return vetores_util.embed_falso(textos)

        idx = semantica.HistoricoSemantico(self.db, self.cache, embed_lento)
        th = threading.Thread(target=lambda: idx.sincronizar(segundo_plano=False))
        th.start()
        deadline = time.time() + 3
        while time.time() < deadline and not os.path.exists(self.cache):
            time.sleep(0.02)
        self.assertTrue(os.path.exists(self.cache))
        with open(self.cache, encoding="utf-8") as f:
            parcial = len(json.load(f))
        self.assertGreater(parcial, 0)
        self.assertLess(parcial, 29)
        continuar.set()
        th.join(timeout=10)
        with open(self.cache, encoding="utf-8") as f:
            self.assertEqual(len(json.load(f)), 29)


class CorridaIndexandoTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        os.environ["CLIPPIT_SEMANTICA_FALSO"] = "1"
        self.addCleanup(lambda: os.environ.pop("CLIPPIT_SEMANTICA_FALSO", None))
        self.db = os.path.join(self.tmp.name, "h.db")
        self.cache = os.path.join(self.tmp.name, "c.json")
        con = sqlite3.connect(self.db)
        con.execute(
            "CREATE TABLE clipboard_history "
            "(id INTEGER PRIMARY KEY, content_type TEXT, content_text TEXT, image_path TEXT, ocr_text TEXT, timestamp TEXT)"
        )
        con.execute("INSERT INTO clipboard_history VALUES (1,'text','abc','','','t')")
        con.commit()
        con.close()

    def test_apenas_uma_thread_indexando(self):
        liberar = threading.Event()
        threads = []
        orig = threading.Thread.start

        def espia(self_th, *a, **kw):
            threads.append(self_th)
            return orig(self_th, *a, **kw)

        def embed_preso(textos):
            # A primeira indexação só termina depois dos três pedidos: sem isso o resultado dependeria
            # da velocidade da máquina (e a thread ainda escreveria na pasta temporária ao apagá-la).
            liberar.wait(timeout=10)
            return vetores_util.embed_falso(textos)

        idx = semantica.HistoricoSemantico(self.db, self.cache, embed_preso)
        try:
            with mock.patch.object(threading.Thread, "start", espia):
                idx.sincronizar(segundo_plano=True)
                idx.sincronizar(segundo_plano=True)
                idx.sincronizar(segundo_plano=True)
            self.assertEqual(len(threads), 1)
        finally:
            liberar.set()
            for th in threads:
                th.join(timeout=10)
        self.assertFalse(idx._indexando, "a indexação deveria ter terminado antes de apagar a pasta temporária")
