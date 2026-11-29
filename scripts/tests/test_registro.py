import json
import os
import tempfile
import unittest

from clippit_ia import erros, registro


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

    def drop_in(self, nome, dados):
        prov_dir = os.path.join(self.config_dir, "provedores.d")
        os.makedirs(prov_dir, exist_ok=True)
        with open(os.path.join(prov_dir, nome), "w") as f:
            json.dump(dados, f)

    def test_nuvem_false_com_endereco_da_internet_conta_como_nuvem(self):
        self.drop_in("meu.json", {"id": "meu", "nome": "Meu", "protocolo": "openai",
                                  "base_url": "https://ia.exemplo.com/v1", "nuvem": False})
        self.drop_in("openrouter.json", {"id": "openrouter", "nuvem": False})  # sobre um embutido
        r = registro.carregar(self.config_dir, self.url)
        self.assertTrue(r.obter("meu").nuvem)
        self.assertTrue(r.obter("openrouter").nuvem)
        self.assertEqual(sum("nuvem: false ignorado" in a for a in r.avisos), 2)

    def test_nuvem_false_vale_para_este_computador_e_a_rede_local(self):
        for pid, url in (("casa", "http://192.168.1.10:8080/v1"), ("aqui", "http://localhost:11434/v1")):
            self.drop_in(f"{pid}.json", {"id": pid, "nome": pid, "protocolo": "openai", "base_url": url,
                                         "nuvem": False})
        r = registro.carregar(self.config_dir, self.url)
        self.assertFalse(r.obter("casa").nuvem)
        self.assertFalse(r.obter("aqui").nuvem)
        self.assertEqual(r.avisos, [])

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

    def test_cabecalho_reservado_gera_aviso(self):
        prov_dir = os.path.join(self.config_dir, "provedores.d")
        os.makedirs(prov_dir)
        dados = {
            "id": "cabeca",
            "nome": "Cabeca",
            "protocolo": "openai",
            "base_url": "http://127.0.0.1:9/v1",
            "auth": {"tipo": "nenhuma"},
            "cabecalhos": {"Host": "evil", "X-Ok": "sim", "Quebra": "a\nb"},
        }
        with open(os.path.join(prov_dir, "cabeca.json"), "w", encoding="utf-8") as f:
            json.dump(dados, f)
        r = registro.carregar(self.config_dir, self.url)
        p = r.obter("cabeca")
        self.assertEqual(p.cabecalhos, {"X-Ok": "sim"})
        self.assertTrue(any("cabeçalho" in a.lower() for a in r.avisos))

    def test_json_grande_demais_e_ignorado(self):
        prov_dir = os.path.join(self.config_dir, "provedores.d")
        os.makedirs(prov_dir)
        caminho = os.path.join(prov_dir, "gigante.json")
        with open(caminho, "wb") as f:
            f.write(b" " * (1 << 20) + b'{"id":"gig","nome":"G","protocolo":"openai","base_url":"http://127.0.0.1:1/v1"}')
        r = registro.carregar(self.config_dir, self.url)
        self.assertIsNone(r.obter("gig"))
        self.assertTrue(any("grande demais" in a for a in r.avisos))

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

        alvo = registro.parse_ref("OPENAI:gpt-4o", r)
        self.assertEqual(alvo.provedor.id, "openai")
        self.assertEqual(alvo.modelo, "gpt-4o")

        alvo = registro.parse_ref("Qwen3:4B.gguf", r)
        self.assertTrue(alvo.local)
        alvo = registro.parse_ref("openrouter:foo:free", r)
        self.assertEqual((alvo.provedor.id, alvo.modelo), ("openrouter", "foo:free"))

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

    def test_endereco_http_da_internet_e_recusado_com_o_nome_do_provedor(self):
        with self.assertRaises(erros.ErroConfiguracao) as ctx:
            registro.adicionar_personalizado(self.config_dir, {
                "nome": "Ruim",
                "base_url": "http://exemplo.com/v1",
            })
        self.assertTrue(str(ctx.exception).startswith("Ruim precisa de https"), str(ctx.exception))
        self.assertFalse(os.path.exists(os.path.join(self.config_dir, "provedores.d", "ruim.json")))

    def test_nome_e_endereco_vazios_pedem_o_que_falta(self):
        with self.assertRaises(erros.ErroConfiguracao) as ctx:
            registro.adicionar_personalizado(self.config_dir, {"nome": "  ", "base_url": "http://127.0.0.1:1/v1"})
        self.assertEqual(str(ctx.exception), "Informe o nome do provedor.")
        with self.assertRaises(erros.ErroConfiguracao) as ctx:
            registro.adicionar_personalizado(self.config_dir, {"nome": "Casa", "base_url": "  "})
        self.assertTrue(str(ctx.exception).startswith("Informe o endereço do provedor"), str(ctx.exception))
        self.assertFalse(os.path.exists(os.path.join(self.config_dir, "provedores.d", "casa.json")))

    def test_nao_remove_embutido(self):
        with self.assertRaises(erros.ErroConfiguracao):
            registro.remover_personalizado(self.config_dir, "openai")

    def test_nao_remove_o_local(self):
        with self.assertRaises(erros.ErroConfiguracao) as ctx:
            registro.remover_personalizado(self.config_dir, "local")
        self.assertIn("embutido", str(ctx.exception))

    def test_registro_sem_servidor_local_so_serve_para_consultar(self):
        reg = registro.carregar(self.config_dir)
        self.assertIsNotNone(reg.obter("openai"))
        self.assertIsNone(reg.obter("fantasma"))
        with self.assertRaises(erros.ErroConfiguracao):
            reg.local()


if __name__ == "__main__":
    unittest.main()