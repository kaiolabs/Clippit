"""A ferramenta `historico_copiados` da IA não entrega ao modelo o que parece segredo."""

import base64
import json
import unittest
from unittest import mock

from tests.test_correct_status import carregar_correct


def linha_de_chave():
    return "api" + "_" + "key" + "=" + "x" * 24


class HistoricoCopiadosTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.correct = carregar_correct()

    def listar(self, itens, args=None):
        with mock.patch.object(self.correct, "_run", return_value=json.dumps(itens)) as run:
            saida = self.correct.tool_historico_copiados(args or {"busca": "algo"})
        self.assertEqual(run.call_count, 1)
        return saida

    def item(self, **extra):
        base = {"id": 7, "tipo": "text", "quando": "2026-01-01T10:00:00Z", "fixado": False}
        base.update(extra)
        return base

    def test_item_comum_continua_igual(self):
        saida = self.listar([self.item(texto="reunião às 15h\ncom o time")])
        self.assertIn("- id 7", saida)
        self.assertIn("reunião às 15h com o time", saida)
        self.assertNotIn("omitido", saida)

    def test_linha_que_parece_chave_nao_chega_ao_modelo(self):
        seg = linha_de_chave()
        saida = self.listar([self.item(texto="deploy ok\n" + seg)])
        self.assertIn("deploy ok", saida)
        self.assertNotIn(seg, saida)
        self.assertNotIn("x" * 24, saida)
        self.assertIn("1 trecho(s) omitido(s)", saida)

    def test_ocr_de_imagem_tambem_e_filtrado(self):
        seg = linha_de_chave()
        saida = self.listar([self.item(tipo="image", texto="", ocr="Painel\n" + seg)])
        self.assertIn("[imagem] Painel", saida)
        self.assertNotIn(seg, saida)
        self.assertIn("omitido", saida)

    def test_bloco_de_chave_privada_sai_inteiro(self):
        miolo = base64.b64encode(b"miolo-de-teste-da-chave-" * 3).decode()
        pem = "-----BEGIN " + "RSA PRIVATE KEY-----\n" + miolo + "\n-----END " + "RSA PRIVATE KEY-----"
        saida = self.listar([self.item(texto="minha chave\n" + pem)])
        self.assertIn("minha chave", saida)
        self.assertNotIn(miolo, saida)
        self.assertNotIn("PRIVATE KEY", saida)

    def test_item_fixado_tambem_e_filtrado(self):
        seg = linha_de_chave()
        saida = self.listar([self.item(fixado=True, texto=seg)])
        self.assertIn("(fixado)", saida)
        self.assertNotIn(seg, saida)

    def test_o_aviso_nao_e_cortado_pelo_limite_de_300_caracteres(self):
        seg = linha_de_chave()
        saida = self.listar([self.item(texto=("a" * 400) + "\n" + seg)])
        self.assertNotIn(seg, saida)
        self.assertIn("omitido", saida)


if __name__ == "__main__":
    unittest.main()
