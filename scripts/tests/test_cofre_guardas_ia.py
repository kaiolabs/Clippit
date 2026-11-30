#!/usr/bin/env -S python3 -I
"""Guardas: SECRET_PATH do cofre e MCP sem expor vault/cofre."""

import unittest

from clippit_ia import ferramentas_clippit, mcp_externo
from tests.test_correct_status import carregar_correct


class TestSecretPathCofre(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.correct = carregar_correct()
        cls.secret = cls.correct.SECRET_PATH

    def test_cofre_bin_bloqueado(self):
        self.assertTrue(self.secret.search("/home/u/.local/share/clippit/cofre.bin"))

    def test_arquivo_cofre_bloqueado(self):
        self.assertTrue(self.secret.search("/home/u/clippit-cofre-2020-01-01.cofre"))

    def test_mcp_sem_cofre(self):
        cfg = {"mcp_externo": "true", "mcp_externo_historico": "true", "docs_ativo": "true"}
        nomes = [t["name"] for t in mcp_externo.ferramentas_visiveis(cfg)]
        texto = " ".join(nomes).lower()
        self.assertNotIn("cofre", texto)
        self.assertNotIn("vault", texto)

    def test_ferramentas_clippit_sem_cofre(self):
        for nome in ferramentas_clippit.CLASSES:
            self.assertNotIn("cofre", nome.lower())
            self.assertNotIn("vault", nome.lower())

    def test_command_safe_nao_auto_aprova_clippit_cofre(self):
        correct = self.correct
        self.assertFalse(correct.command_safe("clippit-cofre listar"))
        self.assertFalse(correct.command_safe("clippit-cofre obter v1"))