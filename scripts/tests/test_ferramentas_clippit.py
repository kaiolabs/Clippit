"""A tabela das ferramentas do Clippit que o agente do chat usa pelo MCP, e o que cada nível de acesso deixa."""

import unittest

from clippit_ia import ferramentas_clippit as f
from tests.test_correct_status import carregar_correct


class TabelaTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.correct = carregar_correct()

    def test_toda_ferramenta_do_registro_tem_classe_ou_esta_fora_de_proposito(self):
        registro = set(self.correct.TOOLS)
        classificadas = set(f.CLASSES)
        self.assertEqual(registro - classificadas - f.FORA_DO_MCP, set(),
                         "ferramenta nova sem classe: ponha em CLASSES (ferramentas_clippit.py) ou em FORA_DO_MCP")
        self.assertEqual(classificadas - registro, set(), "a tabela cita ferramenta que não existe mais")
        self.assertEqual(classificadas & f.FORA_DO_MCP, set())

    def test_classes_sao_so_as_tres(self):
        self.assertEqual(set(f.CLASSES.values()), {f.LEITURA, f.INTERFACE, f.CONFIRMA})

    def test_as_que_o_clippit_entrega_ao_rodar_sao_as_que_pedem_confirmacao(self):
        # Quem devolve AGUARDANDO_CONFIRMACAO (PENDING) passa pelo Rodar da tela: é a classe `confirma`.
        self.assertEqual({n for n, c in f.CLASSES.items() if c == f.CONFIRMA},
                         {"organizar_arquivos", "tarefa_longa", "encerrar_programa"})

    def test_o_shell_do_agente_nao_e_duplicado_pelo_clippit(self):
        self.assertFalse(f.exposta("executar_comando"))
        self.assertFalse(f.exposta("traduzir"))
        self.assertIsNone(f.classe("nao_existe"))
        self.assertIsNone(f.classe(None))

    def test_somente_leitura_vira_a_dica_do_mcp(self):
        self.assertTrue(f.somente_leitura("processos"))
        self.assertFalse(f.somente_leitura("janelas"))
        self.assertFalse(f.somente_leitura("organizar_arquivos"))
        self.assertFalse(f.somente_leitura("nao_existe"))

    def test_nome_do_claude_code(self):
        self.assertEqual(f.nome_qualificado("processos"), "mcp__clippit__processos")


class NiveisTest(unittest.TestCase):
    def test_em_todos_os_niveis_menos_so_ler_tudo_e_oferecido(self):
        for nivel in ("perguntar", "edicoes", "automatico", "total", "", None, "qualquer"):
            self.assertEqual(sorted(f.oferecidas(nivel)), sorted(f.CLASSES), nivel)

    def test_so_ler_oferece_leitura_e_as_mistas(self):
        ofertas = set(f.oferecidas("leitura"))
        for nome, c in f.CLASSES.items():
            if c == f.LEITURA:
                self.assertIn(nome, ofertas)
        for nome in f.ACOES_DE_LEITURA:
            self.assertIn(nome, ofertas)
        for nome in ("escrever_no_campo", "abrir", "organizar_arquivos", "tarefa_longa", "encerrar_programa",
                     "modo_de_energia", "criar_snippet", "lembrete", "converter_arquivos", "abrir_projeto"):
            self.assertNotIn(nome, ofertas, nome)

    def test_as_mistas_so_leem_no_so_ler(self):
        self.assertEqual(f.recusa("janelas", {"acao": "listar"}, "leitura"), "")
        self.assertEqual(f.recusa("janelas", {}, "leitura"), "")
        self.assertEqual(f.recusa("controles", {"acao": "estado"}, "leitura"), "")
        self.assertEqual(f.recusa("notas", {"acao": "Listar"}, "leitura"), "")
        self.assertEqual(f.recusa("tarefas", {"acao": "ver", "id": "3"}, "leitura"), "")
        self.assertEqual(f.recusa("lembretes", {}, "leitura"), "")
        self.assertEqual(f.recusa("historico_copiados", {"busca": "cpf"}, "leitura"), "")
        for nome, args in (("janelas", {"acao": "fechar", "alvo": "Chrome"}), ("controles", {"acao": "volume", "valor": "0"}),
                           ("notas", {"acao": "apagar", "id": "1"}), ("tarefas", {"acao": "parar", "id": "3"}),
                           ("lembretes", {"cancelar": "agua"}), ("historico_copiados", {"copiar_id": "9"})):
            texto = f.recusa(nome, args, "leitura")
            self.assertIn("Só ler", texto, nome)

    def test_o_que_so_mexe_e_recusado_no_so_ler_e_liberado_nos_outros(self):
        self.assertIn("Só ler", f.recusa("escrever_no_campo", {"texto": "oi"}, "leitura"))
        self.assertEqual(f.recusa("escrever_no_campo", {"texto": "oi"}, "perguntar"), "")
        self.assertEqual(f.recusa("organizar_arquivos", {}, "automatico"), "")
        self.assertEqual(f.recusa("processos", {}, "leitura"), "")

    def test_ferramenta_que_nao_existe_e_recusada_em_qualquer_nivel(self):
        for nivel in ("leitura", "perguntar", "total"):
            self.assertIn("não existe", f.recusa("executar_comando", {}, nivel))

    def test_liberadas_sao_as_oferecidas(self):
        self.assertEqual(set(f.liberadas("perguntar")), set(f.CLASSES))
        self.assertEqual(set(f.liberadas("leitura")), set(f.oferecidas("leitura")))
        self.assertIsInstance(f.liberadas("total"), tuple)


if __name__ == "__main__":
    unittest.main()
