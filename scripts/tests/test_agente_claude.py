import os
import sys
import threading
import time
import unittest

from clippit_ia import erros
from clippit_ia.agente import criar_sessao
from tests.test_agente_util import params_claude


class ClaudeAgenteTest(unittest.TestCase):
    def _sem_mudar(self, passos, pensando, texto):
        pass

    def test_argv_acesso_leitura(self):
        p = params_claude("simple", acesso="leitura")
        s = criar_sessao(p)
        argv = s._argv()
        self.assertIn("--permission-prompts", argv)
        self.assertIn("none", argv)
        self.assertNotIn("--permission-prompt-tool", argv)

    def test_argv_total(self):
        argv = criar_sessao(params_claude("simple", acesso="total"))._argv()
        self.assertIn("--dangerously-skip-permissions", argv)

    def test_argv_edicoes(self):
        argv = criar_sessao(params_claude("simple", acesso="edicoes"))._argv()
        self.assertIn("acceptEdits", " ".join(argv))

    def test_completo(self):
        r = criar_sessao(params_claude("simple")).enviar("oi", self._sem_mudar)
        self.assertEqual(r.fim, "completo")
        self.assertIn("Linux", r.texto)
        self.assertTrue(any(p["ferramenta"] == "comando" for p in r.passos))

    def test_aprovacao(self):
        s = criar_sessao(params_claude("aprovacao", acesso="perguntar"))
        r1 = s.enviar("mexe", self._sem_mudar)
        self.assertEqual(r1.fim, "aprovacao")
        r2 = s.responder(r1.aprovacao.id, "permitir", self._sem_mudar)
        self.assertEqual(r2.fim, "completo")
        self.assertIn("Permitido", r2.texto)

    def test_auth(self):
        with self.assertRaises(erros.ErroAutenticacao):
            criar_sessao(params_claude("auth")).enviar("x", self._sem_mudar)

    def test_modelo_invalido(self):
        with self.assertRaises(erros.ErroConfiguracao):
            criar_sessao(params_claude("simple", modelo=";rm")).enviar("x", self._sem_mudar)