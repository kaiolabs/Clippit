"""Limites de conta só são lidos na rede com a nuvem ligada."""

import json
import os
import sys
import tempfile
import unittest
from types import SimpleNamespace
from unittest import mock

from clippit_ia import comandos, guarda, registro
from clippit_ia.agente import limites as cache_limites


class NuvemContaTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.state = os.path.join(self.tmp.name, "state")
        self.bin = os.path.join(self.tmp.name, "bin")
        os.makedirs(self.bin)
        self.reg = registro.carregar(self.tmp.name, "http://127.0.0.1:1")
        self.g_off = guarda.Guarda(lambda: {"nuvem": "false"}, self.state)
        self.g_on = guarda.Guarda(lambda: {"nuvem": "true"}, self.state)
        from tests.test_agente_util import FAKE_CODEX

        caminho = os.path.join(self.bin, "codex")
        with open(caminho, "w", encoding="utf-8") as f:
            f.write(f"#!/bin/sh\nexec \"{sys.executable}\" \"{FAKE_CODEX}\" \"$@\"\n")
        os.chmod(caminho, 0o755)

    def tearDown(self):
        self.tmp.cleanup()

    def _cliente(self, guarda_obj):
        env = {**dict(os.environ), "PATH": self.bin, "CLIPPIT_FAKE_CENARIO": "conta_ok"}
        return SimpleNamespace(
            registro=self.reg,
            state_dir=self.state,
            guarda=guarda_obj,
            _ambiente=env,
            _home=self.tmp.name,
        )

    def _eventos_fake(self, cliente):
        log = os.path.join(self.tmp.name, "fake.ndjson")
        open(log, "w").close()
        cliente._ambiente = {**cliente._ambiente, "CLIPPIT_FAKE_OUT": log}
        return log

    def _linhas_fake(self, log):
        try:
            with open(log, encoding="utf-8") as f:
                return [json.loads(l) for l in f if l.strip()]
        except OSError:
            return []

    def test_codex_nuvem_desligada_nao_chama_rate_limits(self):
        cache_limites.gravar(self.state, "cli-codex", [{"id": "primaria", "nome": "J", "usado_pct": 9.0,
                                                          "reinicia_em": None, "janela_min": 300}], agora=10.0)
        cliente = self._cliente(self.g_off)
        log = self._eventos_fake(cliente)
        out = comandos.provedor_conta(cliente, "cli-codex")
        linhas = self._linhas_fake(log)
        self.assertTrue(any("account_read" in x for x in linhas))
        self.assertFalse(any("rate_limits_read" in x for x in linhas))
        self.assertFalse(out["limites_ao_vivo"])
        self.assertEqual(out["origem"], "último pedido")
        self.assertEqual(len(out["limites"]), 1)

    def test_codex_nuvem_ligada_limites_ao_vivo(self):
        cliente = self._cliente(self.g_on)
        log = self._eventos_fake(cliente)
        out = comandos.provedor_conta(cliente, "cli-codex")
        linhas = self._linhas_fake(log)
        self.assertTrue(any("rate_limits_read" in x for x in linhas))
        self.assertEqual(out["erro"], "")
        self.assertTrue(out.get("limites_ao_vivo"))
        self.assertEqual(out["origem"], "ao vivo")

    def test_claude_nuvem_desligada_nao_chama_ler_uso(self):
        caminho = os.path.join(self.bin, "claude")
        with open(caminho, "w", encoding="utf-8") as f:
            f.write("#!/bin/sh\nexit 0\n")
        os.chmod(caminho, 0o755)
        cache_limites.gravar(self.state, "cli-claude", [{"id": "primaria", "nome": "S", "usado_pct": 1.0,
                                                           "reinicia_em": 1, "janela_min": 10080}], agora=5.0)
        cliente = self._cliente(self.g_off)
        retorno = {"logado": True, "plano": "Pro", "erro": "", "conta": "", "limites": []}
        with mock.patch("clippit_ia.agente.conta_claude.ler_conta_claude", return_value=retorno):
            with mock.patch("clippit_ia.agente.uso_claude.ler_uso") as ler:
                out = comandos.provedor_conta(cliente, "cli-claude")
        ler.assert_not_called()
        self.assertFalse(out["limites_ao_vivo"])
        self.assertEqual(out["origem"], "último pedido")

    def test_claude_nuvem_ligada_chama_ler_uso(self):
        caminho = os.path.join(self.bin, "claude")
        with open(caminho, "w", encoding="utf-8") as f:
            f.write("#!/bin/sh\nexit 0\n")
        os.chmod(caminho, 0o755)
        cliente = self._cliente(self.g_on)
        retorno = {"logado": True, "plano": "Pro", "erro": "", "conta": "", "limites": []}
        vivos = [{"id": "five_hour", "nome": "5 h", "usado_pct": 1.0, "reinicia_em": 9, "janela_min": 300}]
        with mock.patch("clippit_ia.agente.conta_claude.ler_conta_claude", return_value=retorno):
            with mock.patch("clippit_ia.agente.uso_claude.ler_uso", return_value=vivos) as ler:
                out = comandos.provedor_conta(cliente, "cli-claude")
        ler.assert_called_once()
        self.assertTrue(out["limites_ao_vivo"])


if __name__ == "__main__":
    unittest.main()