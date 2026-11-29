"""redigir_para_ia remove caminhos e segredos dos logs enviados à IA."""

import getpass
import unittest

from tests.test_correct_status import carregar_correct


class RedacaoIaTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.m = carregar_correct()

    def test_caminho_home_e_usuario(self):
        usuario = getpass.getuser()
        texto = f"erro em /home/{usuario}/projeto e usuário {usuario}"
        red = self.m.redigir_para_ia(texto)
        self.assertIn("~/projeto", red)
        self.assertNotIn(f"/home/{usuario}", red)
        self.assertIn("<usuario>", red)
        self.assertNotIn(usuario, red)

    def test_chaves_e_tokens(self):
        amostras = (
            "chave sk-abc123456789012345678901234",
            "sk-ant-teste123456789012345678901234",
            "Bearer eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9",
            "api_key=9f0e1d2c3b4a59687766554433221100",
            "token: aabbccddeeff00112233445566778899",
        )
        for texto in amostras:
            with self.subTest(texto=texto[:20]):
                red = self.m.redigir_para_ia(texto)
                self.assertIn("[redigido]", red)
                self.assertNotIn("sk-", red)
                self.assertNotIn("Bearer", red)

    def test_preserva_texto_do_erro(self):
        entrada = "TypeError: foo() recebeu None"
        self.assertIn("TypeError", self.m.redigir_para_ia(entrada))


if __name__ == "__main__":
    unittest.main()