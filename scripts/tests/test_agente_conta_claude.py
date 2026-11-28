"""Conta e limites do Claude Code."""

from __future__ import annotations

import os
import sys
import unittest

from clippit_ia.agente import conta_claude
from clippit_ia.agente.conta_claude import ler_conta_claude
from tests.test_agente_util import FAKE_CLAUDE


class ContaClaudeTest(unittest.TestCase):
    def test_rotulo_plano(self):
        self.assertEqual(conta_claude.rotulo_plano_claude("pro"), "Pro")
        self.assertEqual(conta_claude.rotulo_plano_claude("max_5x"), "Max 5x")
        self.assertEqual(conta_claude.rotulo_plano_claude(""), "")

    def test_normalizar_limites(self):
        lista = conta_claude.normalizar_limites_claude({
            "rate_limit_info": {
                "rateLimitType": "five_hour",
                "utilization": 0.42,
                "resetsAt": 100,
                "windowDurationMins": 300,
            }
        })
        self.assertEqual(lista[0]["nome"], "Janela de 5 horas")
        self.assertAlmostEqual(lista[0]["usado_pct"], 42.0)

    def test_ler_conta_fake(self):
        env = dict(os.environ)
        env["CLIPPIT_FAKE_CENARIO"] = "conta_ok"
        dados = ler_conta_claude([sys.executable, FAKE_CLAUDE], env)
        self.assertEqual(dados["conta"], "")
        self.assertNotIn("@", dados.get("erro", ""))
        self.assertEqual(dados["plano"], "Pro")
        self.assertTrue(dados["logado"])
        self.assertEqual(dados["origem"], "último pedido")


if __name__ == "__main__":
    unittest.main()