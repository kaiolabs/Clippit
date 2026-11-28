"""Conta e limites do Claude Code."""

from __future__ import annotations

import json
import os
import sys
import unittest

from clippit_ia.agente import conta_claude
from clippit_ia.agente.conta_claude import ler_conta_claude
from tests.test_agente_util import FAKE_CLAUDE

# O que o `initialize` do Claude Code 2.1 devolve de verdade (só as chaves que importam aqui; dados trocados).
INITIALIZE_REAL = {
    "commands": [],
    "agents": [],
    "output_style": "default",
    "models": [{"value": "default", "displayName": "Default", "supportsAutoMode": True}],
    "account": {
        "apiProvider": "firstParty",
        "email": "pessoa@example.com",
        "organization": "Organização de Teste",
        "subscriptionType": "Claude Pro",
    },
    "pid": 1234,
    "claude_code_version": "2.1.330",
    "current_permission_mode": "default",
}


class ContaClaudeTest(unittest.TestCase):
    def test_rotulo_plano(self):
        self.assertEqual(conta_claude.rotulo_plano_claude("pro"), "Pro")
        self.assertEqual(conta_claude.rotulo_plano_claude("max_5x"), "Max 5x")
        self.assertEqual(conta_claude.rotulo_plano_claude(""), "")

    def test_rotulo_plano_do_jeito_que_o_initialize_devolve(self):
        self.assertEqual(conta_claude.rotulo_plano_claude("Claude Pro"), "Pro")
        self.assertEqual(conta_claude.rotulo_plano_claude("Claude Max"), "Max")
        self.assertEqual(conta_claude.rotulo_plano_claude("Claude Max 5x"), "Max 5x")

    def test_plano_e_login_vem_de_account(self):
        plano, logado = conta_claude.plano_e_login_do_initialize(INITIALIZE_REAL)
        self.assertEqual(plano, "Pro")
        self.assertTrue(logado)

    def test_sem_account_nao_ha_login(self):
        self.assertEqual(conta_claude.plano_e_login_do_initialize({"commands": [], "account": {}}), ("", False))
        self.assertEqual(conta_claude.plano_e_login_do_initialize({}), ("", False))
        self.assertEqual(conta_claude.plano_e_login_do_initialize(None), ("", False))  # type: ignore[arg-type]

    def test_o_plano_so_devolve_o_rotulo_nunca_a_conta(self):
        saida = json.dumps(conta_claude.plano_e_login_do_initialize(INITIALIZE_REAL), ensure_ascii=False)
        for segredo in ("pessoa@example.com", "Organização de Teste", "firstParty"):
            self.assertNotIn(segredo, saida)

    def test_modo_de_permissao_do_initialize_e_do_system_init(self):
        self.assertEqual(conta_claude.modo_de_permissao_do_initialize({"current_permission_mode": "Auto"}), "auto")
        self.assertEqual(conta_claude.modo_de_permissao_do_initialize({"permissionMode": "default"}), "default")
        self.assertEqual(conta_claude.modo_de_permissao_do_initialize({}), "")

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
        self.assertEqual(dados["plano"], "Pro")
        self.assertTrue(dados["logado"])
        self.assertEqual(dados["origem"], "último pedido")
        # O e-mail e a organização do `account` não saem daqui em lugar nenhum.
        saida = json.dumps(dados, ensure_ascii=False)
        self.assertNotIn("teste@example.com", saida)
        self.assertNotIn("Organização de Teste", saida)


if __name__ == "__main__":
    unittest.main()
