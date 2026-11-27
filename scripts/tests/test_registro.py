import json
import os
import tempfile
import unittest

from clippit_ia import base, erros, registro


class RegistroTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.config_dir = self.tmp.name
        self.url = "http://127.0.0.1:18089"

    def tearDown(self):
        self.tmp.cleanup()

    def test_carrega_embutidos(self):
        r = registro.carregar(self.config_dir, self.url)
        self.assertIsNotNone(r.obter("openrouter"))
        self.assertEqual(r.obter("local").id, "local")
        self.assertEqual(len(r.todos()), 12)
        self.assertFalse(r.local().nuvem)
        self.assertTrue(r.local().compat.get("extras_locais"))

    def test_personalizado_em_provedores_d(self):
        prov_dir = os.path.join(self.config_dir, "provedores.d")
        os.makedirs(prov_dir)
        dados = {
            "id": "meu-servidor",
            "nome": "Meu Servidor",
            "protocolo": "openai",
            "base_url": "http://192.168.1.10:8080/v1",
            "auth": {"tipo": "nenhuma"},
        }
        with open(os.path.join(prov_dir, "meu-servidor.json"), "w") as f:
            json.dump(dados, f)
        r = registro.carregar(self.config_dir, self.url)
        p = r.obter("meu-servidor")
        self.assertTrue(p.personalizado)
        self.assertFalse(p.nuvem)

    def test_sobrescreve_embutido_sem_personalizado(self):
        prov_dir = os.path.join(self.config_dir, "provedores.d")
        os.makedirs(prov_dir)
        with open(os.path.join(prov_dir, "groq.json"), "w") as f:
            json.dump({"id": "groq", "descricao": "Minha desc"}, f)
        r = registro.carregar(self.config_dir, self.url)
        self.assertEqual(r.obter("groq").descricao, "Minha desc")
        self.assertFalse(r.obter("groq").personalizado)

    def test_ignora_id_local_com_aviso(self):
        prov_dir = os.path.join(self.config_dir, "provedores.d")
        os.makedirs(prov_dir)
        with open(os.path.join(prov_dir, "x.json"), "w") as f:
            json.dump({"id": "local", "nome": "X", "protocolo": "openai"}, f)
        r = registro.carregar(self.config_dir, self.url)
        self.assertTrue(any("reservado" in a for a in r.avisos))

    def test_json_quebrado_gera_aviso(self):
        prov_dir = os.path.join(self.config_dir, "provedores.d")
        os.makedirs(prov_dir)
        with open(os.path.join(prov_dir, "ruim.json"), "w") as f:
            f.write("{ não é json")
        r = registro.carregar(self.config_dir, self.url)
        self.assertTrue(r.avisos)

    def test_parse_ref(self):
        r = registro.carregar(self.config_dir, self.url)
        alvo = registro.parse_ref("", r)
        self.assertTrue(alvo.local)
        self.assertEqual(alvo.modelo, "")

        alvo = registro.parse_ref("openrouter:modelo-a|modelo-b", r)
        self.assertEqual(alvo.provedor.id, "openrouter")
        self.assertEqual(alvo.modelo, "modelo-a")
        self.assertEqual(alvo.alternativos, ["modelo-b"])

        alvo = registro.parse_ref("~/modelos/x.gguf", r)
        self.assertTrue(alvo.local)
        self.assertIn("modelos", alvo.modelo)

        alvo = registro.parse_ref("/opt/model.gguf", r)
        self.assertTrue(alvo.local)

        alvo = registro.parse_ref("modelo-antigo.gguf", r)
        self.assertTrue(alvo.local)

        with self.assertRaises(erros.ErroConfiguracao):
            registro.parse_ref("fantasma:modelo", r)

        with self.assertRaises(erros.ErroConfiguracao):
            registro.parse_ref("openrouter:", r)

    def test_formatar_ref(self):
        self.assertEqual(registro.formatar_ref("local", "/x"), "/x")
        self.assertEqual(registro.formatar_ref("openrouter", "m"), "openrouter:m")
        self.assertEqual(registro.formatar_ref("openrouter", "m", ["b"]), "openrouter:m|b")

    def test_adicionar_e_remover_personalizado(self):
        p = registro.adicionar_personalizado(self.config_dir, {
            "nome": "Proxy Casa",
            "base_url": "http://127.0.0.1:9999/v1",
            "precisa_chave": False,
        })
        self.assertEqual(p.id, "proxy-casa")
        self.assertTrue(os.path.isfile(os.path.join(self.config_dir, "provedores.d", "proxy-casa.json")))
        registro.remover_personalizado(self.config_dir, "proxy-casa")
        r = registro.carregar(self.config_dir, self.url)
        self.assertIsNone(r.obter("proxy-casa"))

    def test_nao_remove_embutido(self):
        with self.assertRaises(erros.ErroConfiguracao):
            registro.remover_personalizado(self.config_dir, "openai")


if __name__ == "__main__":
    unittest.main()