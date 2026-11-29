"""O clippit-doutor decide sozinho se ainda precisa do llama-server (`precisa_modelo_local`). Ele é um script
só com a biblioteca padrão e guarda a própria cópia da regra de `registro.parse_ref`; estes testes seguram as
duas cópias juntas e cobrem a decisão em si."""

import importlib.machinery
import importlib.util
import os
import tempfile
import unittest

from clippit_ia import registro

SCRIPTS = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
TAREFAS = ("corretor", "chat", "assistente", "acoes", "doutor")


def carregar_doutor():
    caminho = os.path.join(SCRIPTS, "clippit-doutor")
    carregador = importlib.machinery.SourceFileLoader("clippit_doutor", caminho)
    spec = importlib.util.spec_from_loader("clippit_doutor", carregador)
    modulo = importlib.util.module_from_spec(spec)
    carregador.exec_module(modulo)
    return modulo


class DoutorTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.doutor = carregar_doutor()

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.conf = os.path.join(self.tmp.name, "corretor.conf")
        antes = self.doutor.CORRETOR_CONF
        self.doutor.CORRETOR_CONF = self.conf
        self.addCleanup(setattr, self.doutor, "CORRETOR_CONF", antes)

    def escrever(self, **chaves):
        with open(self.conf, "w", encoding="utf-8") as f:
            for chave, valor in chaves.items():
                f.write(f"{chave} = {valor}\n")

    def test_regra_igual_a_do_registro(self):
        reg = registro.carregar(self.tmp.name, "http://127.0.0.1:18089")
        valores = (
            "", "   ", "/modelos/q.gguf", "~/q.gguf", "./q.gguf", "qwen3-4b.gguf",
            "local:qwen", "local:/modelos/q.gguf",
            "openrouter:meta-llama/llama-3.3-70b-instruct:free", "openrouter:a|b|c", "ollama:llama3",
            "anthropic:claude-haiku",
        )
        for valor in valores:
            with self.subTest(valor=valor):
                esperado = registro.parse_ref(valor, reg).local if valor.strip() else True
                self.assertEqual(self.doutor._modelo_tarefa_local(valor), esperado)

    def test_sem_configuracao_o_corretor_local_precisa_do_llama(self):
        self.assertTrue(self.doutor.precisa_modelo_local())

    def test_tudo_na_nuvem_nao_precisa_do_llama(self):
        self.escrever(**{f"modelo_{t}": "openrouter:meta-llama/llama-3.3-70b-instruct:free" for t in TAREFAS})
        self.assertFalse(self.doutor.precisa_modelo_local())

    def test_uma_tarefa_local_basta_para_precisar(self):
        chaves = {f"modelo_{t}": "openrouter:x" for t in TAREFAS}
        chaves["modelo_acoes"] = ""
        self.escrever(**chaves)
        self.assertTrue(self.doutor.precisa_modelo_local())

    def test_tarefa_local_desligada_nao_conta(self):
        chaves = {f"modelo_{t}": "openrouter:x" for t in TAREFAS}
        chaves["modelo_acoes"] = ""
        chaves["ia_acoes"] = "false"
        self.escrever(**chaves)
        self.assertFalse(self.doutor.precisa_modelo_local())

    def test_ia_desligada_nao_precisa_do_llama(self):
        self.escrever(ia="false")
        self.assertFalse(self.doutor.precisa_modelo_local())


if __name__ == "__main__":
    unittest.main()
