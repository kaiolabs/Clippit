"""Conta e limites do Codex."""

from __future__ import annotations

import os
import sys
import unittest

from clippit_ia.agente import conta
from clippit_ia.agente.conta import ler_conta_codex
from tests.test_agente_util import FAKE_CODEX


class ContaCodexTest(unittest.TestCase):
    def test_mascarar_email(self):
        self.assertEqual(conta.mascarar_email("kaio.silva@gmail.com"), "k***@gmail.com")
        self.assertEqual(conta.mascarar_email(""), "")

    def test_rotulo_plano(self):
        self.assertEqual(conta.rotulo_plano("plus"), "Plus")
        self.assertEqual(conta.rotulo_plano(""), "")

    def test_normalizar_limites(self):
        lista = conta.normalizar_limites({
            "primary": {"usedPercent": 50, "windowDurationMins": 300, "resetsAt": 100},
            "secondary": {"usedPercent": 10, "windowDurationMins": 10080, "resetsAt": 200},
        })
        self.assertEqual(lista[0]["nome"], "Janela de 5 horas")
        self.assertEqual(lista[1]["nome"], "Semana")

    def test_ler_conta_fake_ok(self):
        env = dict(os.environ)
        env["CLIPPIT_FAKE_CENARIO"] = "conta_ok"
        dados = ler_conta_codex([sys.executable, FAKE_CODEX], env)
        self.assertEqual(dados["erro"], "")
        self.assertTrue(dados["logado"])
        self.assertIn("***", dados["conta"])
        self.assertEqual(dados["plano"], "Plus")
        self.assertEqual(len(dados["limites"]), 2)

    def test_ler_conta_sem_login(self):
        env = dict(os.environ)
        env["CLIPPIT_FAKE_CENARIO"] = "conta_sem_login"
        dados = ler_conta_codex([sys.executable, FAKE_CODEX], env)
        self.assertFalse(dados["logado"])


if __name__ == "__main__":
    unittest.main()