import json
import os
import tempfile
import unittest
from types import SimpleNamespace
from clippit_ia import base, erros, comandos, registro, segredos, guarda

# Respostas de exemplo que os testes do painel (Rust) também leem: o contrato entre os dois lados.
FIXTURES_DO_PAINEL = os.path.join(os.path.dirname(__file__), "..", "..", "crates", "clippit-dashboard", "tests",
                                  "fixtures")

# O que crates/clippit-dashboard/src/ui/{provedores,ia_ref}.rs lê de cada resposta, com o tipo.
LIDO_EM_PROVEDORES = {"nuvem": bool, "limite_dia": int, "fallback_local": bool, "negar_coleta": bool,
                      "uso_hoje": dict, "provedores": list, "avisos": list}
LIDO_EM_USO = {"pedidos": int, "tokens_entrada": int, "tokens_saida": int}
LIDO_EM_PROVEDOR = {"id": str, "nome": str, "descricao": str, "nuvem": bool, "precisa_chave": bool, "tem_chave": bool,
                    "chave_url": str, "oauth": bool, "capacidades": dict, "aviso": str, "experimental": bool,
                    "personalizado": bool}
LIDO_EM_CLI = {"instalado": bool, "logado": bool, "comando": str, "dica_login": str}
LIDO_EM_MODELOS = {"provedor": str, "modelos": list, "total": int, "do_cache": bool, "apenas_sugeridos": bool}
LIDO_EM_MODELO = {"id": str, "nome": str, "contexto": (int, type(None)), "gratis": bool}


class AdaptadorFalso(base.Adaptador):
    def __init__(self, provedor, chave=None, modelos=None, testar_ok=True, status=None):
        super().__init__(provedor, chave)
        self._modelos = modelos or []
        self._testar_ok = testar_ok
        self._status = status

    def listar_modelos(self, timeout=15):
        return self._modelos

    def testar(self, timeout=15):
        return base.teste(self._testar_ok, "ok" if self._testar_ok else "falhou")

    def status(self):
        return self._status


class ComandosTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.config_dir = self.tmp.name
        self.cache_dir = os.path.join(self.tmp.name, "cache")
        os.makedirs(self.cache_dir)
        self.reg = registro.carregar(self.config_dir, "http://127.0.0.1:18089")
        self.seg = segredos.Segredos(self.config_dir, executar=self._executar)
        self.g = guarda.Guarda(lambda: {"nuvem": "false"}, os.path.join(self.tmp.name, "st"))
        self.tarefas = {
            "corretor": {"nome": "Corretor", "rapida": True},
            "chat": {"nome": "Chat", "rapida": False},
        }
        self.cfg = {"modelo_chat": "openrouter:meta-llama/llama-3.3-70b-instruct:free"}
        self.cliente = self._cliente()

    def tearDown(self):
        self.tmp.cleanup()

    def _executar(self, cmd, **kw):
        if cmd[0] == "secret-tool" and cmd[1] == "lookup" and cmd[-1] == "__teste__":
            return SimpleNamespace(returncode=1, stdout="", stderr="")
        return SimpleNamespace(returncode=1, stdout="", stderr="")

    def _cliente(self):
        return SimpleNamespace(
            registro=self.reg,
            segredos=self.seg,
            guarda=self.g,
            carregar_config=lambda: dict(self.cfg),
            config_dir=self.config_dir,
            cache_dir=self.cache_dir,
            tarefas=self.tarefas,
            recarregar_registro=lambda: None,
            criar_adaptador=lambda p: AdaptadorFalso(
                p,
                chave=self.seg.ler(p),
                modelos=[base.modelo_info("m1", nome="Alpha"), base.modelo_info("m2", nome="Beta", gratis=True)],
                status={"instalado": True, "logado": False, "comando": p.cli.get("comando")},
            ),
        )

    def test_provedores_estrutura(self):
        out = comandos.provedores(self.cliente)
        self.assertFalse(out["nuvem"])
        self.assertEqual(out["escolhas"]["chat"], self.cfg["modelo_chat"])
        ids = [p["id"] for p in out["provedores"]]
        self.assertIn("openrouter", ids)
        self.assertNotIn("local", ids)
        self.assertTrue(out["tarefas"])

    def confere(self, dados, esperado):
        """Cada campo existe e tem exatamente o tipo (bool não passa por int)."""
        for campo, tipos in esperado.items():
            self.assertIn(campo, dados)
            tipos = tipos if isinstance(tipos, tuple) else (tipos,)
            self.assertIn(type(dados[campo]), tipos, f"{campo}: {dados[campo]!r}")

    def exemplo_do_painel(self, nome):
        with open(os.path.join(FIXTURES_DO_PAINEL, nome), encoding="utf-8") as f:
            return json.load(f)

    def test_provedores_tem_o_que_o_painel_le(self):
        for origem, dados in (("backend", comandos.provedores(self.cliente)),
                              ("exemplo do painel", self.exemplo_do_painel("provedores.json"))):
            with self.subTest(origem):
                self.confere(dados, LIDO_EM_PROVEDORES)
                self.confere(dados["uso_hoje"], LIDO_EM_USO)
                self.assertTrue(dados["provedores"])
                for p in dados["provedores"]:
                    self.confere(p, LIDO_EM_PROVEDOR)
                    if p["cli"] is not None:
                        self.confere(p["cli"], LIDO_EM_CLI)
                self.assertTrue(any(p["cli"] is not None for p in dados["provedores"]))

    def test_modelos_tem_o_que_o_painel_le(self):
        self.seg.salvar(self.reg.obter("openai"), "sk-x", permitir_arquivo=True)
        for origem, dados in (("backend", comandos.modelos(self.cliente, "openai")),
                              ("exemplo do painel", self.exemplo_do_painel("provedor_modelos.json"))):
            with self.subTest(origem):
                self.confere(dados, LIDO_EM_MODELOS)
                self.assertTrue(dados["modelos"])
                for m in dados["modelos"]:
                    self.confere(m, LIDO_EM_MODELO)

    def test_modelos_sem_chave(self):
        out = comandos.modelos(self.cliente, "openai")
        self.assertTrue(out["apenas_sugeridos"])
        self.assertIn("Salve a chave", out["erro"])

    def test_modelos_com_chave_e_filtro(self):
        p = self.reg.obter("openai")
        self.seg.salvar(p, "sk-x", permitir_arquivo=True)
        out = comandos.modelos(self.cliente, "openai", gratis=True)
        self.assertEqual(out["total"], 1)
        self.assertEqual(out["modelos"][0]["id"], "m2")

    def test_modelos_cache(self):
        p = self.reg.obter("groq")
        self.seg.salvar(p, "k", permitir_arquivo=True)
        c = self._cliente()
        out1 = comandos.modelos(c, "groq")
        self.assertFalse(out1["do_cache"])
        out2 = comandos.modelos(c, "groq")
        self.assertTrue(out2["do_cache"])

    def test_modelos_erro_com_cache_velho(self):
        caminho = os.path.join(self.cache_dir, "modelos-openai.json")
        with open(caminho, "w") as f:
            json.dump({"quando": 0, "modelos": [base.modelo_info("velho")]}, f)
        p = self.reg.obter("openai")
        self.seg.salvar(p, "k", permitir_arquivo=True)

        def criar(prov):
            if prov.id == "openai":
                raise erros.ErroProvedor("falhou rede", provedor="openai")
            return AdaptadorFalso(prov)

        c = self._cliente()
        c.criar_adaptador = criar
        out = comandos.modelos(c, "openai")
        self.assertTrue(out["do_cache"])
        self.assertEqual(out["modelos"][0]["id"], "velho")

    def test_testar(self):
        out = comandos.testar(self.cliente, "ollama")
        self.assertTrue(out["ok"])
        out = comandos.testar(self.cliente, "fantasma")
        self.assertFalse(out["ok"])

    def test_salvar_e_apagar_chave(self):
        out = comandos.salvar_chave(self.cliente, "openai", "sk-abc", permitir_arquivo=True)
        self.assertTrue(out["ok"])
        out = comandos.apagar_chave(self.cliente, "openai")
        self.assertTrue(out["ok"])

    def test_adicionar_provedor(self):
        c = self._cliente()
        c.recarregar_registro = lambda: setattr(c, "registro", registro.carregar(self.config_dir, "http://127.0.0.1:18089"))
        out = comandos.adicionar(c, {
            "nome": "Casa",
            "base_url": "http://127.0.0.1:8000/v1",
            "precisa_chave": False,
        })
        self.assertTrue(out["ok"])
        self.assertEqual(out["id"], "casa")

    def test_remover_provedor(self):
        registro.adicionar_personalizado(self.config_dir, {
            "id": "tmp-p",
            "nome": "Tmp",
            "base_url": "http://127.0.0.1:1/v1",
            "precisa_chave": False,
        })
        c = self._cliente()
        c.registro = registro.carregar(self.config_dir, "http://127.0.0.1:18089")
        c.recarregar_registro = lambda: setattr(c, "registro", registro.carregar(self.config_dir, "http://127.0.0.1:18089"))
        out = comandos.remover(c, "tmp-p")
        self.assertTrue(out["ok"])


if __name__ == "__main__":
    unittest.main()