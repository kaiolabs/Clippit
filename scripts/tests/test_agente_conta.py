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

    def test_uso_do_turno_desconta_o_que_a_conversa_ja_gastou(self):
        def aviso(total, ultimo):
            return {"total": {"inputTokens": total[0], "outputTokens": total[1]},
                    "last": {"inputTokens": ultimo[0], "outputTokens": ultimo[1]}}

        # Turno 1: duas chamadas ao modelo, a conversa começa do zero.
        uso, base = conta.uso_do_turno(aviso((6, 2), (6, 2)))
        self.assertEqual(uso, {"tokens_entrada": 6, "tokens_saida": 2})
        uso, base = conta.uso_do_turno(aviso((10, 5), (4, 3)), base)
        self.assertEqual(uso, {"tokens_entrada": 10, "tokens_saida": 5})
        # Turno 2 na mesma conversa (sessão quente ou retomada): o total já vem somado, o turno conta só o dele.
        uso, base = conta.uso_do_turno(aviso((16, 7), (6, 2)))
        self.assertEqual(uso, {"tokens_entrada": 6, "tokens_saida": 2})
        uso, base = conta.uso_do_turno(aviso((20, 10), (4, 3)), base)
        self.assertEqual(uso, {"tokens_entrada": 10, "tokens_saida": 5})

    def test_uso_do_turno_sem_total_ou_sem_last_nao_quebra(self):
        so_ultimo = {"last": {"inputTokens": 4, "outputTokens": 2}}
        self.assertEqual(conta.uso_do_turno(so_ultimo)[0], {"tokens_entrada": 4, "tokens_saida": 2})
        so_total = {"total": {"inputTokens": 10, "outputTokens": 5}}
        self.assertEqual(conta.uso_do_turno(so_total)[0], {"tokens_entrada": 10, "tokens_saida": 5})
        solto = {"prompt_tokens": 3, "completion_tokens": 1}
        self.assertEqual(conta.uso_do_turno(solto)[0], {"tokens_entrada": 3, "tokens_saida": 1})
        self.assertEqual(conta.uso_do_turno({})[0], {"tokens_entrada": 0, "tokens_saida": 0})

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