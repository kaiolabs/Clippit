import json
import os
import subprocess
import tempfile
import unittest
from unittest import mock

from clippit_ia import base, cliente as cliente_mod, erros
from clippit_ia.adaptadores.openai import AdaptadorOpenAI

from .servidor_falso import ServidorFalso, erro_resp, json_resp, sse_resp

CHAVE = "sk-nuvem-SEGREDO1234567890"
CORPO = {"messages": [{"role": "user", "content": "oi"}], "temperature": 0.2, "max_tokens": 50,
         "chat_template_kwargs": {"enable_thinking": False}, "id_slot": 1, "cache_prompt": True}


def ok(texto="ola", entrada=3, saida=2):
    return json_resp({"model": "m", "choices": [{"message": {"content": texto}, "finish_reason": "stop"}],
                      "usage": {"prompt_tokens": entrada, "completion_tokens": saida}})


def sem_chaveiro(*_args, **_kw):
    return subprocess.CompletedProcess(args=[], returncode=1, stdout="", stderr="")


class ClienteTestBase(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.config = {"nuvem": "true"}
        self.esperas = []
        self.preparados = []
        self.pode_assumir = False
        self.local = ServidorFalso().__enter__()
        self.addCleanup(self.local.__exit__, None, None, None)
        self.nuvem = ServidorFalso().__enter__()
        self.addCleanup(self.nuvem.__exit__, None, None, None)
        self.local.rota("POST", "/v1/chat/completions", ok("do local"))

    def provedor(self, **kw):
        dados = {"id": "nuvem", "nome": "Nuvem Falsa", "protocolo": "openai", "nuvem": True,
                 "base_url": self.nuvem.url + "/v1", "auth": {"tipo": "bearer", "env": ["NUVEM_KEY"]}}
        dados.update(kw)
        pasta = os.path.join(self.tmp.name, "config", "provedores.d")
        os.makedirs(pasta, exist_ok=True)
        with open(os.path.join(pasta, f"{dados['id']}.json"), "w", encoding="utf-8") as f:
            json.dump(dados, f)

    def cliente(self, ambiente=None, tarefas=None, **kw):
        return cliente_mod.Cliente(
            os.path.join(self.tmp.name, "config"), os.path.join(self.tmp.name, "state"),
            os.path.join(self.tmp.name, "cache"), self.local.url, lambda: self.config, tarefas,
            ambiente={"NUVEM_KEY": CHAVE} if ambiente is None else ambiente, executar=sem_chaveiro,
            dormir=self.esperas.append,
            preparar_local=self.preparados.append, local_pode_assumir=lambda tarefa: self.pode_assumir, **kw)

    def usar_nuvem(self, referencia="nuvem:modelo-a", tarefa="chat", ambiente=None, **provedor):
        self.provedor(**provedor)
        self.config[f"modelo_{tarefa}"] = referencia
        return self.cliente(ambiente=ambiente, tarefas={"corretor": {"nome": "Corretor", "rapida": True},
                                                        "chat": {"nome": "Chat"}})


class AlvoTest(ClienteTestBase):
    def test_sem_modelo_e_caminho_de_arquivo_sao_locais(self):
        c = self.cliente()
        self.assertTrue(c.alvo("chat").local)
        self.config["modelo_chat"] = "/modelos/a.gguf"
        alvo = c.alvo("chat")
        self.assertTrue(alvo.local)
        self.assertEqual(alvo.modelo, "/modelos/a.gguf")

    def test_referencia_com_reservas(self):
        self.provedor()
        self.config["modelo_chat"] = "nuvem:modelo-a|modelo-b|modelo-c"
        alvo = self.cliente().alvo("chat")
        self.assertEqual((alvo.provedor.id, alvo.modelo, alvo.alternativos), ("nuvem", "modelo-a", ["modelo-b", "modelo-c"]))

    def test_esforco_vem_do_esforco_da_tarefa(self):
        self.provedor()
        self.config.update({"modelo_chat": "nuvem:modelo-a", "modelo_acoes": "nuvem:modelo-a",
                            "esforco_chat": " High "})
        c = self.cliente()
        self.assertEqual(c.alvo("chat").esforco, "")
        self.assertEqual(c.alvo("acoes").esforco, "")  # cada tarefa tem o seu: sem a chave, o padrão do programa
        self.config["esforco_chat"] = ""
        self.assertEqual(c.alvo("chat").esforco, "")

    def test_esforco_que_nao_e_um_nivel_e_ignorado(self):
        self.provedor()
        self.config["modelo_chat"] = "nuvem:modelo-a"
        c = self.cliente()
        for lixo in ("--model outro", "alto demais", "x" * 40, 5, None, ["high"]):
            self.config["esforco_chat"] = lixo
            self.assertEqual(c.alvo("chat").esforco, "", lixo)

    def test_provedor_que_nao_existe(self):
        self.config["modelo_chat"] = "fantasma:x"
        with self.assertRaises(erros.ErroConfiguracao):
            self.cliente().alvo("chat")

    def test_provedor_cadastrado_depois_vale_sem_reiniciar(self):
        c = self.cliente()
        self.config["modelo_chat"] = "nuvem:modelo-a"
        with self.assertRaises(erros.ErroConfiguracao):
            c.alvo("chat")
        self.provedor()  # o painel cadastrou enquanto o servidor rodava
        self.assertEqual(c.alvo("chat").provedor.id, "nuvem")
        os.remove(os.path.join(self.tmp.name, "config", "provedores.d", "nuvem.json"))
        with self.assertRaises(erros.ErroConfiguracao):
            c.alvo("chat")

    def test_precisa_local_e_preparar(self):
        c = self.usar_nuvem()
        self.assertFalse(c.precisa_local(["chat"]))
        self.assertTrue(c.precisa_local(["chat", "acoes"]))
        c.preparar("chat")
        self.assertEqual(self.preparados, [])
        c.preparar("acoes")
        self.assertEqual(self.preparados, ["acoes"])

    def test_precisa_local_ignora_referencia_quebrada(self):
        self.config["modelo_chat"] = "fantasma:x"
        self.assertFalse(self.cliente().precisa_local(["chat"]))

    def test_tem_visao(self):
        c = self.usar_nuvem(capacidades={"visao": True})
        self.assertTrue(c.tem_visao("chat"))
        self.assertFalse(self.usar_nuvem(capacidades={"visao": False}).tem_visao("chat"))
        local = self.cliente(visao_local=lambda: True)
        self.assertTrue(local.tem_visao("acoes"))
        self.assertFalse(self.cliente().tem_visao("acoes"))

    def test_aceita_ferramentas(self):
        self.assertTrue(self.cliente().aceita_ferramentas("chat"))  # o modelo local sempre
        self.assertTrue(self.usar_nuvem().aceita_ferramentas("chat"))
        self.assertFalse(self.usar_nuvem(capacidades={"tools": False}).aceita_ferramentas("chat"))

    def test_aceita_ferramentas_com_referencia_quebrada(self):
        self.config["modelo_chat"] = "fantasma:x"
        with self.assertRaises(erros.ErroConfiguracao):
            self.cliente().aceita_ferramentas("chat")


class RotuloTest(ClienteTestBase):
    """O nome que a pessoa lê no rodapé do chat: quem de fato atende a tarefa."""

    def test_local(self):
        rotulo = self.cliente().rotulo("chat")
        self.assertEqual((rotulo["curto"], rotulo["completo"]), ("IA local", "IA local"))
        self.assertTrue(rotulo["local"] and rotulo["valido"] and rotulo["ferramentas"])
        self.assertFalse(rotulo["nuvem"])
        self.config["modelo_chat"] = "/modelos/a.gguf"  # um .gguf é o modelo local, com outro arquivo
        self.assertEqual(self.cliente().rotulo("chat")["curto"], "IA local")

    def test_nuvem_com_modelo_e_esforco(self):
        c = self.usar_nuvem("nuvem:modelo-a")
        self.config["esforco_chat"] = "xhigh"
        rotulo = c.rotulo("chat")
        self.assertEqual(rotulo["curto"], "Nuvem Falsa · modelo-a")
        self.assertEqual(rotulo["completo"], "Nuvem Falsa · modelo-a")
        self.assertEqual((rotulo["provedor"], rotulo["modelo"], rotulo["esforco"]),
                         ("Nuvem Falsa", "modelo-a", ""))
        self.assertTrue(rotulo["nuvem"] and rotulo["valido"] and rotulo["ferramentas"])
        self.assertFalse(rotulo["local"])

    def test_sem_esforco_o_completo_e_o_curto(self):
        rotulo = self.usar_nuvem("nuvem:modelo-a").rotulo("chat")
        self.assertEqual(rotulo["completo"], rotulo["curto"])
        self.assertEqual(rotulo["esforco"], "")

    def test_o_que_vem_entre_parenteses_no_nome_do_provedor_fica_de_fora(self):
        c = self.usar_nuvem("nuvem:gpt-6-luna", nome="Codex (sua assinatura ChatGPT)", capacidades={"tools": False})
        rotulo = c.rotulo("chat")
        self.assertEqual(rotulo["curto"], "Codex · gpt-6-luna")
        self.assertFalse(rotulo["ferramentas"])

    def test_modelo_padrao_do_programa(self):
        self.assertEqual(self.usar_nuvem("nuvem:padrao").rotulo("chat")["curto"], "Nuvem Falsa · modelo padrão")

    def test_modelos_de_reserva_nao_entram_no_rotulo(self):
        self.assertEqual(self.usar_nuvem("nuvem:modelo-a|modelo-b").rotulo("chat")["curto"], "Nuvem Falsa · modelo-a")

    def test_provedor_que_nao_existe_mostra_o_texto_da_configuracao(self):
        self.config["modelo_chat"] = "fantasma:x"
        rotulo = self.cliente().rotulo("chat")
        self.assertFalse(rotulo["valido"])
        self.assertEqual((rotulo["curto"], rotulo["completo"]), ("fantasma:x", "fantasma:x"))

    def test_cada_tarefa_tem_o_seu(self):
        c = self.usar_nuvem("nuvem:modelo-a", tarefa="chat")
        self.config["esforco_chat"] = "low"
        self.assertEqual(c.rotulo("chat")["completo"], "Nuvem Falsa · modelo-a")
        self.assertEqual(c.rotulo("corretor")["curto"], "IA local")  # o corretor segue no modelo local

    def test_esforco_chat_so_aparece_em_provedor_cli(self):
        c_http = self.usar_nuvem("nuvem:modelo-z")
        self.config["esforco_chat"] = "low"
        self.assertEqual(c_http.alvo("chat").esforco, "")
        self.assertEqual(c_http.rotulo("chat")["completo"], "Nuvem Falsa · modelo-z")
        self.assertNotIn("esforço", c_http.rotulo("chat")["completo"])

        bin_dir = os.path.join(self.tmp.name, "bin-esforco")
        os.makedirs(bin_dir)
        codex = os.path.join(bin_dir, "codex")
        with open(codex, "w", encoding="utf-8") as f:
            f.write("#!/bin/sh\nexit 0\n")
        os.chmod(codex, 0o755)
        self.config["modelo_chat"] = "cli-codex:gpt-6-luna"
        c_cli = self.cliente(
            ambiente={"PATH": bin_dir},
            tarefas={"chat": {"nome": "Chat", "agente": True}},
            home=self.tmp.name,
        )
        self.assertEqual(c_cli.alvo("chat").esforco, "low")
        self.assertEqual(c_cli.rotulo("chat")["completo"], "Codex · gpt-6-luna · esforço Baixo")


class LocalTest(ClienteTestBase):
    def test_local_leva_os_campos_do_llama_e_nao_envia_modelo(self):
        resposta = self.cliente().completar("chat", CORPO, stream=False)
        corpo = self.local.pedidos[0].json
        self.assertEqual(resposta["content"], "do local")
        self.assertEqual((corpo["id_slot"], corpo["cache_prompt"]), (1, True))
        self.assertEqual(corpo["chat_template_kwargs"], {"enable_thinking": False})
        self.assertNotIn("model", corpo)

    def test_local_nao_passa_pela_guarda(self):
        self.config["nuvem"] = "false"
        self.assertEqual(self.cliente().completar("chat", CORPO, stream=False)["content"], "do local")


class RemotoTest(ClienteTestBase):
    def test_remoto_manda_a_chave_sem_os_campos_do_llama_e_conta_o_uso(self):
        self.nuvem.rota("POST", "/v1/chat/completions", ok("da nuvem", 10, 4))
        c = self.usar_nuvem()
        resposta = c.completar("chat", {**CORPO, "top_p": 0.5}, stream=False)
        pedido = self.nuvem.pedidos[0]
        self.assertEqual(resposta["content"], "da nuvem")
        self.assertEqual(pedido.cabecalhos["authorization"], f"Bearer {CHAVE}")
        self.assertEqual(pedido.json["model"], "modelo-a")
        self.assertEqual(pedido.json["top_p"], 0.5)
        for so_do_llama in ("id_slot", "cache_prompt", "chat_template_kwargs"):
            self.assertNotIn(so_do_llama, pedido.json)
        uso = c.guarda.uso_hoje()
        self.assertEqual((uso["pedidos"], uso["tokens_entrada"], uso["tokens_saida"]), (1, 10, 4))
        self.assertEqual(uso["por_tarefa"], {"chat": 1})

    def test_esforco_da_tarefa_chega_ao_adaptador(self):
        self.nuvem.rota("POST", "/v1/chat/completions", ok())
        c = self.usar_nuvem()
        vistos = []
        original = AdaptadorOpenAI.executar

        def espiar(adaptador, req):
            vistos.append((req.modelo, req.esforco))
            return original(adaptador, req)

        with mock.patch.object(AdaptadorOpenAI, "executar", espiar):
            c.completar("chat", CORPO, stream=False)
            self.config["esforco_chat"] = "xhigh"
            c.completar("chat", CORPO, stream=False)
        self.assertEqual(vistos, [("modelo-a", ""), ("modelo-a", "")])

    def test_stream_remoto_entrega_o_texto(self):
        self.nuvem.rota("POST", "/v1/chat/completions", sse_resp(
            {"choices": [{"delta": {"content": "a"}}]}, {"choices": [{"delta": {"content": "b"}}]}, "[DONE]"))
        textos = []
        resposta = self.usar_nuvem().completar("chat", CORPO, on_text=textos.append)
        self.assertEqual(resposta["content"], "ab")
        self.assertEqual(textos[-1], "ab")

    def test_nuvem_desligada_nada_sai(self):
        self.config["nuvem"] = "false"
        with self.assertRaises(erros.ErroNuvemDesligada):
            self.usar_nuvem().completar("chat", CORPO, stream=False)
        self.assertEqual(self.nuvem.pedidos, [])

    def test_falta_de_chave_nao_gasta_o_limite_nem_cai_para_o_local(self):
        self.pode_assumir = True
        c = self.usar_nuvem(ambiente={})
        with self.assertRaises(erros.ErroConfiguracao):
            c.completar("chat", CORPO, stream=False)
        self.assertEqual(self.nuvem.pedidos + self.local.pedidos, [])
        self.assertEqual(c.guarda.uso_hoje()["pedidos"], 0)

    def test_limite_do_dia(self):
        self.nuvem.rota("POST", "/v1/chat/completions", ok())
        self.config["nuvem_limite_dia"] = "1"
        c = self.usar_nuvem()
        c.completar("chat", CORPO, stream=False)
        with self.assertRaises(erros.ErroLimiteDia):
            c.completar("chat", CORPO, stream=False)
        self.assertEqual(len(self.nuvem.pedidos), 1)

    def test_sem_rede_nao_gasta_o_limite_do_dia(self):
        c = self.usar_nuvem(base_url="http://127.0.0.1:9/v1")  # ninguém escuta: conexão recusada
        for _ in range(3):
            with self.assertRaises(erros.ErroRede):
                c.completar("chat", CORPO, stream=False)
        uso = c.guarda.uso_hoje()
        self.assertEqual((uso["pedidos"], uso["por_provedor"]["nuvem"]["pedidos"]), (0, 0))

    def test_pedido_que_o_provedor_recusou_conta_como_um_so(self):
        self.nuvem.rota("POST", "/v1/chat/completions", erro_resp(500, "caiu"))
        c = self.usar_nuvem()
        with self.assertRaises(erros.ErroServidor):
            c.completar("chat", CORPO, stream=False)
        self.assertEqual(len(self.nuvem.pedidos), cliente_mod.TENTATIVAS)  # as tentativas não contam em dobro
        self.assertEqual(c.guarda.uso_hoje()["pedidos"], 1)

    def test_negar_coleta_so_quando_ligado(self):
        self.nuvem.rota("POST", "/v1/chat/completions", ok())
        c = self.usar_nuvem(compat={"negar_coleta": {"provider": {"data_collection": "deny"}}})
        c.completar("chat", CORPO, stream=False)
        self.assertNotIn("provider", self.nuvem.pedidos[0].json)
        self.config["openrouter_negar_coleta"] = "true"
        c.completar("chat", CORPO, stream=False)
        self.assertEqual(self.nuvem.pedidos[1].json["provider"], {"data_collection": "deny"})


class TentativasTest(ClienteTestBase):
    def test_repete_o_que_passa_sozinho_e_respeita_o_retry_after(self):
        self.nuvem.rota("POST", "/v1/chat/completions",
                        [erro_resp(500, "caiu"), erro_resp(429, "devagar", {"Retry-After": "3"}), ok("enfim")])
        resposta = self.usar_nuvem().completar("chat", CORPO, stream=False)
        self.assertEqual(resposta["content"], "enfim")
        self.assertEqual(self.esperas, [1.0, 3.0])

    def test_espera_nunca_passa_do_maximo(self):
        self.nuvem.rota("POST", "/v1/chat/completions",
                        [erro_resp(429, "devagar", {"Retry-After": "600"}), ok()])
        self.usar_nuvem().completar("chat", CORPO, stream=False)
        self.assertEqual(self.esperas, [cliente_mod.ESPERA_MAXIMA])

    def test_desiste_depois_das_tentativas(self):
        self.nuvem.rota("POST", "/v1/chat/completions", erro_resp(500, "caiu"))
        with self.assertRaises(erros.ErroServidor):
            self.usar_nuvem().completar("chat", CORPO, stream=False)
        self.assertEqual(len(self.nuvem.pedidos), cliente_mod.TENTATIVAS)
        self.assertEqual(self.esperas, [1.0, 2.0])

    def test_chave_recusada_nao_repete(self):
        self.nuvem.rota("POST", "/v1/chat/completions", erro_resp(401, "chave ruim"))
        with self.assertRaises(erros.ErroAutenticacao):
            self.usar_nuvem().completar("chat", CORPO, stream=False)
        self.assertEqual((len(self.nuvem.pedidos), self.esperas), (1, []))

    def test_cancelar_antes_de_esperar_nao_repete(self):
        class Parou(BaseException):
            pass

        def cancelar():
            if self.nuvem.pedidos:
                raise Parou()

        self.nuvem.rota("POST", "/v1/chat/completions", erro_resp(500, "caiu"))
        with self.assertRaises(Parou):
            self.usar_nuvem().completar("chat", CORPO, stream=False, cancel_check=cancelar)
        self.assertEqual((len(self.nuvem.pedidos), self.esperas), (1, []))


class ModelosReservaTest(ClienteTestBase):
    def test_proximo_modelo_quando_o_primeiro_nao_existe(self):
        self.nuvem.rota("POST", "/v1/chat/completions",
                        lambda p: erro_resp(404, "sem modelo") if p.json["model"] == "a" else ok("do b"))
        resposta = self.usar_nuvem("nuvem:a|b").completar("chat", CORPO, stream=False)
        self.assertEqual(resposta["content"], "do b")
        self.assertEqual([p.json["model"] for p in self.nuvem.pedidos], ["a", "b"])

    def test_todos_falham_levanta_o_ultimo_erro(self):
        self.nuvem.rota("POST", "/v1/chat/completions", erro_resp(404, "sem modelo"))
        with self.assertRaises(erros.ErroModelo):
            self.usar_nuvem("nuvem:a|b").completar("chat", CORPO, stream=False)
        self.assertEqual([p.json["model"] for p in self.nuvem.pedidos], ["a", "b"])

    def test_chave_recusada_nao_troca_de_modelo(self):
        self.nuvem.rota("POST", "/v1/chat/completions", erro_resp(401, "chave ruim"))
        with self.assertRaises(erros.ErroAutenticacao):
            self.usar_nuvem("nuvem:a|b").completar("chat", CORPO, stream=False)
        self.assertEqual(len(self.nuvem.pedidos), 1)

    def test_array_models_quando_o_provedor_faz_a_troca(self):
        self.nuvem.rota("POST", "/v1/chat/completions", ok())
        self.usar_nuvem("nuvem:a|b", compat={"models_array": True}).completar("chat", CORPO, stream=False)
        corpo = self.nuvem.pedidos[0].json
        self.assertEqual((corpo["model"], corpo["models"], len(self.nuvem.pedidos)), ("a", ["a", "b"], 1))


class FerramentasTest(ClienteTestBase):
    FERRAMENTAS = [{"type": "function", "function": {"name": "f", "parameters": {"type": "object"}}}]

    def test_provedor_sem_ferramentas_recebe_so_texto(self):
        self.nuvem.rota("POST", "/v1/chat/completions", ok())
        c = self.usar_nuvem(capacidades={"tools": False})
        resposta = c.completar("chat", {**CORPO, "tools": self.FERRAMENTAS}, stream=False)
        self.assertNotIn("tools", self.nuvem.pedidos[0].json)
        self.assertTrue(resposta["sem_ferramentas"])

    def test_modelo_que_recusa_ferramentas_repete_sem_elas(self):
        self.nuvem.rota("POST", "/v1/chat/completions",
                        [erro_resp(404, "No endpoints found that support tool use"), ok("so texto")])
        resposta = self.usar_nuvem().completar("chat", {**CORPO, "tools": self.FERRAMENTAS}, stream=False)
        self.assertIn("tools", self.nuvem.pedidos[0].json)
        self.assertNotIn("tools", self.nuvem.pedidos[1].json)
        self.assertEqual((resposta["content"], resposta["sem_ferramentas"]), ("so texto", True))

    def test_com_ferramentas_aceitas_nada_e_avisado(self):
        self.nuvem.rota("POST", "/v1/chat/completions", ok())
        resposta = self.usar_nuvem().completar("chat", {**CORPO, "tools": self.FERRAMENTAS}, stream=False)
        self.assertIn("tools", self.nuvem.pedidos[0].json)
        self.assertNotIn("sem_ferramentas", resposta)


class CorretorTest(ClienteTestBase):
    def test_corretor_remoto_tem_timeout_curto_e_uma_tentativa(self):
        self.nuvem.rota("POST", "/v1/chat/completions", erro_resp(500, "caiu"))
        with self.assertRaises(erros.ErroServidor):
            self.usar_nuvem("nuvem:modelo-a", tarefa="corretor").completar("corretor", CORPO, stream=False)
        self.assertEqual((len(self.nuvem.pedidos), self.esperas), (1, []))

    def test_timeout_do_corretor_nao_passa_do_limite(self):
        c = self.usar_nuvem("nuvem:modelo-a", tarefa="corretor")
        with mock.patch.object(AdaptadorOpenAI, "executar", autospec=True, return_value=base.resultado("ok")) as ex:
            c.completar("corretor", CORPO, timeout=60, stream=False)
        self.assertEqual(ex.call_args[0][1].timeout, cliente_mod.TIMEOUT_RAPIDO)

    def test_provedor_lento_nao_serve_para_o_corretor(self):
        c = self.usar_nuvem("nuvem:modelo-a", tarefa="corretor", capacidades={"rapido": False})
        with self.assertRaises(erros.ProvedorLento):
            c.completar("corretor", CORPO, stream=False)
        self.assertEqual(self.nuvem.pedidos, [])

class ReservaLocalTest(ClienteTestBase):
    def test_nuvem_desligada_com_local_disponivel(self):
        self.config["nuvem"] = "false"
        self.pode_assumir = True
        resposta = self.usar_nuvem().completar("chat", CORPO, stream=False)
        self.assertEqual(resposta["content"], "do local")
        self.assertIn("nuvem está desligada", resposta["aviso"])
        self.assertEqual(self.preparados, ["chat"])
        self.assertEqual(self.nuvem.pedidos, [])

    def test_falha_da_nuvem_com_local_disponivel(self):
        self.nuvem.rota("POST", "/v1/chat/completions", erro_resp(401, "chave ruim"))
        self.pode_assumir = True
        resposta = self.usar_nuvem().completar("chat", CORPO, stream=False)
        self.assertEqual(resposta["content"], "do local")
        self.assertIn("recusou a chave", resposta["aviso"])

    def test_sem_local_disponivel_o_erro_sobe(self):
        self.nuvem.rota("POST", "/v1/chat/completions", erro_resp(401, "chave ruim"))
        with self.assertRaises(erros.ErroAutenticacao):
            self.usar_nuvem().completar("chat", CORPO, stream=False)
        self.assertEqual(self.local.pedidos, [])

    def test_fallback_desligado_na_configuracao(self):
        self.nuvem.rota("POST", "/v1/chat/completions", erro_resp(401, "chave ruim"))
        self.config["nuvem_fallback_local"] = "false"
        self.pode_assumir = True
        with self.assertRaises(erros.ErroAutenticacao):
            self.usar_nuvem().completar("chat", CORPO, stream=False)
        self.assertEqual(self.local.pedidos, [])


class AgenteTest(ClienteTestBase):
    """O chat com o programa inteiro (Codex, Claude Code): só o chat vira agente, e só com o programa instalado."""

    TAREFAS = {"corretor": {"nome": "Corretor", "rapida": True}, "chat": {"nome": "Chat", "agente": True},
               "acoes": {"nome": "Ações"}}

    def setUp(self):
        super().setUp()
        self.casa = os.path.join(self.tmp.name, "casa")
        self.bin = os.path.join(self.tmp.name, "bin")
        os.makedirs(self.casa)
        os.makedirs(self.bin)
        self.config.update({"modelo_chat": "cli-codex:gpt-6-luna", "esforco_chat": "high"})

    def instalar(self, nome="codex"):
        caminho = os.path.join(self.bin, nome)
        with open(caminho, "w", encoding="utf-8") as f:
            f.write("#!/bin/sh\nexit 0\n")
        os.chmod(caminho, 0o755)
        return caminho

    def agente_cliente(self, **kw):
        ambiente = {"PATH": self.bin, "OPENAI_API_KEY": "sk-nao-pode-ir", "ANTHROPIC_API_KEY": "sk-ant-nao"}
        return self.cliente(ambiente=ambiente, tarefas=self.TAREFAS, home=self.casa, **kw)

    def pedidos_hoje(self, c):
        return c.guarda.uso_hoje()["pedidos"]

    def test_esforco_padrao_cli_quando_vazio(self):
        self.instalar()
        self.config.update({"modelo_chat": "cli-codex:gpt-6-luna"})
        self.config.pop("esforco_chat", None)
        self.assertEqual(self.agente_cliente().alvo("chat").esforco, "low")

    def test_esforco_escolhido_tem_prioridade(self):
        self.instalar()
        self.config.update({"modelo_chat": "cli-codex:gpt-6-luna", "esforco_chat": "high"})
        self.assertEqual(self.agente_cliente().alvo("chat").esforco, "high")

    def test_o_chat_com_o_codex_e_um_agente_pronto_para_abrir_a_sessao(self):
        caminho = self.instalar()
        c = self.agente_cliente()
        self.assertTrue(c.eh_agente("chat"))
        a = c.agente("chat")
        self.assertEqual((a.tarefa, a.nome, a.formato), ("chat", "Codex", "codex-app-server"))
        self.assertEqual(a.programa, [caminho])
        self.assertEqual((a.modelo, a.esforco), ("gpt-6-luna", "high"))
        self.assertEqual((a.acesso, a.modo), ("perguntar", "conversa"))
        self.assertEqual(a.dica_login, "codex login")
        self.assertNotIn("OPENAI_API_KEY", a.ambiente)  # a chave de API desviaria o Codex da assinatura
        self.assertIn(self.bin, a.ambiente["PATH"].split(os.pathsep))

    def test_claude_code_tambem(self):
        self.instalar("claude")
        self.config["modelo_chat"] = "cli-claude:sonnet"
        a = self.agente_cliente().agente("chat")
        self.assertEqual((a.nome, a.formato, a.modelo), ("Claude Code", "claude-controle", "sonnet"))
        self.assertNotIn("ANTHROPIC_API_KEY", a.ambiente)

    def test_so_o_chat_vira_agente(self):
        self.instalar()
        self.config["modelo_acoes"] = "cli-codex:gpt-6-luna"
        c = self.agente_cliente()
        self.assertIsNone(c.agente("acoes"))
        self.assertFalse(c.eh_agente("acoes"))
        self.assertFalse(c.rotulo("acoes")["agente"])
        self.assertEqual(self.pedidos_hoje(c), 0)

    def test_modelo_local_e_api_nao_sao_agente(self):
        self.instalar()
        self.config["modelo_chat"] = ""
        c = self.agente_cliente()
        self.assertIsNone(c.agente("chat"))
        self.assertFalse(c.eh_agente("chat"))
        self.provedor()
        self.config["modelo_chat"] = "nuvem:modelo-a"
        self.assertIsNone(c.agente("chat"))
        self.assertFalse(c.eh_agente("chat"))

    def test_referencia_quebrada_nao_e_agente_mas_agente_diz_o_erro(self):
        c = self.agente_cliente()
        self.config["modelo_chat"] = "fantasma:x"
        self.assertFalse(c.eh_agente("chat"))
        with self.assertRaises(erros.ErroConfiguracao):
            c.agente("chat")

    def test_programa_que_nao_esta_instalado_nao_gasta_o_limite(self):
        c = self.agente_cliente()
        with self.assertRaises(erros.ErroConfiguracao) as ctx:
            c.agente("chat")
        self.assertIn("Codex não está instalado", str(ctx.exception))
        self.assertEqual(self.pedidos_hoje(c), 0)
        self.assertTrue(c.eh_agente("chat"))  # é configuração: o erro aparece quando a tarefa roda

    def test_o_agente_conta_o_pedido_e_devolve_quando_nao_saiu(self):
        self.instalar()
        c = self.agente_cliente()
        a = c.agente("chat")
        self.assertEqual(self.pedidos_hoje(c), 1)
        c.devolver_agente(a)
        self.assertEqual(self.pedidos_hoje(c), 0)

    def test_sem_contar_ainda_exige_nuvem_ligada(self):
        self.instalar()
        self.config["nuvem"] = "false"
        c = self.agente_cliente()
        with self.assertRaises(erros.ErroNuvemDesligada):
            c.agente("chat", contar=False)
        self.assertEqual(self.pedidos_hoje(c), 0)

    def test_nuvem_desligada_e_limite_do_dia_valem_para_o_agente(self):
        self.instalar()
        c = self.agente_cliente()
        self.config["nuvem"] = "false"
        with self.assertRaises(erros.ErroNuvemDesligada):
            c.agente("chat")
        self.config.update({"nuvem": "true", "nuvem_limite_dia": "1"})
        c.agente("chat")
        with self.assertRaises(erros.ErroLimiteDia):
            c.agente("chat")

    def test_acesso_e_modo_vem_do_conf_e_o_que_o_programa_nao_oferece_cai_no_padrao(self):
        self.instalar()
        c = self.agente_cliente()
        self.config.update({"acesso_chat": "total", "modo_chat": "terminal"})
        a = c.agente("chat", contar=False)
        self.assertEqual((a.acesso, a.modo), ("total", "terminal"))
        self.config.update({"acesso_chat": "edicoes", "modo_chat": "lixo"})  # o Codex não oferece "edicoes"
        a = c.agente("chat", contar=False)
        self.assertEqual((a.acesso, a.modo), ("perguntar", "conversa"))
        self.config["modelo_chat"] = "cli-claude:padrao"
        self.instalar("claude")
        self.config["acesso_chat"] = "edicoes"
        a = c.agente("chat", contar=False)
        self.assertEqual((a.acesso, a.modelo), ("edicoes", ""))  # "padrao" é o modelo que o programa escolhe

    def test_uso_do_programa_entra_na_conta_do_dia(self):
        self.instalar()
        c = self.agente_cliente()
        a = c.agente("chat")
        c.registrar_uso_agente(a, {"tokens_entrada": 5, "tokens_saida": 2})
        c.registrar_uso_agente(a, None)  # o programa nem sempre diz
        uso = c.guarda.uso_hoje()
        self.assertEqual((uso["tokens_entrada"], uso["tokens_saida"]), (5, 2))

    def test_rotulo_do_agente_diz_que_ele_usa_as_ferramentas_dele(self):
        self.instalar()
        c = self.agente_cliente()
        r = c.rotulo("chat")
        self.assertTrue(r["agente"] and r["ferramentas"])
        self.assertEqual((r["acesso"], r["acesso_nome"], r["modo"]), ("perguntar", "Pedir aprovação", "conversa"))
        self.assertEqual(r["completo"], "Codex · gpt-6-luna · esforço Alto")
        self.config["acesso_chat"] = "total"
        self.assertEqual(c.rotulo("chat")["acesso_nome"], "Acesso total")
        # o que não é agente continua sem esses campos ligados
        self.config["modelo_chat"] = ""
        r = c.rotulo("chat")
        self.assertFalse(r["agente"])
        self.assertEqual((r["acesso"], r["acesso_nome"], r["modo"]), ("", "", ""))
        self.config["modelo_chat"] = "fantasma:x"
        self.assertFalse(c.rotulo("chat")["agente"])

    def test_sobrescrever_modelo_só_no_chat_com_cli_agente(self):
        self.instalar()
        self.instalar("claude")
        c = self.agente_cliente()
        self.config["modelo_chat"] = "cli-codex:gpt-6-luna"
        a = c.agente("chat", contar=False, sobrescrever={"modelo": "cli-claude:sonnet"})
        self.assertEqual((a.provedor.id, a.modelo), ("cli-claude", "sonnet"))
        a2 = c.agente("chat", contar=False, sobrescrever={"modelo": "nuvem:modelo-a"})
        self.assertEqual((a2.provedor.id, a2.modelo), ("cli-codex", "gpt-6-luna"))
        self.assertIsNone(c.agente("acoes", contar=False, sobrescrever={"modelo": "cli-claude:sonnet"}))

    def test_sobrescrever_esforco_e_acesso(self):
        self.instalar()
        c = self.agente_cliente()
        a = c.agente("chat", contar=False, sobrescrever={"esforco": "low", "acesso": "total"})
        self.assertEqual((a.esforco, a.acesso), ("low", "total"))
        a2 = c.agente("chat", contar=False, sobrescrever={"esforco": "--invalido", "acesso": "edicoes"})
        self.assertEqual((a2.esforco, a2.acesso), ("high", "perguntar"))

    def test_sobrescrever_conta_no_provedor_efetivo(self):
        self.instalar()
        self.instalar("claude")
        c = self.agente_cliente()
        self.config.update({"nuvem_limite_dia": "1"})
        c.agente("chat", sobrescrever={"modelo": "cli-claude:sonnet"})
        with self.assertRaises(erros.ErroLimiteDia):
            c.agente("chat", sobrescrever={"modelo": "cli-claude:sonnet"})

    def test_provedor_de_programa_sem_bloco_agente_segue_so_com_texto(self):
        self.instalar("meucli")
        self.provedor(id="meu-cli", nome="Meu CLI", protocolo="cli", auth={"tipo": "nenhuma"},
                      cli={"comando": "meucli", "formato": "claude-stream-json", "args": []},
                      capacidades={"tools": False})
        self.config["modelo_chat"] = "meu-cli:x"
        c = self.agente_cliente()
        self.assertIsNone(c.agente("chat"))
        self.assertFalse(c.rotulo("chat")["agente"])
        self.assertFalse(c.rotulo("chat")["ferramentas"])


if __name__ == "__main__":
    unittest.main()
