"""Nuvem desligada também bloqueia o modo terminal (`agente(..., contar=False)`)."""

import os
import tempfile
import unittest

from clippit_ia import base, cliente as cliente_mod, erros, guarda, registro


class NuvemTerminalTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.config_dir = os.path.join(self.tmp.name, "config")
        os.makedirs(self.config_dir)
        self.state = os.path.join(self.tmp.name, "state")
        self.cache = os.path.join(self.tmp.name, "cache")
        self.bin = os.path.join(self.tmp.name, "bin")
        os.makedirs(self.bin)
        codex = os.path.join(self.bin, "codex")
        with open(codex, "w", encoding="utf-8") as f:
            f.write("#!/bin/sh\nexit 0\n")
        os.chmod(codex, 0o755)
        self.reg = registro.carregar(self.config_dir, "http://127.0.0.1:1")

    def tearDown(self):
        self.tmp.cleanup()

    def _cliente(self, cfg):
        return cliente_mod.Cliente(
            self.config_dir,
            self.state,
            self.cache,
            "http://127.0.0.1:1",
            lambda: cfg,
            tarefas={"chat": {"nome": "Chat", "agente": True}},
            ambiente={"PATH": self.bin},
            home=self.tmp.name,
        )

    def test_nuvem_desligada_bloqueia_sem_contar(self):
        cfg = {"nuvem": "false", "modelo_chat": "cli-codex:padrao"}
        c = self._cliente(cfg)
        with self.assertRaises(erros.ErroNuvemDesligada):
            c.agente("chat", contar=False)
        self.assertFalse(os.path.exists(os.path.join(self.state, "uso-nuvem.json")))
        self.assertEqual(c.guarda.uso_hoje()["pedidos"], 0)

    def test_nuvem_ligada_devolve_alvo_sem_contar(self):
        cfg = {"nuvem": "true", "modelo_chat": "cli-codex:padrao"}
        c = self._cliente(cfg)
        a = c.agente("chat", contar=False)
        self.assertEqual(a.provedor.id, "cli-codex")
        self.assertEqual(c.guarda.uso_hoje()["pedidos"], 0)

    def test_contar_incrementa_limite(self):
        cfg = {"nuvem": "true", "modelo_chat": "cli-codex:padrao"}
        c = self._cliente(cfg)
        c.agente("chat", contar=True)
        self.assertEqual(c.guarda.uso_hoje()["pedidos"], 1)

    def test_provedor_local_nunca_bloqueado(self):
        cfg = {"nuvem": "false", "modelo_chat": ""}
        c = self._cliente(cfg)
        self.assertTrue(c.alvo("chat").local)

    def test_erro_nuvem_e_subclasse_de_erro_provedor(self):
        self.assertTrue(issubclass(erros.ErroNuvemDesligada, erros.ErroProvedor))
        g = guarda.Guarda(lambda: {"nuvem": "false"}, self.state)
        p = base.Provedor(id="x", nome="X", protocolo="openai", nuvem=True)
        with self.assertRaises(erros.ErroProvedor):
            g.exigir_nuvem(p)


if __name__ == "__main__":
    unittest.main()