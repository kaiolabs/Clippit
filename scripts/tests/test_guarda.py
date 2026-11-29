import datetime
import os
import tempfile
import unittest

from clippit_ia import base, erros, guarda


def provedor_nuvem(id="openrouter"):
    return base.Provedor(id=id, nome="Nuvem", protocolo="openai", nuvem=True)


def provedor_local():
    return base.Provedor(id="local", nome="Local", protocolo="openai", nuvem=False)


class GuardaTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.state_dir = os.path.join(self.tmp.name, "state")
        self.cfg = {}
        self.t = 1732723200.0  # 2024-11-27 meia-noite local depende do TZ; usamos fixo

    def tearDown(self):
        self.tmp.cleanup()

    def g(self, cfg=None, agora=None):
        dados = cfg if cfg is not None else self.cfg
        return guarda.Guarda(lambda: dados, self.state_dir, agora=agora or (lambda: self.t))

    def test_defaults(self):
        g = self.g()
        self.assertFalse(g.nuvem_ligada())
        self.assertEqual(g.limite_dia(), 500)
        self.assertTrue(g.fallback_local())
        self.assertFalse(g.negar_coleta())

    def test_verdadeiro_variacoes(self):
        for v in ("true", "1", "sim", "SIM", "ligado"):
            self.assertTrue(self.g({"nuvem": v}).nuvem_ligada())
        for v in ("false", "0", "nao", "não", "off"):
            self.assertFalse(self.g({"nuvem": v}).nuvem_ligada())

    def test_limite_invalido(self):
        self.assertEqual(self.g({"nuvem_limite_dia": "abc"}).limite_dia(), 500)
        self.assertEqual(self.g({"nuvem_limite_dia": "0"}).limite_dia(), 0)
        self.assertEqual(self.g({"nuvem_limite_dia": "-1"}).limite_dia(), 500)

    def test_verificar_local_ignora(self):
        self.g().verificar(provedor_local(), "corretor")

    def test_nuvem_desligada(self):
        with self.assertRaises(erros.ErroNuvemDesligada):
            self.g().verificar(provedor_nuvem(), "chat")

    def test_conta_pedido(self):
        g = self.g({"nuvem": "true"})
        g.verificar(provedor_nuvem(), "corretor")
        uso = g.uso_hoje()
        self.assertEqual(uso["pedidos"], 1)
        self.assertEqual(uso["por_tarefa"]["corretor"], 1)
        self.assertEqual(uso["por_provedor"]["openrouter"]["pedidos"], 1)

    def test_limite_dia(self):
        g = self.g({"nuvem": "true", "nuvem_limite_dia": "1"})
        g.verificar(provedor_nuvem(), "a")
        with self.assertRaises(erros.ErroLimiteDia):
            g.verificar(provedor_nuvem(), "b")

    def test_devolver_desfaz_a_contagem_do_pedido_que_nao_saiu(self):
        g = self.g({"nuvem": "true"})
        g.verificar(provedor_nuvem(), "chat")
        g.verificar(provedor_nuvem(), "chat")
        g.devolver(provedor_nuvem(), "chat")
        uso = g.uso_hoje()
        self.assertEqual(uso["pedidos"], 1)
        self.assertEqual(uso["por_provedor"]["openrouter"]["pedidos"], 1)
        self.assertEqual(uso["por_tarefa"]["chat"], 1)

    def test_devolver_nunca_deixa_a_contagem_negativa(self):
        g = self.g({"nuvem": "true"})
        g.devolver(provedor_nuvem(), "chat")
        uso = g.uso_hoje()
        self.assertEqual((uso["pedidos"], uso["por_provedor"], uso["por_tarefa"]), (0, {}, {}))

    def test_verificar_diz_em_que_dia_contou(self):
        g = self.g({"nuvem": "true"})
        self.assertEqual(g.verificar(provedor_nuvem(), "chat"),
                         datetime.datetime.fromtimestamp(self.t).strftime("%Y-%m-%d"))
        self.assertIsNone(g.verificar(provedor_local(), "chat"))

    def test_devolver_depois_da_virada_do_dia_nao_mexe_no_dia_novo(self):
        t0 = self.t
        g0 = guarda.Guarda(lambda: {"nuvem": "true"}, self.state_dir, agora=lambda: t0)
        dia_do_pedido = g0.verificar(provedor_nuvem(), "chat")  # contado hoje; falha depois da meia-noite
        t1 = t0 + 3600
        while datetime.datetime.fromtimestamp(t1).strftime("%Y-%m-%d") == dia_do_pedido:
            t1 += 3600
        g1 = guarda.Guarda(lambda: {"nuvem": "true"}, self.state_dir, agora=lambda: t1)
        g1.verificar(provedor_nuvem(), "chat")  # um pedido legítimo do dia novo
        g1.devolver(provedor_nuvem(), "chat", dia_do_pedido)
        uso = g1.uso_hoje()
        self.assertEqual((uso["pedidos"], uso["por_tarefa"]["chat"]), (1, 1))

    def test_devolver_local_ignora(self):
        g = self.g({"nuvem": "true"})
        g.devolver(provedor_local(), "chat")
        self.assertFalse(os.path.exists(os.path.join(self.state_dir, "uso-nuvem.json")))

    def test_registrar_uso(self):
        g = self.g({"nuvem": "true"})
        g.registrar_uso(provedor_nuvem(), {"prompt_tokens": 10, "completion_tokens": 5})
        uso = g.uso_hoje()
        self.assertEqual(uso["tokens_entrada"], 10)
        self.assertEqual(uso["tokens_saida"], 5)

    def test_virada_do_dia(self):
        t0 = 1732723200.0
        g0 = guarda.Guarda(lambda: {"nuvem": "true"}, self.state_dir, agora=lambda: t0)
        g0.verificar(provedor_nuvem(), "x")
        dia0 = datetime.datetime.fromtimestamp(t0).strftime("%Y-%m-%d")
        t1 = t0 + 3600
        while datetime.datetime.fromtimestamp(t1).strftime("%Y-%m-%d") == dia0:
            t1 += 3600
        g1 = guarda.Guarda(lambda: {"nuvem": "true"}, self.state_dir, agora=lambda: t1)
        self.assertEqual(g1.uso_hoje()["pedidos"], 0)

    def test_estado_vazio_nao_vaza_entre_dias_nem_instancias(self):
        # arquivo ausente: cada leitura tem seus próprios dicionários de dentro
        g = self.g({"nuvem": "true"})
        g.verificar(provedor_nuvem("a"), "x")
        outro = guarda.Guarda(lambda: {"nuvem": "true"}, os.path.join(self.tmp.name, "outro"),
                              agora=lambda: self.t)
        self.assertEqual(outro.uso_hoje()["por_provedor"], {})
        self.assertEqual(outro.uso_hoje()["por_tarefa"], {})

    def test_json_corrompido(self):
        os.makedirs(self.state_dir, exist_ok=True)
        with open(os.path.join(self.state_dir, "uso-nuvem.json"), "w") as f:
            f.write("xxx")
        g = self.g({"nuvem": "true"})
        g.verificar(provedor_nuvem(), "y")
        self.assertEqual(g.uso_hoje()["pedidos"], 1)


if __name__ == "__main__":
    unittest.main()