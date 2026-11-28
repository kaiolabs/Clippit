"""O clippit-correct de ponta a ponta: o servidor de verdade (outro processo), um provedor falso na nuvem e
nenhum modelo local. Cobre o roteamento por tarefa, a guarda da nuvem e o contrato de erro que o doutor e a
extensão usam (HTTP 502 + "[IA] motivo")."""

import json
import os
import re
import socket
import subprocess
import sys
import tempfile
import unittest

from .servidor_falso import ServidorFalso, erro_resp, json_resp, sse_resp

SCRIPTS = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ORIGINAL = os.path.join(SCRIPTS, "clippit-correct")
CHAVE = "sk-integracao-SEGREDO1234567890"
TAREFAS = ("corretor", "chat", "assistente", "acoes", "doutor")
FRASE = "blz entao amanha a gnete se fala"


def portas_livres(quantas):
    soquetes = [socket.socket() for _ in range(quantas)]
    try:
        for s in soquetes:
            s.bind(("127.0.0.1", 0))
        return [s.getsockname()[1] for s in soquetes]
    finally:
        for s in soquetes:
            s.close()


def completa(texto):
    return json_resp({"model": "modelo-a", "choices": [{"message": {"content": texto}, "finish_reason": "stop"}],
                      "usage": {"prompt_tokens": 7, "completion_tokens": 5}})


def em_pedacos(*pedacos):
    blocos = [{"choices": [{"delta": {"content": p}}]} for p in pedacos]
    blocos.append({"choices": [{"delta": {}, "finish_reason": "stop"}]})
    return sse_resp(*blocos, "[DONE]")


class ClippitCorrectNuvemTest(unittest.TestCase):
    """Todas as tarefas apontam para a nuvem falsa: o servidor sobe sem llama-server."""

    chave_no_ambiente = True

    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.TemporaryDirectory()
        base = cls.tmp.name
        cls.nuvem = ServidorFalso().__enter__()
        # Uma cópia com portas livres: o servidor de verdade do usuário pode estar rodando nas portas de sempre.
        llama, pipe, embed = portas_livres(3)
        with open(ORIGINAL, encoding="utf-8") as f:
            codigo = f.read()
        for nome, porta in (("LLAMA_PORT", llama), ("PIPE_PORT", pipe), ("EMBED_PORT", embed)):
            codigo, trocas = re.subn(rf"^{nome} = \d+", f"{nome} = {porta}", codigo, flags=re.M)
            assert trocas == 1, nome
        cls.script = os.path.join(base, "bin", "clippit-correct")
        os.makedirs(os.path.dirname(cls.script))
        with open(cls.script, "w", encoding="utf-8") as f:
            f.write(codigo)
        # PATH sem nada: nem secret-tool (o chaveiro de verdade do usuário), nem nvidia-smi, nem llama-server.
        vazio = os.path.join(base, "vazio")
        os.makedirs(vazio)
        cls.env = {
            "PATH": vazio, "HOME": os.path.join(base, "home"), "XDG_CONFIG_HOME": os.path.join(base, "config"),
            "XDG_STATE_HOME": os.path.join(base, "state"), "XDG_CACHE_HOME": os.path.join(base, "cache"),
            "XDG_RUNTIME_DIR": os.path.join(base, "run"), "CLIPPIT_IA_DIR": SCRIPTS,
        }
        if cls.chave_no_ambiente:
            cls.env["NUVEM_KEY"] = CHAVE
        os.makedirs(cls.env["XDG_RUNTIME_DIR"], mode=0o700)
        cls.pasta_conf = os.path.join(cls.env["XDG_CONFIG_HOME"], "clippit")
        os.makedirs(os.path.join(cls.pasta_conf, "provedores.d"))
        with open(os.path.join(cls.pasta_conf, "provedores.d", "nuvem.json"), "w", encoding="utf-8") as f:
            json.dump({"id": "nuvem", "nome": "Nuvem Falsa", "protocolo": "openai", "nuvem": True,
                       "base_url": cls.nuvem.url + "/v1", "auth": {"tipo": "bearer", "env": ["NUVEM_KEY"]},
                       "capacidades": {"visao": False}}, f)

    @classmethod
    def tearDownClass(cls):
        subprocess.run([sys.executable, "-I", cls.script, "--stop"], env=cls.env, capture_output=True, timeout=30)
        cls.nuvem.__exit__(None, None, None)
        cls.tmp.cleanup()

    def setUp(self):
        self.nuvem.pedidos.clear()
        self.nuvem.rotas.clear()
        self.configurar()

    def configurar(self, **extras):
        conf = {f"modelo_{t}": "nuvem:modelo-a" for t in TAREFAS}
        conf.update({"nuvem": "true", "idle_seconds": "3600", "aprender": "false"})
        conf.update(extras)
        with open(os.path.join(self.pasta_conf, "corretor.conf"), "w", encoding="utf-8") as f:
            f.write("".join(f"{k} = {v}\n" for k, v in conf.items()))

    def executar(self, *args, entrada=""):
        return subprocess.run([sys.executable, "-I", self.script, *args], input=entrada, env=self.env,
                              capture_output=True, text=True, timeout=90)

    def pedido_unico(self):
        self.assertEqual(len(self.nuvem.pedidos), 1, "esperava exatamente um pedido à nuvem")
        return self.nuvem.pedidos[0]


class RoteamentoTest(ClippitCorrectNuvemTest):
    def test_corretor_na_nuvem_sem_campos_do_llama(self):
        self.nuvem.rota("POST", "/v1/chat/completions", completa("Blz, então amanhã a gente se fala."))
        r = self.executar(entrada=FRASE)
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertTrue(r.stdout.strip())
        pedido = self.pedido_unico()
        corpo = pedido.json
        self.assertEqual(pedido.cabecalhos["authorization"], f"Bearer {CHAVE}")
        self.assertEqual(corpo["model"], "modelo-a")
        self.assertEqual(corpo["messages"][0]["role"], "system")
        self.assertIn(FRASE, corpo["messages"][-1]["content"])
        for so_do_llama in ("id_slot", "cache_prompt", "chat_template_kwargs"):
            self.assertNotIn(so_do_llama, corpo)

    def test_servidor_sobe_sem_modelo_local(self):
        self.nuvem.rota("POST", "/v1/chat/completions", completa("ok"))
        self.executar("--warm")
        status = self.executar("--status")
        self.assertIn("sem modelo local", status.stdout)
        self.assertEqual(self.nuvem.pedidos, [], "o aquecimento do modelo local não pode gastar pedido da nuvem")

    def test_nuvem_desligada_cai_para_o_dicionario(self):
        self.nuvem.rota("POST", "/v1/chat/completions", completa("não deveria ser chamado"))
        self.configurar(nuvem="false")
        r = self.executar(entrada=FRASE)
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(self.nuvem.pedidos, [])

    def test_nuvem_fora_do_ar_cai_para_o_dicionario(self):
        self.nuvem.rota("POST", "/v1/chat/completions", erro_resp(503, "fora do ar"))
        r = self.executar(entrada=FRASE)
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(len(self.nuvem.pedidos), 1, "o corretor não repete: cada tentativa é tempo de digitação")

    def test_chave_recusada_aparece_como_erro_para_a_pessoa(self):
        self.nuvem.rota("POST", "/v1/chat/completions", erro_resp(401, "chave errada"))
        r = self.executar(entrada=FRASE)
        self.assertEqual(r.returncode, 1)
        self.assertIn("[IA]", r.stderr)
        self.assertNotIn(CHAVE, r.stderr)

    def test_chat_com_stream_e_ferramentas(self):
        self.nuvem.rota("POST", "/v1/chat/completions", em_pedacos("Olá", ", tudo bem!"))
        r = self.executar("--perguntar", entrada="oi")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(json.loads(r.stdout)["resposta"], "Olá, tudo bem!")
        corpo = self.pedido_unico().json
        self.assertTrue(corpo["stream"])
        self.assertTrue(corpo["tools"])
        self.assertNotIn("id_slot", corpo)

    def test_chat_com_erro_da_nuvem_mostra_o_motivo_na_conversa(self):
        self.nuvem.rota("POST", "/v1/chat/completions", erro_resp(401, "chave errada"))
        r = self.executar("--perguntar", entrada="oi")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertTrue(json.loads(r.stdout)["resposta"].startswith("Não consegui falar com a IA."))

    def test_acoes_no_texto(self):
        self.nuvem.rota("POST", "/v1/chat/completions", em_pedacos("Resumo curto."))
        r = self.executar("--transformar", entrada=json.dumps({"acao": "resumir", "texto": "um texto longo " * 20}))
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(r.stdout.strip(), "Resumo curto.")
        self.assertNotIn("id_slot", self.pedido_unico().json)

    def test_acoes_com_erro_viram_502(self):
        self.nuvem.rota("POST", "/v1/chat/completions", erro_resp(401, "chave errada"))
        r = self.executar("--transformar", entrada=json.dumps({"acao": "resumir", "texto": "um texto"}))
        self.assertEqual(r.returncode, 1)
        self.assertIn("[IA]", r.stderr)

    def test_assistente_de_resposta(self):
        self.nuvem.rota("POST", "/v1/chat/completions", completa("Oi! Tudo ótimo por aqui."))
        conversa = "[Maria]\noi, tudo bem?"
        r = self.executar("--assist", entrada=json.dumps({"conversation": conversa, "variants": 0}))
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(r.stdout.strip(), "Oi! Tudo ótimo por aqui.")
        self.assertIn("oi, tudo bem?", json.dumps(self.pedido_unico().json["messages"], ensure_ascii=False))

    def test_provedores_para_o_painel(self):
        r = self.executar("--provedores")
        self.assertEqual(r.returncode, 0, r.stderr)
        dados = json.loads(r.stdout)
        self.assertTrue(dados["nuvem"])
        self.assertEqual(dados["escolhas"]["chat"], "nuvem:modelo-a")
        nuvem = next(p for p in dados["provedores"] if p["id"] == "nuvem")
        self.assertTrue(nuvem["tem_chave"])
        self.assertEqual(nuvem["chave_mascara"], "sk-int********7890")
        self.assertNotIn(CHAVE, r.stdout)

    def test_programas_das_assinaturas_no_painel(self):
        r = self.executar("--provedores")
        self.assertEqual(r.returncode, 0, r.stderr)
        clis = {p["id"]: p["cli"] for p in json.loads(r.stdout)["provedores"] if p["cli"]}
        self.assertEqual(set(clis), {"cli-claude", "cli-codex"})
        for cli in clis.values():
            self.assertTrue(cli["instalavel"])
            self.assertIn("curl -fsSL https://", cli["instalar_comando"])

    def eventos(self, resultado):
        """Cada linha da saída é um evento JSON."""
        self.assertEqual(resultado.returncode, 0, resultado.stderr)
        return [json.loads(linha) for linha in resultado.stdout.splitlines()]

    def test_instalar_o_que_nao_e_programa_nao_baixa_nada(self):
        # Sem rede e sem tocar a máquina: o erro vem antes de qualquer download.
        self.assertEqual(self.eventos(self.executar("--provedor-instalar", "nuvem")), [
            {"estado": "erro", "erro": "'nuvem' não é um programa que dê para instalar."}])
        eventos = self.eventos(self.executar("--provedor-instalar", "fantasma"))
        self.assertEqual([e["estado"] for e in eventos], ["erro"])

    def test_entrar_num_programa_que_nao_esta_instalado(self):
        # Um programa de linha de comando que o usuário cadastrou à mão: o login é o do próprio programa.
        arquivo = os.path.join(self.pasta_conf, "provedores.d", "meu-cli.json")
        self.addCleanup(os.remove, arquivo)  # a pasta é da classe inteira: o próximo teste não pode ver isto
        with open(arquivo, "w", encoding="utf-8") as f:
            json.dump({"id": "meu-cli", "nome": "Meu CLI", "protocolo": "cli", "nuvem": True,
                       "auth": {"tipo": "nenhuma"},
                       "cli": {"comando": "clippit-cli-que-nao-existe", "login": ["status"],
                               "entrar": "clippit-cli-que-nao-existe login", "formato": "codex-json"}}, f)
        eventos = self.eventos(self.executar("--provedor-entrar", "meu-cli"))
        self.assertEqual([e["estado"] for e in eventos], ["erro"])
        self.assertIn("ainda não está instalado", eventos[0]["erro"])
        # E, sendo do usuário, nunca ganha o botão de instalar um script da internet.
        cli = next(p["cli"] for p in json.loads(self.executar("--provedores").stdout)["provedores"]
                   if p["id"] == "meu-cli")
        self.assertFalse(cli["instalavel"])
        self.assertEqual(self.eventos(self.executar("--provedor-instalar", "meu-cli"))[0]["estado"], "erro")

    def test_entrar_por_oauth_continua_como_antes(self):
        # O despacho novo não pode tirar o "Entrar" dos provedores de chave: sem OAuth, o erro de sempre.
        eventos = self.eventos(self.executar("--provedor-entrar", "nuvem"))
        self.assertEqual(eventos, [{"estado": "erro", "erro": "Nuvem Falsa não oferece entrada por OAuth nesta versão.",
                                    "codigo": None}])


class SemFerramentasTest(ClippitCorrectNuvemTest):
    """Provedor que só conversa (o Claude Code e o Codex): o chat diz isso em vez de prometer ferramentas, e a
    interface mostra quem de fato responde (nunca um "IA local" fixo)."""

    def setUp(self):
        super().setUp()
        arquivo = os.path.join(self.pasta_conf, "provedores.d", "so-texto.json")
        self.addCleanup(os.remove, arquivo)  # a pasta é da classe inteira: o próximo teste não pode ver isto
        with open(arquivo, "w", encoding="utf-8") as f:
            json.dump({"id": "so-texto", "nome": "Só Texto (sua assinatura)", "protocolo": "openai", "nuvem": True,
                       "base_url": self.nuvem.url + "/v1", "auth": {"tipo": "bearer", "env": ["NUVEM_KEY"]},
                       "capacidades": {"tools": False}}, f)
        self.nuvem.rota("POST", "/v1/chat/completions", em_pedacos("Oii!"))

    def perguntar(self, pergunta="oii", historico=()):
        r = self.executar("--perguntar", entrada=json.dumps({"pergunta": pergunta, "historico": list(historico)}))
        self.assertEqual(r.returncode, 0, r.stderr)
        return json.loads(r.stdout)

    def passos_na_tela(self):
        """O que a interface leu do agente-status na última pergunta."""
        caminho = os.path.join(self.env["XDG_RUNTIME_DIR"], "clippit-correct", "agente-status")
        with open(caminho, encoding="utf-8") as f:
            return json.load(f)["passos"]

    def test_os_rotulos_dizem_quem_responde(self):
        self.configurar(modelo_chat="so-texto:modelo-z", esforco_chat="low")
        r = self.executar("--ia-rotulos")
        self.assertEqual(r.returncode, 0, r.stderr)
        rotulos = json.loads(r.stdout)
        self.assertEqual(set(rotulos), set(TAREFAS))
        chat = rotulos["chat"]
        self.assertEqual(chat["curto"], "Só Texto · modelo-z")
        self.assertEqual(chat["completo"], "Só Texto · modelo-z · esforço Baixo")
        self.assertFalse(chat["ferramentas"] or chat["local"])
        self.assertEqual(rotulos["corretor"]["curto"], "Nuvem Falsa · modelo-a")  # cada tarefa tem o seu
        self.assertNotIn("apresentacao", rotulos["corretor"])  # a tela vazia é só do chat
        self.assertEqual(self.nuvem.pedidos, [], "só lê a configuração: não pode falar com provedor nenhum")

    def test_rotulo_local_quando_nada_foi_escolhido(self):
        self.configurar(modelo_chat="")
        chat = json.loads(self.executar("--ia-rotulos").stdout)["chat"]
        self.assertEqual(chat["curto"], "IA local")
        self.assertTrue(chat["local"] and chat["ferramentas"])
        self.assertIn("IA do seu computador", chat["apresentacao"])
        # O que as telas mostram diz qual modelo do computador responde, não só "IA local".
        self.assertTrue(chat["usa"].startswith("IA local"), chat["usa"])

    def test_o_rotulo_usa_traz_o_nome_do_modelo_de_nuvem(self):
        self.configurar(modelo_chat="so-texto:modelo-z", esforco_chat="low")
        chat = json.loads(self.executar("--ia-rotulos").stdout)["chat"]
        self.assertEqual(chat["usa"], "Só Texto · modelo-z · esforço Baixo")

    def test_rotulo_de_provedor_que_nao_existe_mostra_o_texto_da_configuracao(self):
        self.configurar(modelo_chat="fantasma:x")
        rotulo = json.loads(self.executar("--ia-rotulos").stdout)["chat"]
        self.assertEqual((rotulo["curto"], rotulo["valido"]), ("fantasma:x", False))
        self.assertIn('"fantasma:x"', rotulo["apresentacao"])
        self.assertIn("não existe", rotulo["apresentacao"])

    def test_a_tela_vazia_so_promete_o_que_o_modelo_faz(self):
        self.configurar(modelo_chat="so-texto:modelo-z", esforco_chat="low")
        sem = json.loads(self.executar("--ia-rotulos").stdout)["chat"]["apresentacao"]
        self.assertIn("Responde com Só Texto · modelo-z · esforço Baixo, só com texto", sem)
        self.assertIn("escolha o modelo local", sem)
        self.assertNotIn("Ela vê o sistema", sem)  # ele não usa as ferramentas: não pode prometer isso
        self.configurar(modelo_chat="nuvem:modelo-a")
        com = json.loads(self.executar("--ia-rotulos").stdout)["chat"]["apresentacao"]
        self.assertIn("Responde com Nuvem Falsa · modelo-a.", com)
        self.assertIn("Ela vê o sistema", com)
        self.assertNotIn("só com texto", com)

    def test_o_prompt_nao_promete_ferramentas_nem_diz_que_roda_local(self):
        self.configurar(modelo_chat="so-texto:modelo-z")
        self.assertEqual(self.perguntar()["resposta"], "Oii!")
        corpo = self.pedido_unico().json
        self.assertNotIn("tools", corpo)  # o provedor não aceita: nem sai
        sistema = corpo["messages"][0]["content"]
        self.assertIn("só conversa", sistema)
        self.assertNotIn("Você TEM ferramentas", sistema)
        self.assertNotIn("localmente", sistema)

    def test_primeira_pergunta_avisa_como_informacao_e_nao_como_erro(self):
        self.configurar(modelo_chat="so-texto:modelo-z")
        self.perguntar()
        avisos = [p for p in self.passos_na_tela() if p["ferramenta"] == "aviso"]
        self.assertEqual([(p["titulo"], p["estado"]) for p in avisos],
                         [("Este modelo não usa ferramentas", "info")])

    def test_pergunta_de_seguimento_nao_repete_o_aviso(self):
        self.configurar(modelo_chat="so-texto:modelo-z")
        self.perguntar("e amanhã?", historico=[{"role": "user", "content": "oii"},
                                               {"role": "assistant", "content": "Oii!"}])
        self.assertEqual([p for p in self.passos_na_tela() if p["ferramenta"] == "aviso"], [])

    def test_com_ferramentas_o_prompt_e_o_de_sempre_e_nada_e_avisado(self):
        self.perguntar()  # modelo_chat = nuvem:modelo-a, que aceita ferramentas
        corpo = self.pedido_unico().json
        self.assertTrue(corpo["tools"])
        sistema = corpo["messages"][0]["content"]
        self.assertIn("Você TEM ferramentas", sistema)
        self.assertNotIn("localmente", sistema)  # o provedor pode ser da nuvem: o texto não afirma onde roda
        self.assertEqual([p for p in self.passos_na_tela() if p["ferramenta"] == "aviso"], [])


class SemChaveTest(ClippitCorrectNuvemTest):
    chave_no_ambiente = False

    def test_falta_a_chave_e_nada_sai_do_computador(self):
        self.nuvem.rota("POST", "/v1/chat/completions", completa("não deveria ser chamado"))
        r = self.executar(entrada=FRASE)
        self.assertEqual(r.returncode, 1)
        self.assertIn("[IA] Falta a chave", r.stderr)
        self.assertEqual(self.nuvem.pedidos, [])


if __name__ == "__main__":
    unittest.main()
