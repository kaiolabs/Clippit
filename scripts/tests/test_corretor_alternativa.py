"""Corretor com provedor CLI lento: cai para o dicionário e escreve o aviso."""

from __future__ import annotations

import json
import os
import tempfile
import unittest
from unittest import mock

from clippit_ia import erros

from tests.test_clippit_correct import FRASE
from tests.test_correct_status import carregar_correct


class CorretorAlternativaTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.correct = carregar_correct()

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.aviso = os.path.join(self.tmp.name, "corretor-aviso")
        self.patches = [
            mock.patch.object(self.correct, "RUN_DIR", self.tmp.name),
            mock.patch.object(self.correct, "CORRETOR_AVISO", self.aviso),
            mock.patch.object(self.correct, "ai_on", lambda *a, **k: True),
            mock.patch.object(self.correct, "misspelled", lambda words, cfg=None: [w for w in words if "gnete" in w]),
            mock.patch.object(self.correct, "guard", lambda orig, corr: corr),
        ]
        for p in self.patches:
            p.start()
            self.addCleanup(p.stop)

    def test_cli_lenta_corrige_sem_erro_e_escreve_aviso(self):
        erro = erros.ProvedorLento(
            "O Codex é lento demais para o corretor; usei o dicionário. "
            "Escolha outro modelo em Configurações → Inteligência artificial → Modelos locais.",
            provedor="cli-codex",
        )
        with mock.patch.object(self.correct, "ask_model", side_effect=erro):
            with mock.patch.object(self.correct.IA, "preparar"):
                out = self.correct.correct_chunk(FRASE)
        self.assertTrue(out.strip())
        self.assertTrue(os.path.exists(self.aviso))
        with open(self.aviso, encoding="utf-8") as f:
            dados = json.load(f)
        self.assertEqual(dados["codigo"], "provedor_lento")

    def test_correcao_ok_apaga_aviso(self):
        self.correct._escrever_corretor_aviso("provedor_lento", "teste")
        with mock.patch.object(self.correct, "ask_model", return_value=FRASE.replace("gnete", "gente")):
            with mock.patch.object(self.correct.IA, "preparar"):
                self.correct.correct_chunk(FRASE)
        self.assertFalse(os.path.exists(self.aviso))


if __name__ == "__main__":
    unittest.main()