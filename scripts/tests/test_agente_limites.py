import json
import os
import stat
import tempfile
import time
import unittest

from clippit_ia.agente import limites


class LimitesCacheTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.state = os.path.join(self.tmp.name, "state")

    def test_gravar_ler_sanitiza(self):
        agora = 1_700_000_000.0
        dados = [
            {"id": "primaria", "nome": "Janela", "usado_pct": 37.5, "reinicia_em": 100, "janela_min": 300,
             "lixo": 1},
            {"id": "", "nome": "sem id"},
        ]
        limites.gravar(self.state, "cli-codex", dados, plano="Plus", agora=agora)
        caminho = os.path.join(self.state, "limites-cli-codex.json")
        self.assertTrue(os.path.isfile(caminho))
        modo = stat.S_IMODE(os.stat(caminho).st_mode)
        self.assertEqual(modo, 0o600)
        lido = limites.ler(self.state, "cli-codex", agora=agora)
        self.assertEqual(len(lido["limites"]), 1)
        self.assertEqual(lido["plano"], "Plus")
        self.assertNotIn("lixo", lido["limites"][0])

    def test_gravar_vazio_nao_cria(self):
        limites.gravar(self.state, "cli-codex", [], plano="", agora=time.time)
        self.assertFalse(os.path.exists(os.path.join(self.state, "limites-cli-codex.json")))

    def test_provedor_invalido(self):
        limites.gravar(self.state, "INVÁLIDO", [{"id": "a"}])
        limites.gravar(self.state, "", [{"id": "a"}])
        self.assertEqual(limites.ler(self.state, "x" * 50), None)

    def test_corrompido_e_velho(self):
        os.makedirs(self.state)
        caminho = os.path.join(self.state, "limites-cli-codex.json")
        with open(caminho, "w", encoding="utf-8") as f:
            f.write("{")
        self.assertIsNone(limites.ler(self.state, "cli-codex"))
        limites.gravar(self.state, "cli-codex", [{"id": "a", "nome": "n"}], agora=100.0)
        self.assertIsNone(limites.ler(self.state, "cli-codex", max_idade=10, agora=200.0))
        self.assertIsNotNone(limites.ler(self.state, "cli-codex", max_idade=200, agora=150.0))


if __name__ == "__main__":
    unittest.main()