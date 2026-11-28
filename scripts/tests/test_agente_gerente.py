import threading
import time
import unittest

from clippit_ia.agente import GerenteSessoes, SessaoAgente, criar_sessao
from clippit_ia.agente.sessao import nova_aprovacao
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

    def test_o_contexto_volta_junto_com_a_sessao(self):
        # O servidor guarda o alvo da pergunta para contar o uso quando a aprovação for respondida.
        g = GerenteSessoes(validade=10.0, maximo=3)
        s = criar_sessao(params_codex("aprovacao_comando"))
        r = s.enviar("x", lambda *a: None)
        g.guardar(s, r.aprovacao, contexto={"alvo": "cli-codex"})
        sessao, contexto = g.retomar_com_contexto(r.aprovacao.id)
        self.assertIs(sessao, s)
        self.assertEqual(contexto, {"alvo": "cli-codex"})
        self.assertIsNone(g.retomar_com_contexto(r.aprovacao.id), "uma aprovação só se retoma uma vez")
        self.assertIsNone(g.retomar(r.aprovacao.id))
        s.fechar()

    def test_sem_contexto_ele_vem_vazio(self):
        g = GerenteSessoes(validade=10.0, maximo=3)
        s = criar_sessao(params_codex("aprovacao_comando"))
        r = s.enviar("x", lambda *a: None)
        g.guardar(s, r.aprovacao)
        self.assertEqual(g.retomar_com_contexto(r.aprovacao.id), (s, None))
        s.fechar()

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
        g.cancelar_todas()

    def test_passar_do_maximo_nao_trava_o_gerente(self):
        """Despejar a sessão mais antiga fecha o programa e mexe no registro de sessões vivas: se isso acontece com o
        lock do gerente seguro, o servidor inteiro trava. O teste falha em vez de travar a suíte."""
        g = GerenteSessoes(validade=0, maximo=1)

        class Parada(SessaoAgente):
            fechadas = 0

            def enviar(self, texto, ao_mudar):
                raise NotImplementedError

            def responder(self, aprovacao_id, decisao, ao_mudar):
                raise NotImplementedError

            def interromper(self):
                pass

            def fechar(self):
                Parada.fechadas += 1

            @property
            def aberta(self):
                return True

        Parada.fechadas = 0

        def guardar_tres():
            for _ in range(3):
                s = Parada()
                g.registrar_viva(s)
                g.guardar(s, nova_aprovacao("comando", "t", "d"))

        fio = threading.Thread(target=guardar_tres, daemon=True)
        fio.start()
        fio.join(5)
        self.assertFalse(fio.is_alive(), "guardar() travou ao despejar a sessão mais antiga")
        self.assertEqual((g.pendentes(), Parada.fechadas), (1, 2))
        self.assertEqual(g.fechar_todas(), 1)
        self.assertEqual(Parada.fechadas, 3)

    def test_fechar_todas_pega_a_parada_e_a_que_esta_em_turno(self):
        g = GerenteSessoes(validade=60.0, maximo=3)
        parada = criar_sessao(params_codex("aprovacao_comando"))
        r = parada.enviar("x", lambda *a: None)
        g.registrar_viva(parada)
        g.guardar(parada, r.aprovacao)
        em_turno = criar_sessao(params_codex("aprovacao_comando"))
        em_turno.enviar("y", lambda *a: None)
        g.registrar_viva(em_turno)
        self.assertEqual(g.fechar_todas(), 2)
        self.assertFalse(parada.aberta)
        self.assertFalse(em_turno.aberta)
        self.assertEqual(g.pendentes(), 0)

    def test_cancelar_todas(self):
        g = GerenteSessoes()
        s = criar_sessao(params_codex("aprovacao_comando"))
        r = s.enviar("x", lambda *a: None)
        g.guardar(s, r.aprovacao)
        n = g.cancelar_todas()
        self.assertEqual(n, 1)
        self.assertEqual(g.pendentes(), 0)
        self.assertFalse(s.aberta)