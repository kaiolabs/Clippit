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
