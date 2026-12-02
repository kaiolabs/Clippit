import os
import re
import unittest

from clippit_ia import base


class EsforcoValidoTest(unittest.TestCase):
    def test_palavras_simples_passam_normalizadas(self):
        for texto, esperado in (("low", "low"), ("HIGH", "high"), ("  xhigh  ", "xhigh"), ("max", "max"),
                                ("ultra", "ultra"), ("minimal", "minimal"), ("sem_raciocinio", "sem_raciocinio")):
            self.assertEqual(base.esforco_valido(texto), esperado)

    def test_o_que_nao_e_nivel_vira_vazio(self):
        # Vazio, opção de linha de comando, espaço, aspas, número no começo, comprido demais, outro tipo.
        for lixo in ("", None, "   ", "-x", "--effort", "a b", 'a"b', "high;ls", "1abc", "x" * 21, 5, ["high"], {}):
            self.assertEqual(base.esforco_valido(lixo), "", repr(lixo))


class EsforcoPadraoCliTest(unittest.TestCase):
    def test_o_que_o_clippit_usa_quando_a_pessoa_nao_escolheu(self):
        self.assertEqual(base.esforco_padrao_cli("chat"), "low")
        self.assertEqual(base.esforco_padrao_cli("assistente"), "low")
        self.assertEqual(base.esforco_padrao_cli("acoes"), "low")
        self.assertEqual(base.esforco_padrao_cli("doutor"), "medium")

    def test_corretor_e_tarefa_desconhecida_deixam_o_programa_decidir(self):
        for tarefa in ("corretor", "", None, "inventada"):
            self.assertEqual(base.esforco_padrao_cli(tarefa), "", repr(tarefa))

    def test_todo_padrao_e_um_nivel_valido(self):
        for tarefa, nivel in base.ESFORCO_PADRAO_CLI.items():
            self.assertEqual(base.esforco_valido(nivel), nivel, tarefa)


class RotuloEsforcoTest(unittest.TestCase):
    def test_niveis_conhecidos(self):
        for nivel, rotulo in (("none", "Nenhum"), ("minimal", "Mínimo"), ("low", "Baixo"), ("medium", "Médio"),
                              ("high", "Alto"), ("xhigh", "Extra alto"), ("max", "Máximo"), (" HIGH ", "Alto")):
            self.assertEqual(base.rotulo_esforco(nivel), rotulo)

    def test_nivel_desconhecido_aparece_com_o_nome_do_programa(self):
        self.assertEqual(base.rotulo_esforco("ultra"), "Ultra")
        self.assertEqual(base.rotulo_esforco("sem_raciocinio"), "Sem raciocinio")

    def test_o_que_nao_e_nivel_fica_vazio(self):
        for lixo in ("", None, "-x", "a b", 5):
            self.assertEqual(base.rotulo_esforco(lixo), "", repr(lixo))

    def test_mesmos_nomes_do_painel(self):
        # O painel (Rust) mostra os níveis com estes nomes; o lançador (por aqui) tem de falar igual.
        # Os nomes do painel ficam no dicionário em português: `dash.modelos.esforco_<nível>`.
        raiz = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
        fonte = os.path.join(raiz, "crates", "clippit-core", "locales", "dashboard", "modelos.pt.yml")
        if not os.path.exists(fonte):
            self.skipTest("o código do painel não está junto")
        with open(fonte, encoding="utf-8") as f:
            do_painel = dict(re.findall(
                r'^\s+esforco_(none|minimal|low|medium|high|xhigh|max):\s*"([^"]+)"\s*$', f.read(), re.M))
        self.assertEqual(do_painel, base._ROTULOS_ESFORCO)


class ModeloInfoTest(unittest.TestCase):
    def test_sem_esforco_nem_descricao(self):
        m = base.modelo_info("a")
        self.assertEqual((m["descricao"], m["esforcos"], m["esforco_padrao"]), ("", [], None))
        self.assertEqual(m["nome"], "a")

    def test_niveis_normalizados_sem_repeticao_e_na_ordem_do_programa(self):
        m = base.modelo_info("a", esforcos=["low", "HIGH", "--x", "high", "", "max", None], esforco_padrao=" Medium ")
        self.assertEqual(m["esforcos"], ["low", "high", "max"])
        self.assertEqual(m["esforco_padrao"], "medium")

    def test_descricao_sem_espacos_nas_pontas(self):
        self.assertEqual(base.modelo_info("a", descricao="  Rápido e barato  ")["descricao"], "Rápido e barato")

    def test_nivel_padrao_invalido_nao_vale(self):
        self.assertIsNone(base.modelo_info("a", esforco_padrao="-x")["esforco_padrao"])
        self.assertIsNone(base.modelo_info("a", esforco_padrao="")["esforco_padrao"])

    def test_sugeridos_do_catalogo_sem_nome_nem_esforco(self):
        provedor = base.Provedor(id="x", nome="X", protocolo="openai", modelos={"sugeridos": ["a", "b"]})
        lista = base.Adaptador(provedor).sugeridos()
        self.assertEqual([(m["id"], m["nome"], m["esforcos"]) for m in lista], [("a", "a", []), ("b", "b", [])])


if __name__ == "__main__":
    unittest.main()
