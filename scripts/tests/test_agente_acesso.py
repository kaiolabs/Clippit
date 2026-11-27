import unittest

from clippit_ia.agente import acesso

CODEX = {"comando": "codex", "agente": {"formato": "codex-app-server", "acessos": ["perguntar", "leitura", "total"],
                                        "terminal": True}}
SEM_TERMINAL = {"comando": "x", "agente": {"formato": "claude-controle", "acessos": ["leitura", "total"]}}


class AcessoTest(unittest.TestCase):
    def test_so_quem_tem_o_bloco_agente_tem_modo_agente(self):
        self.assertIsNone(acesso.descrever({"comando": "codex"}))
        self.assertIsNone(acesso.descrever(None))
        self.assertIsNone(acesso.descrever({"agente": {"acessos": ["total"]}}))  # sem `formato` não vale
        self.assertEqual(acesso.ids_oferecidos({"comando": "codex"}), [])

    def test_cada_programa_oferece_os_niveis_do_catalogo(self):
        self.assertEqual(acesso.ids_oferecidos(CODEX), ["perguntar", "leitura", "total"])
        self.assertEqual([a["id"] for a in acesso.descrever(CODEX)["acessos"]], ["perguntar", "leitura", "total"])

    def test_nivel_que_o_clippit_nao_conhece_e_ignorado(self):
        cli = {"agente": {"formato": "f", "acessos": ["perguntar", "inventado"]}}
        self.assertEqual(acesso.ids_oferecidos(cli), ["perguntar"])
        # Um catálogo sem nenhum nível conhecido ainda oferece o padrão.
        self.assertEqual(acesso.ids_oferecidos({"agente": {"formato": "f", "acessos": ["x"]}}), [acesso.PADRAO])

    def test_acesso_escolhido_vale_se_o_programa_oferece(self):
        self.assertEqual(acesso.acesso_valido("total", CODEX), "total")
        self.assertEqual(acesso.acesso_valido(" leitura ", CODEX), "leitura")

    def test_acesso_que_o_programa_nao_oferece_cai_no_padrao(self):
        self.assertEqual(acesso.acesso_valido("edicoes", CODEX), "perguntar")  # o Codex não tem
        self.assertEqual(acesso.acesso_valido("", CODEX), "perguntar")
        self.assertEqual(acesso.acesso_valido(None, CODEX), "perguntar")
        self.assertEqual(acesso.acesso_valido("lixo; rm -rf", CODEX), "perguntar")

    def test_sem_o_padrao_no_catalogo_vale_o_primeiro_nivel_oferecido(self):
        self.assertEqual(acesso.acesso_valido("", SEM_TERMINAL), "leitura")
        self.assertEqual(acesso.descrever(SEM_TERMINAL)["padrao"], "leitura")

    def test_o_acesso_total_e_o_unico_com_risco(self):
        risco = [i for i, a in acesso.ACESSOS.items() if a["risco"]]
        self.assertEqual(risco, [acesso.TOTAL])

    def test_terminal_so_vale_se_o_catalogo_diz_que_o_programa_sabe(self):
        self.assertEqual(acesso.modo_valido("terminal", CODEX), "terminal")
        self.assertEqual(acesso.modo_valido("terminal", SEM_TERMINAL), "conversa")
        self.assertEqual(acesso.modo_valido("terminal", {"comando": "codex"}), "conversa")
        self.assertEqual(acesso.modo_valido("", CODEX), "conversa")
        self.assertEqual(acesso.modo_valido("outro", CODEX), "conversa")

    def test_o_chat_le_acesso_e_modo_do_conf(self):
        self.assertEqual(acesso.escolha_do_chat({}, CODEX), ("perguntar", "conversa"))
        self.assertEqual(acesso.escolha_do_chat({"acesso_chat": "total", "modo_chat": "terminal"}, CODEX),
                         ("total", "terminal"))
        # Um valor que o programa não oferece (ou que sobrou de outro provedor) não vira permissão a mais.
        self.assertEqual(acesso.escolha_do_chat({"acesso_chat": "edicoes"}, CODEX), ("perguntar", "conversa"))
        self.assertEqual(acesso.escolha_do_chat({"acesso_chat": "total"}, None), ("perguntar", "conversa"))

    def test_o_painel_recebe_nome_texto_e_risco_de_cada_nivel(self):
        for item in acesso.descrever(CODEX)["acessos"]:
            self.assertTrue(item["nome"] and item["descricao"])
            self.assertIsInstance(item["risco"], bool)


if __name__ == "__main__":
    unittest.main()
