#!/usr/bin/env python3
"""Testes da busca semântica no histórico."""

import json
import os
import sqlite3
import tempfile
import unittest
from unittest import mock

from clippit_ia import busca_hibrida, semantica, vetores_util


class BuscaHibridaTest(unittest.TestCase):
    def test_bm25_acha_termos_raros(self):
        docs = ["receita de bolo de cenoura", "link do github", "senha do wifi"]
        scores = busca_hibrida.bm25_scores("bolo cenoura", docs)
        self.assertGreater(scores[0], scores[1])

    def test_ranking_mistura_vetor(self):
        textos = ["aaa xyz", "receita bolo chocolate"]
        vecs = vetores_util.embed_falso(textos)
        qv = vetores_util.embed_falso(["bolo"])[0]
        r = busca_hibrida.ranking_hibrido("bolo", textos, vecs, qv)
        self.assertTrue(r)


class HistoricoSemanticoTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        os.environ["CLIPPIT_SEMANTICA_FALSO"] = "1"
        self.addCleanup(lambda: os.environ.pop("CLIPPIT_SEMANTICA_FALSO", None))
        data = self.tmp.name
        self.db = os.path.join(data, "history.db")
        con = sqlite3.connect(self.db)
        con.execute(
            "CREATE TABLE clipboard_history "
            "(id INTEGER PRIMARY KEY, content_type TEXT, content_text TEXT, image_path TEXT, ocr_text TEXT, timestamp TEXT)"
        )
        con.execute(
            "INSERT INTO clipboard_history VALUES (1,'text','https://receita-bolo.example','','','t')"
        )
        con.execute(
            "INSERT INTO clipboard_history VALUES (2,'text','outra coisa','','texto de ocr bolo','t')"
        )
        con.commit()
        con.close()
        self.cache = os.path.join(data, "vetores-historico.json")

    def test_indexacao_e_busca(self):
        idx = semantica.HistoricoSemantico(self.db, self.cache, vetores_util.embed_falso)
        idx.sincronizar(segundo_plano=False)
        itens = idx.buscar("bolo", 5)
        self.assertTrue(any(i["id"] in (1, 2) for i in itens))

    def test_remove_apagados(self):
        idx = semantica.HistoricoSemantico(self.db, self.cache, vetores_util.embed_falso)
        idx.sincronizar(segundo_plano=False)
        con = sqlite3.connect(self.db)
        con.execute("DELETE FROM clipboard_history WHERE id=1")
        con.commit()
        con.close()
        idx.sincronizar(segundo_plano=False)
        self.assertNotIn(1, idx._itens)


class RotaSemanticaTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        from tests.test_correct_status import carregar_correct

        cls.correct = carregar_correct()

    def test_ia_desligada(self):
        cfg = {"ia": "false"}
        with mock.patch.object(self.correct, "ai_on", return_value=False):
            out = self.correct.rota_semantica_historico({"q": "x"}, cfg)
        self.assertFalse(out["pronto"])
        self.assertEqual(out["motivo"], "ia_desligada")