import json
import os
import sys
import tempfile
import time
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
                    "fonte_chave": str, "chave_mascara": str, "chave_url": str, "oauth": bool, "capacidades": dict,
                    "aviso": str, "experimental": bool, "personalizado": bool}
LIDO_EM_CLI = {"instalado": bool, "logado": bool, "comando": str, "caminho": str, "origem": str, "versao": str,
               "conta": str, "dica_login": str, "instalavel": bool, "instalar_comando": str, "docs_url": str}
# O modo agente (o programa usa as ferramentas dele no chat): None para quem não tem.
LIDO_EM_AGENTE = {"formato": str, "acessos": list, "padrao": str, "terminal": bool}
LIDO_EM_ACESSO = {"id": str, "nome": str, "descricao": str, "risco": bool}
LIDO_EM_MODELOS = {"provedor": str, "modelos": list, "total": int, "do_cache": bool, "apenas_sugeridos": bool}
LIDO_EM_MODELO = {"id": str, "nome": str, "contexto": (int, type(None)), "gratis": bool, "descricao": str,
                  "esforcos": list, "esforco_padrao": (str, type(None))}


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
            state_dir=os.path.join(self.tmp.name, "st"),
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
                    self.assertIn("agente", p)
                    if p["agente"] is not None:
                        self.confere(p["agente"], LIDO_EM_AGENTE)
                        self.assertTrue(p["agente"]["acessos"])
                        for acesso in p["agente"]["acessos"]:
                            self.confere(acesso, LIDO_EM_ACESSO)
                        self.assertIn(p["agente"]["padrao"], [a["id"] for a in p["agente"]["acessos"]])
                    if origem == "backend":
                        self.assertIn("esforco_padrao", p)
                        if p["agente"] is not None:
                            self.assertEqual(p["esforco_padrao"], dict(base.ESFORCO_PADRAO_CLI))
                        else:
                            self.assertEqual(p["esforco_padrao"], {})
                self.assertTrue(any(p["cli"] is not None for p in dados["provedores"]))
                self.assertTrue(any(p["agente"] is not None for p in dados["provedores"]))

    def test_apresentacao_do_chat_agente_conversa(self):
        for acesso, trecho in (
            ("perguntar", "Pede a sua aprovação"),
            ("leitura", "Só lê e consulta"),
            ("edicoes", "pasta pessoal"),
            ("total", "Acesso total"),
        ):
            with self.subTest(acesso=acesso):
                r = {"valido": True, "local": False, "ferramentas": True, "agente": True, "modo": "conversa",
                     "acesso": acesso, "completo": "Codex · gpt-6 · esforço Baixo", "provedor": "Codex"}
                texto = comandos._apresentacao_do_chat(r)
                self.assertIn("ferramentas dele", texto)
                self.assertIn(trecho, texto)
                self.assertIn("Ele lembra", texto)

    def test_apresentacao_do_chat_agente_terminal(self):
        r = {"valido": True, "local": False, "ferramentas": True, "agente": True, "modo": "terminal",
             "provedor": "Codex", "completo": "Codex · padrão"}
        texto = comandos._apresentacao_do_chat(r)
        self.assertIn("Abre o Codex num terminal", texto)

    def test_apresentacao_do_chat_nuvem_so_texto_inalterada(self):
        r = {"valido": True, "local": False, "agente": False, "ferramentas": False, "completo": "Nuvem · m1"}
        self.assertIn("só com texto", comandos._apresentacao_do_chat(r))

    def test_programas_com_agente_dizem_os_niveis_de_acesso(self):
        por_id = {p["id"]: p for p in comandos.provedores(self.cliente)["provedores"]}
        niveis = lambda pid: [a["id"] for a in por_id[pid]["agente"]["acessos"]]  # noqa: E731
        # O Codex não tem "aceitar edições"; os dois têm o automático (approve for me / modo auto).
        self.assertEqual(niveis("cli-codex"), ["perguntar", "leitura", "automatico", "total"])
        self.assertEqual(niveis("cli-claude"), ["perguntar", "leitura", "edicoes", "automatico", "total"])
        auto = {a["id"]: a for a in por_id["cli-codex"]["agente"]["acessos"]}["automatico"]
        self.assertEqual(auto["nome"], "Automático")
        self.assertFalse(auto["risco"])
        self.assertEqual(por_id["cli-codex"]["agente"]["padrao"], "perguntar")
        self.assertIsNone(por_id["openrouter"]["agente"])
        total = {a["id"]: a for a in por_id["cli-claude"]["agente"]["acessos"]}["total"]
        self.assertTrue(total["risco"])  # o acesso total aparece com o aviso de risco

    def test_chave_abreviada_para_a_tela(self):
        chave = "sk-proj-" + "Zq9" * 12 + "a1b2"
        self.seg.salvar(self.reg.obter("openai"), chave, permitir_arquivo=True)
        saida = comandos.provedores(self._cliente())
        por_id = {p["id"]: p for p in saida["provedores"]}
        self.assertEqual(por_id["openai"]["chave_mascara"], "sk-pro********a1b2")
        self.assertTrue(por_id["openai"]["tem_chave"])
        # Quem não tem chave, ou não usa chave, não ganha abreviação.
        self.assertEqual(por_id["openrouter"]["chave_mascara"], "")
        self.assertEqual(por_id["ollama"]["chave_mascara"], "")
        self.assertEqual(por_id["cli-claude"]["chave_mascara"], "")
        # A chave inteira nunca vai para o painel.
        self.assertNotIn(chave, json.dumps(saida))
        self.assertNotIn("Zq9" * 12, json.dumps(saida))

    def test_programas_dizem_se_o_clippit_sabe_instalar(self):
        saida = comandos.provedores(self.cliente)
        clis = {p["id"]: p["cli"] for p in saida["provedores"] if p["cli"] is not None}
        self.assertEqual(set(clis), {"cli-claude", "cli-codex"})
        self.assertTrue(clis["cli-claude"]["instalavel"])
        self.assertEqual(clis["cli-claude"]["instalar_comando"], "curl -fsSL https://claude.ai/install.sh | bash")
        self.assertEqual(clis["cli-codex"]["instalar_comando"], "curl -fsSL https://chatgpt.com/codex/install.sh | sh")
        for cli in clis.values():
            self.assertTrue(cli["docs_url"].startswith("https://"))
            self.assertTrue(cli["dica_login"])

    def test_status_do_programa_chega_ao_painel(self):
        self.cliente.criar_adaptador = lambda p: AdaptadorFalso(p, status={
            "instalado": True, "logado": True, "comando": "claude", "caminho": "/home/ana/.local/bin/claude",
            "origem": "~/.local/bin", "versao": "2.1.330", "conta": "claude.ai", "dica_login": "claude auth login"})
        cli = {p["id"]: p["cli"] for p in comandos.provedores(self.cliente)["provedores"] if p["cli"]}["cli-claude"]
        self.assertTrue(cli["instalado"] and cli["logado"])
        self.assertEqual((cli["comando"], cli["caminho"], cli["origem"], cli["versao"], cli["conta"]),
                         ("claude", "/home/ana/.local/bin/claude", "~/.local/bin", "2.1.330", "claude.ai"))

    def test_programa_que_falha_ao_dizer_o_status_aparece_como_nao_instalado(self):
        def quebra(p):
            raise RuntimeError("falhou")
        self.cliente.criar_adaptador = quebra
        cli = {p["id"]: p["cli"] for p in comandos.provedores(self.cliente)["provedores"] if p["cli"]}["cli-codex"]
        self.assertFalse(cli["instalado"])
        self.assertEqual(cli["caminho"], "")
        self.assertEqual(cli["comando"], "codex")

    def test_modelos_tem_o_que_o_painel_le(self):
        self.seg.salvar(self.reg.obter("openai"), "sk-x", permitir_arquivo=True)
        for origem, dados in (("backend", comandos.modelos(self.cliente, "openai")),
                              ("exemplo do painel", self.exemplo_do_painel("provedor_modelos.json")),
                              ("exemplo do Claude Code", self.exemplo_do_painel("provedor_modelos_cli.json")),
                              ("exemplo do Codex", self.exemplo_do_painel("provedor_modelos_codex.json"))):
            with self.subTest(origem):
                self.confere(dados, LIDO_EM_MODELOS)
                self.assertTrue(dados["modelos"])
                for m in dados["modelos"]:
                    self.confere(m, LIDO_EM_MODELO)
                    self.assertTrue(all(isinstance(n, str) for n in m["esforcos"]), m["id"])

    def test_esforcos_do_programa_chegam_ao_painel(self):
        modelos = [base.modelo_info("padrao", nome="Padrão da assinatura", esforcos=["low", "high"]),
                   base.modelo_info("gpt-6-luna", nome="GPT-6-Luna", descricao="Rápido",
                                    esforcos=["low", "medium", "high"], esforco_padrao="medium")]
        self.cliente.criar_adaptador = lambda p: AdaptadorFalso(p, modelos=modelos)
        out = comandos.modelos(self.cliente, "cli-codex")
        por_id = {m["id"]: m for m in out["modelos"]}
        self.assertEqual(por_id["padrao"]["esforcos"], ["low", "high"])
        self.assertEqual((por_id["gpt-6-luna"]["esforcos"], por_id["gpt-6-luna"]["esforco_padrao"],
                          por_id["gpt-6-luna"]["descricao"]), (["low", "medium", "high"], "medium", "Rápido"))

    def test_cache_de_uma_versao_antiga_nao_esconde_a_lista_nova(self):
        # Guardado há um minuto, mas por uma versão que não sabia de esforço: não vale (sem a marca de formato).
        caminho = os.path.join(self.cache_dir, "modelos-cli-claude.json")
        with open(caminho, "w", encoding="utf-8") as f:
            json.dump({"quando": time.time() - 60, "modelos": [base.modelo_info("sonnet", nome="Sonnet")]}, f)
        novos = [base.modelo_info("opus", nome="Opus 5.5", esforcos=["low", "high"])]
        self.cliente.criar_adaptador = lambda p: AdaptadorFalso(p, modelos=novos)
        out = comandos.modelos(self.cliente, "cli-claude")
        self.assertFalse(out["do_cache"])
        self.assertEqual([m["id"] for m in out["modelos"]], ["opus"])
        # A lista nova é guardada com a marca, e a seguinte vem do cache.
        with open(caminho, encoding="utf-8") as f:
            self.assertEqual(json.load(f)["formato"], 2)
        self.assertTrue(comandos.modelos(self.cliente, "cli-claude")["do_cache"])

    def test_programa_que_nao_respondeu_mostra_os_sugeridos_com_nome_legivel(self):
        def quebra(p):
            raise erros.ErroServidor("Não consegui perguntar ao Claude Code quais modelos a sua conta tem.",
                                     provedor=p.id)
        self.cliente.criar_adaptador = quebra
        out = comandos.modelos(self.cliente, "cli-claude")
        self.assertTrue(out["apenas_sugeridos"])
        self.assertIn("Não consegui perguntar", out["erro"])
        nomes = {m["id"]: m["nome"] for m in out["modelos"]}
        self.assertEqual(nomes["padrao"], "Padrão da assinatura")
        self.assertEqual(nomes["opus"], "Opus (mais recente)")
        self.assertEqual([m["id"] for m in out["modelos"]][:2], ["padrao", "opus"])  # na ordem do catálogo

    def test_modelos_sem_chave(self):
        out = comandos.modelos(self.cliente, "openai")
        self.assertTrue(out["apenas_sugeridos"])
        self.assertIn("Salve a chave", out["erro"])

    def test_sugeridos_sem_chave_ficam_na_ordem_do_catalogo(self):
        sugeridos = list((self.reg.obter("groq").modelos or {}).get("sugeridos") or [])
        self.assertNotEqual(sugeridos, sorted(sugeridos), "o teste só vale se o catálogo não estiver em ordem alfabética")
        out = comandos.modelos(self.cliente, "groq")
        self.assertTrue(out["apenas_sugeridos"])
        self.assertEqual([m["id"] for m in out["modelos"]], sugeridos)

    def test_modelos_do_programa_da_assinatura_ficam_na_ordem_escolhida(self):
        # O padrão da assinatura vem antes dos outros, não depois do "H" de Haiku.
        escolhidos = [base.modelo_info("padrao", nome="Padrão da assinatura"),
                      base.modelo_info("sonnet", nome="Sonnet"), base.modelo_info("haiku", nome="Haiku")]
        self.cliente.criar_adaptador = lambda p: AdaptadorFalso(p, modelos=escolhidos)
        out = comandos.modelos(self.cliente, "cli-claude")
        self.assertEqual([m["id"] for m in out["modelos"]], ["padrao", "sonnet", "haiku"])

    def test_lista_longa_do_provedor_sai_em_ordem_alfabetica(self):
        self.seg.salvar(self.reg.obter("openai"), "sk-x", permitir_arquivo=True)
        desordenados = [base.modelo_info("z1", nome="Zeta"), base.modelo_info("a1", nome="Alpha"),
                        base.modelo_info("m1", nome="Mu")]
        self.cliente.criar_adaptador = lambda p: AdaptadorFalso(p, modelos=desordenados)
        out = comandos.modelos(self.cliente, "openai")
        self.assertEqual([m["id"] for m in out["modelos"]], ["a1", "m1", "z1"])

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


class ProvedorContaTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.bin = os.path.join(self.tmp.name, "bin")
        os.makedirs(self.bin)
        self.state = os.path.join(self.tmp.name, "state")
        self.reg = registro.carregar(self.tmp.name, "http://127.0.0.1:1")
        self._cliente_base = SimpleNamespace(
            registro=self.reg,
            state_dir=self.state,
            config_dir=self.tmp.name,
            _ambiente={"PATH": self.bin},
            _home=self.tmp.name,
        )

    def _fake_codex(self):
        from tests.test_agente_util import FAKE_CODEX

        caminho = os.path.join(self.bin, "codex")
        with open(caminho, "w", encoding="utf-8") as f:
            f.write(f"#!/bin/sh\nexec \"{sys.executable}\" \"{FAKE_CODEX}\" \"$@\"\n")
        os.chmod(caminho, 0o755)

    def test_desconhecido(self):
        out = comandos.provedor_conta(self._cliente_base, "fantasma")
        self.assertEqual(out["erro"], "Este provedor não informa conta.")

    def test_codex_ao_vivo(self):
        self._fake_codex()
        env = dict(os.environ)
        env["CLIPPIT_FAKE_CENARIO"] = "conta_ok"
        self._cliente_base._ambiente = {**env, "PATH": self.bin}
        out = comandos.provedor_conta(self._cliente_base, "cli-codex")
        self.assertEqual(out["erro"], "")
        self.assertTrue(out["logado"])
        self.assertIn("***", out["conta"])
        self.assertEqual(out["origem"], "ao vivo")

    def test_codex_falha_usa_cache(self):
        from clippit_ia.agente import limites as cache_limites

        limites = [{"id": "primaria", "nome": "Janela", "usado_pct": 10.0, "reinicia_em": None, "janela_min": 300}]
        cache_limites.gravar(self.state, "cli-codex", limites, plano="Plus", agora=1000.0)
        self._cliente_base._ambiente = {"PATH": "/caminho/sem/codex"}
        out = comandos.provedor_conta(self._cliente_base, "cli-codex")
        self.assertEqual(out["erro"], "O Codex não está instalado.")
        self._fake_codex()
        self._cliente_base._ambiente = {**dict(os.environ), "PATH": self.bin, "CLIPPIT_FAKE_CENARIO": "conta_erro"}
        out2 = comandos.provedor_conta(self._cliente_base, "cli-codex")
        self.assertEqual(out2["erro"], "")
        self.assertEqual(out2["origem"], "último pedido")
        self.assertEqual(len(out2["limites"]), 1)

    def test_claude_limites_do_cache(self):
        from clippit_ia.agente import limites as cache_limites
        from unittest import mock

        caminho = os.path.join(self.bin, "claude")
        with open(caminho, "w", encoding="utf-8") as f:
            f.write("#!/bin/sh\nexit 0\n")
        os.chmod(caminho, 0o755)
        cache_limites.gravar(self.state, "cli-claude", [{"id": "primaria", "nome": "Semana",
                                                         "usado_pct": 5.0, "reinicia_em": 9, "janela_min": 10080}],
                             agora=50.0)
        retorno = {"logado": True, "plano": "Pro", "erro": "", "conta": "", "limites": []}
        with mock.patch("clippit_ia.agente.conta_claude.ler_conta_claude", return_value=retorno):
            out = comandos.provedor_conta(self._cliente_base, "cli-claude")
        self.assertTrue(out["logado"])
        self.assertEqual(out["conta"], "")
        self.assertEqual(out["origem"], "último pedido")
        self.assertEqual(len(out["limites"]), 1)


class TextoUsoTest(unittest.TestCase):
    def test_mostra_cada_janela_com_o_nome_curto(self):
        limites = [
            {"id": "a", "nome": "x", "usado_pct": 42.4, "reinicia_em": 2000, "janela_min": 300},
            {"id": "b", "nome": "y", "usado_pct": 31.0, "reinicia_em": 2000, "janela_min": 10080},
        ]
        self.assertEqual(comandos.texto_uso(limites, 1000), "limite 5 h: 42% · semana: 31%")

    def test_janela_de_30_dias(self):
        limites = [{"id": "a", "nome": "x", "usado_pct": 38, "reinicia_em": 2000, "janela_min": 43200}]
        self.assertEqual(comandos.texto_uso(limites, 1000), "limite 30 d: 38%")

    def test_janela_que_ja_reiniciou_e_sem_porcentagem_ficam_de_fora(self):
        limites = [
            {"id": "a", "nome": "x", "usado_pct": 90, "reinicia_em": 500, "janela_min": 300},
            {"id": "b", "nome": "y", "usado_pct": None, "reinicia_em": 2000, "janela_min": 10080},
        ]
        self.assertEqual(comandos.texto_uso(limites, 1000), "")

    def test_limites_para_as_barrinhas(self):
        limites = [
            {"id": "a", "nome": "x", "usado_pct": 42.4, "reinicia_em": 2000, "janela_min": 300},
            {"id": "b", "nome": "y", "usado_pct": 31.0, "reinicia_em": 9000, "janela_min": 10080},
            {"id": "c", "nome": "z", "usado_pct": 38, "reinicia_em": 9000, "janela_min": 43200},
            {"id": "d", "nome": "velha", "usado_pct": 90, "reinicia_em": 500, "janela_min": 300},
            {"id": "e", "nome": "sem número", "usado_pct": None, "reinicia_em": 9000, "janela_min": 60},
        ]
        self.assertEqual(comandos.limites_uso(limites, 1000), [
            {"nome": "5h", "usado_pct": 42, "reinicia_em": 2000},
            {"nome": "sem", "usado_pct": 31, "reinicia_em": 9000},
            {"nome": "30d", "usado_pct": 38, "reinicia_em": 9000},
        ])
        self.assertEqual(comandos.limites_uso(None, 1000), [])

    def test_sem_limites_nao_inventa_nada(self):
        self.assertEqual(comandos.texto_uso([], 1000), "")
        self.assertEqual(comandos.texto_uso(None, 1000), "")


if __name__ == "__main__":
    unittest.main()