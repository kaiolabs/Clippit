import time
import unittest

from clippit_ia.agente import GerenteSessoes, criar_sessao
from tests.test_agente_util import params_codex


class GerenteSessoesTest(unittest.TestCase):
    def test_guardar_retomar(self):
        g = GerenteSessoes(validade=10.0, maximo=3)
        s = criar_sessao(params_codex("aprovacao_comando"))
        r = s.enviar("x", lambda *a: None)
        self.assertEqual(r.fim, "aprovacao")
        g.guardar(s, r.aprovacao)
        self.assertEqual(g.pendentes(), 1)
        out = g.retomar(r.aprovacao.id)
        self.assertIs(out, s)
        self.assertEqual(g.pendentes(), 0)

    def test_expira(self):
        g = GerenteSessoes(validade=0.05, maximo=2)
        s = criar_sessao(params_codex("aprovacao_comando"))
        r = s.enviar("x", lambda *a: None)
        g.guardar(s, r.aprovacao)
        time.sleep(0.12)
        self.assertIsNone(g.retomar(r.aprovacao.id))
        self.assertFalse(s.aberta)

    def test_maximo_fecha_antiga(self):
        g = GerenteSessoes(validade=60.0, maximo=1)
        s1 = criar_sessao(params_codex("aprovacao_comando"))
        r1 = s1.enviar("a", lambda *a: None)
        g.guardar(s1, r1.aprovacao)
        s2 = criar_sessao(params_codex("aprovacao_comando"))
        r2 = s2.enviar("b", lambda *a: None)
        g.guardar(s2, r2.aprovacao)
        self.assertEqual(g.pendentes(), 1)
        self.assertFalse(s1.aberta)

    def test_cancelar_todas(self):
        g = GerenteSessoes()
        s = criar_sessao(params_codex("aprovacao_comando"))
        r = s.enviar("x", lambda *a: None)
        g.guardar(s, r.aprovacao)
        n = g.cancelar_todas()
        self.assertEqual(n, 1)
        self.assertEqual(g.pendentes(), 0)
        self.assertFalse(s.aberta)