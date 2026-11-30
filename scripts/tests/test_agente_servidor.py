"""Servidor clippit-correct com agente Codex/Claude (fakes, outro processo)."""

from __future__ import annotations

import json
import os
import re
import shlex
import signal
import subprocess
import sys
import tempfile
import threading
import time
import unittest
import urllib.request

from tests.test_agente_util import FAKE_CLAUDE, FAKE_CODEX
from tests.test_clippit_correct import FRASE, ORIGINAL, SCRIPTS, portas_livres
from tests.test_correct_status import carregar_correct

FAKE_EXEC = os.path.join(os.path.dirname(__file__), "fakes", "fake_codex_exec.py")
TAREFAS = ("corretor", "chat", "assistente", "acoes", "doutor")
# O que o catálogo manda tirar do ambiente de cada programa (`remover_env`): usá-las trocaria a assinatura pela API.
def dicionario_real_disponivel():
    mod = carregar_correct()
    sp = mod.Speller()
    return sp.h is not None and sp.ok("você")


VARIAVEIS_QUE_DESVIAM_DA_ASSINATURA = {
    "cli-codex": {"OPENAI_API_KEY"},
    "cli-claude": {"ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "CLAUDE_CODE_USE_BEDROCK"},
}


def carregar_catalogo(ident):
    with open(os.path.join(SCRIPTS, "clippit_ia", "catalogo.json"), encoding="utf-8") as f:
        dados = json.load(f)
    for p in dados:
        if p.get("id") == ident:
            return p
    raise KeyError(ident)


class AgenteServidorBase(unittest.TestCase):
    provedor = "cli-codex"
    cenario = "simple"
    lento_sec = "2"  # quanto dura um turno do cenário "lento" do programa falso

    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.TemporaryDirectory()
        base = cls.tmp.name
        llama, pipe, embed = portas_livres(3)
        with open(ORIGINAL, encoding="utf-8") as f:
            codigo = f.read()
        for nome, porta in (("LLAMA_PORT", llama), ("PIPE_PORT", pipe), ("EMBED_PORT", embed)):
            codigo, trocas = re.subn(rf"^{nome} = \d+", f"{nome} = {porta}", codigo, flags=re.M)
            assert trocas == 1, nome
        cls.pipe_port = pipe
        cls.script = os.path.join(base, "bin", "clippit-correct")
        os.makedirs(os.path.dirname(cls.script))
        with open(cls.script, "w", encoding="utf-8") as f:
            f.write(codigo)
        bin_dir = os.path.join(base, "bin")
        cls.fake_log = os.path.join(base, "fake.log")
        cmd = "codex" if cls.provedor == "cli-codex" else "claude"
        com_fake = FAKE_CODEX if cls.provedor == "cli-codex" else FAKE_CLAUDE
        shim = os.path.join(bin_dir, cmd)
        exe = shlex.quote(sys.executable)
        fake = shlex.quote(com_fake)
        fake_exec = shlex.quote(FAKE_EXEC)
        fake_log = shlex.quote(cls.fake_log)
        with open(shim, "w", encoding="utf-8") as f:
            if cls.provedor == "cli-codex":
                f.write(
                    f"""#!/bin/sh
case "$*" in
  *app-server*) CLIPPIT_FAKE_OUT={fake_log} exec {exe} {fake} "$@" ;;
  *) CLIPPIT_FAKE_OUT={fake_log} exec {exe} {fake_exec} "$@" ;;
esac
"""
                )
            else:
                f.write(f'#!/bin/sh\nCLIPPIT_FAKE_OUT={fake_log} exec {exe} {fake} "$@"\n')
        os.chmod(shim, 0o755)
        # O PATH do servidor só tem os programas falsos; o `bash` é o que roda o comando que a pessoa confirma.
        os.symlink("/bin/bash", os.path.join(bin_dir, "bash"))
        vazio = os.path.join(base, "vazio")
        os.makedirs(vazio)
        cls.env = {
            "PATH": f"{bin_dir}:{vazio}",
            "HOME": os.path.join(base, "home"),
            "XDG_CONFIG_HOME": os.path.join(base, "config"),
            "XDG_STATE_HOME": os.path.join(base, "state"),
            "XDG_CACHE_HOME": os.path.join(base, "cache"),
            "XDG_RUNTIME_DIR": os.path.join(base, "run"),
            "CLIPPIT_IA_DIR": SCRIPTS,
            "CLIPPIT_FAKE_CENARIO": cls.cenario,
            "CLIPPIT_FAKE_LENTO_SEC": cls.lento_sec,
            # Onde o cenário "imagem" do Codex falso diz que salvou a imagem que gerou.
            "CLIPPIT_FAKE_IMAGEM": os.path.join(base, "imagem-fake.png"),
            # Estão no ambiente de quem abre o Clippit, mas quem paga é a assinatura: o agente não pode recebê-las.
            "OPENAI_API_KEY": "sk-teste-nao-pode-chegar",
            "ANTHROPIC_API_KEY": "sk-ant-teste-nao-pode-chegar",
            "ANTHROPIC_AUTH_TOKEN": "token-teste-nao-pode-chegar",
            "CLAUDE_CODE_USE_BEDROCK": "1",
        }
        os.makedirs(cls.env["HOME"], exist_ok=True)
        os.makedirs(cls.env["XDG_RUNTIME_DIR"], mode=0o700)
        cls.pasta_conf = os.path.join(cls.env["XDG_CONFIG_HOME"], "clippit")
        os.makedirs(os.path.join(cls.pasta_conf, "provedores.d"))
        prov = carregar_catalogo(cls.provedor)
        with open(os.path.join(cls.pasta_conf, "provedores.d", f"{cls.provedor}.json"), "w", encoding="utf-8") as f:
            json.dump(prov, f)
        cls.status_path = os.path.join(cls.env["XDG_RUNTIME_DIR"], "clippit-correct", "agente-status")
        cls.cancel_path = os.path.join(cls.env["XDG_RUNTIME_DIR"], "clippit-correct", "cancelar")
        cls.configurar_estatico()
        subprocess.run([sys.executable, "-I", cls.script, "--warm"], env=cls.env, capture_output=True, timeout=60)

    @classmethod
    def tearDownClass(cls):
        # Só os programas falsos que ESTE servidor abriu: matar por nome derrubaria os de quem roda outros testes.
        sobrando = cls._filhos_do_servidor()
        subprocess.run([sys.executable, "-I", cls.script, "--stop"], env=cls.env, capture_output=True, timeout=60)
        for pid in sobrando:
            try:
                os.kill(pid, signal.SIGKILL)
            except OSError:
                pass
        cls.tmp.cleanup()

    @classmethod
    def _filhos_do_servidor(cls):
        try:
            with open(os.path.join(cls.env["XDG_RUNTIME_DIR"], "clippit-correct", "server.pid"), encoding="utf-8") as f:
                servidor = int(f.read())
        except (OSError, ValueError):
            return []
        r = subprocess.run(["pgrep", "-P", str(servidor), "-f", "fake_(codex_app_server|claude_stream)"],
                           capture_output=True, text=True)
        return [int(x) for x in r.stdout.split()]

    @classmethod
    def configurar_estatico(cls, **extras):
        conf = {"modelo_chat": f"{cls.provedor}:padrao", "ia_chat": "true",
                "ia_corretor": "false", "ia_assistente": "false", "ia_acoes": "false", "ia_doutor": "false",
                "nuvem": "true", "idle_seconds": "3600", "aprender": "false", "ia": "true"}
        conf.update(extras)
        with open(os.path.join(cls.pasta_conf, "corretor.conf"), "w", encoding="utf-8") as f:
            f.write("".join(f"{k} = {v}\n" for k, v in conf.items()))

    def setUp(self):
        for caminho in (self.fake_log, self.fake_log + ".ambiente"):
            try:
                os.unlink(caminho)
            except OSError:
                pass

    def post(self, corpo, caminho="/ask", timeout=120):
        url = f"http://127.0.0.1:{self.pipe_port}{caminho}"
        dados = json.dumps(corpo, ensure_ascii=False).encode() if isinstance(corpo, dict) else corpo.encode()
        req = urllib.request.Request(url, dados, {"Content-Type": "text/plain; charset=utf-8"})
        with urllib.request.urlopen(req, timeout=timeout) as r:
            if caminho == "/correct":
                return r.read().decode()
            return json.loads(r.read().decode())

    def ler_log_fake(self):
        if not os.path.exists(self.fake_log):
            return []
        with open(self.fake_log, encoding="utf-8") as f:
            return [json.loads(ln) for ln in f if ln.strip()]

    def uso_registrado(self):
        """O que o servidor anotou do programa deste teste no limite do dia: pedidos e tokens."""
        caminho = os.path.join(self.env["XDG_STATE_HOME"], "clippit", "uso-nuvem.json")
        try:
            with open(caminho, encoding="utf-8") as f:
                dados = json.load(f)
        except (OSError, ValueError):
            dados = {}
        bruto = (dados.get("por_provedor") or {}).get(self.provedor) or {}
        return {k: int(bruto.get(k) or 0) for k in ("pedidos", "tokens_entrada", "tokens_saida")}

    def uso_desde(self, antes):
        agora = self.uso_registrado()
        return {k: agora[k] - antes[k] for k in agora}

    def pid_do_servidor(self):
        with open(os.path.join(self.env["XDG_RUNTIME_DIR"], "clippit-correct", "server.pid"), encoding="utf-8") as f:
            return int(f.read())

    def programas_abertos_pelo_servidor(self):
        """PIDs dos programas falsos que ESTE servidor abriu (não pega os de outros testes rodando juntos)."""
        return self._filhos_do_servidor()

    def ambiente_que_o_programa_viu(self):
        """Uma lista por processo do programa falso: as variáveis de assinatura que chegaram até ele."""
        try:
            with open(self.fake_log + ".ambiente", encoding="utf-8") as f:
                return [json.loads(ln) for ln in f if ln.strip()]
        except OSError:
            return []

    def conferir_que_a_chave_de_api_nao_chegou(self):
        proibidas = VARIAVEIS_QUE_DESVIAM_DA_ASSINATURA[self.provedor]
        vistos = self.ambiente_que_o_programa_viu()
        self.assertTrue(vistos, "o programa falso não registrou o ambiente que recebeu")
        for presentes in vistos:
            self.assertEqual(sorted(set(presentes) & proibidas), [], f"chegaram ao programa: {presentes}")

    def ler_status(self):
        try:
            with open(self.status_path, encoding="utf-8") as f:
                return json.loads(f.read())
        except (OSError, json.JSONDecodeError):
            return None


class CodexRespostaTest(AgenteServidorBase):
    def test_resposta_e_instrucoes(self):
        r = self.post({"pergunta": "olá", "historico": []})
        self.assertIn("mundo", r["resposta"].lower())
        self.assertFalse(r.get("aprovar"))
        logs = self.ler_log_fake()
        instr = ""
        for item in logs:
            ts = item.get("thread_start") or {}
            instr = ts.get("developerInstructions") or instr
        self.assertNotIn("só conversa", instr.lower())
        self.assertNotIn("nao consegue", instr.lower())
        self.assertIn("sandbox", instr.lower())
        self.assertNotIn("executar_comando", instr)
        self.conferir_que_a_chave_de_api_nao_chegou()
        st = self.ler_status()
        self.assertIsNotNone(st)
        self.assertFalse(st.get("pensando"))

    def test_o_mcp_do_clippit_sobe_so_com_o_que_a_config_repassa(self):
        """Quem abre o servidor MCP é o Codex, que só repassa o `env` do bloco: o pacote `clippit_ia` tem de ser achado
        mesmo assim (com o script fora da pasta do pacote, como na instalação do Nix)."""
        self.post({"pergunta": "olá", "historico": []})
        inicios = [i["thread_start"] for i in self.ler_log_fake() if "thread_start" in i]
        bloco = inicios[-1]["config"]["mcp_servers"]["clippit"]
        self.assertEqual(bloco["env"].get("CLIPPIT_IA_DIR"), SCRIPTS)
        # Só o PATH, o HOME e o que o bloco manda: nada do ambiente do servidor (nem o CLIPPIT_IA_DIR dele).
        env = {"PATH": os.environ["PATH"], "HOME": self.env["HOME"], **bloco["env"]}
        # O script que o servidor usa é uma cópia fora do pacote: é o caso em que só o `env` do bloco salva.
        self.assertNotEqual(os.path.dirname(bloco["args"][-2]), SCRIPTS)
        inicio = {"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18"}}
        r = subprocess.run([bloco["command"], *bloco["args"]], input=json.dumps(inicio) + "\n", env=env,
                           capture_output=True, text=True, timeout=20)
        self.assertIn('"serverInfo"', r.stdout, r.stderr[-500:])


class CodexImagemTest(AgenteServidorBase):
    cenario = "imagem"

    def test_a_imagem_gerada_chega_a_tela_como_arquivo_do_passo(self):
        # O Codex de verdade manda o PNG inteiro em base64 numa linha só (aqui, 5 MiB). A tela lê o status a cada
        # 250 ms e, ao fim, o último: o passo "Gerando imagem" tem de estar lá, com o arquivo.
        imagem = self.env["CLIPPIT_FAKE_IMAGEM"]
        with open(imagem, "wb") as f:
            f.write(b"\x89PNG\r\n\x1a\n")  # o servidor só confere que o arquivo existe e a extensão
        r = self.post({"pergunta": "gere uma praia", "historico": []})
        self.assertIn("mundo", r["resposta"].lower())
        passo = next(p for p in self.ler_status()["passos"] if p["ferramenta"] == "imagem")
        self.assertEqual((passo["titulo"], passo["estado"]), ("Gerando imagem", "feito"))
        self.assertEqual([(a["caminho"], a["tipo"], a["acao"]) for a in passo["arquivos"]], [(imagem, "imagem", "gerado")])


class CodexAprovacaoTest(AgenteServidorBase):
    cenario = "aprovacao_comando"

    def test_permitir(self):
        antes = self.uso_registrado()
        r1 = self.post({"pergunta": "apague", "historico": []})
        ap = r1["aprovar"]
        self.assertEqual(self.uso_desde(antes)["pedidos"], 1, "o pedido conta ao perguntar, não ao aprovar")
        r2 = self.post({"pergunta": "x", "historico": [], "aprovacao": {"id": ap["id"], "decisao": "permitir"}})
        self.assertIsNone(r2.get("aprovar"))
        # Os tokens da pergunta inteira entram no fim, mesmo vindo de uma retomada, e o pedido não conta de novo.
        self.assertEqual(self.uso_desde(antes), {"pedidos": 1, "tokens_entrada": 10, "tokens_saida": 5})

    def test_negar(self):
        r1 = self.post({"pergunta": "x", "historico": []})
        ap = r1["aprovar"]
        r2 = self.post({"pergunta": "x", "historico": [], "aprovacao": {"id": ap["id"], "decisao": "negar"}})
        self.assertIsNone(r2.get("aprovar"))

    def test_nova_pergunta_descarta_aprovacao(self):
        r1 = self.post({"pergunta": "a", "historico": []})
        self.post({"pergunta": "b", "historico": []})
        r3 = self.post({"pergunta": "a", "historico": [], "aprovacao": {"id": r1["aprovar"]["id"], "decisao": "permitir"}})
        self.assertIn("expirou", r3["resposta"].lower())

    def test_cancelar_encerra_o_programa_sem_aprovar_nem_negar(self):
        # A tela fechou o cartão sem a pessoa decidir: o programa não pode ficar parado esperando até a aprovação vencer.
        antes = self.uso_registrado()
        r1 = self.post({"pergunta": "apague", "historico": []})
        ap = r1["aprovar"]
        self.assertEqual(len(self.programas_abertos_pelo_servidor()), 1, "o programa devia estar esperando a aprovação")
        r2 = self.post({"pergunta": "", "historico": [], "aprovacao": {"id": ap["id"], "decisao": "cancelar"}})
        self.assertEqual(r2["resposta"], "Cancelado.")
        self.assertIsNone(r2.get("aprovar"))
        self.assertEqual(self.programas_abertos_pelo_servidor(), [], "o programa continuou rodando")
        # O pedido contou ao perguntar; o turno que ficou pela metade não traz tokens para somar.
        self.assertEqual(self.uso_desde(antes), {"pedidos": 1, "tokens_entrada": 0, "tokens_saida": 0})
        # E a mesma aprovação não vale mais.
        r3 = self.post({"pergunta": "a", "historico": [], "aprovacao": {"id": ap["id"], "decisao": "permitir"}})
        self.assertIn("expirou", r3["resposta"].lower())

    def test_cancelar_uma_aprovacao_que_nao_existe_nao_da_erro(self):
        r = self.post({"pergunta": "", "historico": [], "aprovacao": {"id": "nao-existe", "decisao": "cancelar"}})
        self.assertIn("expirou", r["resposta"].lower())


class CodexDuasAprovacoesTest(AgenteServidorBase):
    """Um comando atrás do outro: cada aprovação é uma ida ao servidor, e a sessão tem de seguir viva entre elas."""

    cenario = "duas_aprovacoes"

    def _pedir_duas_vezes(self):
        r1 = self.post({"pergunta": "apague", "historico": []})
        ap1 = r1["aprovar"]
        self.assertIsNotNone(ap1)
        r2 = self.post({"pergunta": "apague", "historico": [], "aprovacao": {"id": ap1["id"], "decisao": "permitir"}})
        ap2 = r2["aprovar"]
        self.assertIsNotNone(ap2, f"a segunda aprovação não chegou: {r2.get('resposta')}")
        self.assertNotEqual(ap2["id"], ap1["id"])
        return ap2

    def test_segunda_aprovacao_chega_e_a_resposta_final_tambem(self):
        ap2 = self._pedir_duas_vezes()
        r3 = self.post({"pergunta": "apague", "historico": [], "aprovacao": {"id": ap2["id"], "decisao": "permitir"}})
        self.assertIsNone(r3.get("aprovar"))
        self.assertTrue(r3["resposta"].strip())
        self.assertNotIn("expirou", r3["resposta"].lower())

    def test_negar_a_segunda(self):
        ap2 = self._pedir_duas_vezes()
        r3 = self.post({"pergunta": "apague", "historico": [], "aprovacao": {"id": ap2["id"], "decisao": "negar"}})
        self.assertIsNone(r3.get("aprovar"))
        self.assertNotIn("expirou", r3["resposta"].lower())


class CodexMiscTest(AgenteServidorBase):
    def test_aprovacao_expirada(self):
        r = self.post({"pergunta": "x", "historico": [], "aprovacao": {"id": "nao-existe", "decisao": "permitir"}})
        self.assertIn("expirou", r["resposta"].lower())


class CodexSemAppTest(AgenteServidorBase):
    cenario = "sem_app"

    def test_fallback(self):
        r = self.post({"pergunta": "oi", "historico": []})
        self.assertTrue(any("antigo demais" in p for p in r.get("passos") or []))
        self.assertIn("só com texto", r["resposta"])

    def test_o_fallback_conta_um_pedido_so(self):
        antes = self.uso_registrado()
        self.post({"pergunta": "oi", "historico": []})
        self.assertEqual(self.uso_desde(antes)["pedidos"], 1, "o pedido do agente devia ter sido devolvido")

    def test_comando_confirmado_nao_roda_duas_vezes_no_fallback(self):
        """O comando que a pessoa confirmou roda uma vez, mesmo que o programa não tenha o modo com ferramentas."""
        marca = os.path.join(self.tmp.name, "rodou.txt")
        r = self.post({"pergunta": "rode", "historico": [], "confirmado": f"echo x >> {shlex.quote(marca)}"})
        with open(marca, encoding="utf-8") as f:
            self.assertEqual(f.read().splitlines(), ["x"], "o comando rodou mais de uma vez")
        self.assertTrue(any("Rodando comando" in p for p in r.get("passos") or []), r.get("passos"))
        # A saída do comando continua na tela, mesmo com o texto assumindo a resposta.
        self.assertEqual([s.get("comando") for s in r.get("saidas") or []], [f"echo x >> {shlex.quote(marca)}"])

    def test_o_aviso_chega_a_tela(self):
        # O chat do lançador mostra os passos do arquivo de status, não os da resposta.
        self.post({"pergunta": "oi", "historico": []})
        status = self.ler_status()
        self.assertIsNotNone(status)
        avisos = [p for p in status["passos"] if p.get("estado") == "info" and "antigo demais" in p.get("detalhe", "")]
        self.assertEqual(len(avisos), 1, status["passos"])
        # E o "este modelo não usa ferramentas" não repete a mesma notícia.
        self.assertFalse([p for p in status["passos"] if "não usa ferramentas" in p.get("titulo", "")])


class CodexAutomaticoIndisponivelTest(AgenteServidorBase):
    """O Codex não aceita o modo automático: o chat segue COM as ferramentas, em "perguntar", e avisa."""

    cenario = "auto_indisponivel"

    @classmethod
    def configurar_estatico(cls, **extras):
        super().configurar_estatico(acesso_chat="automatico", **extras)

    def _inicios_de_thread(self):
        return [item["thread_start"] for item in self.ler_log_fake() if "thread_start" in item]

    def test_rebaixa_para_perguntar_com_as_ferramentas_e_lembra_para_as_proximas(self):
        antes = self.uso_registrado()
        r = self.post({"pergunta": "olá", "historico": []})
        # Respondeu pelo agente (não "só com texto") e disse o que aconteceu.
        self.assertIn("mundo", r["resposta"].lower())
        passos = r.get("passos") or []
        self.assertTrue(any("Modo automático indisponível" in p for p in passos), passos)
        self.assertFalse(any("antigo demais" in p for p in passos), passos)
        inicios = self._inicios_de_thread()
        self.assertEqual([i.get("approvalsReviewer") for i in inicios], ["auto_review", "user"])
        self.assertEqual(inicios[-1].get("approvalPolicy"), "on-request")
        self.assertEqual(inicios[-1].get("sandbox"), "read-only")
        # As ferramentas do Clippit foram junto na tentativa que valeu.
        self.assertIn("clippit", (inicios[-1].get("config") or {}).get("mcp_servers", {}))
        # O pedido que não chegou a sair foi devolvido: a tentativa que valeu é a única que conta.
        self.assertEqual(self.uso_desde(antes)["pedidos"], 1)

        # Na pergunta seguinte o servidor já sabe: abre direto em "perguntar", sem subir um processo para falhar.
        for caminho in (self.fake_log, self.fake_log + ".ambiente"):
            try:
                os.unlink(caminho)
            except OSError:
                pass
        r2 = self.post({"pergunta": "de novo", "historico": []})
        self.assertIn("mundo", r2["resposta"].lower())
        self.assertEqual([i.get("approvalsReviewer") for i in self._inicios_de_thread()], ["user"])
        self.assertTrue(any("Modo automático indisponível" in p for p in r2.get("passos") or []))


class CorretorEmAssinaturaTest(AgenteServidorBase):
    """O Corretor aponta para o Codex (assinatura, lenta para o que se digita) e a máquina não tem o llama-server."""

    @classmethod
    def configurar_estatico(cls, **extras):
        super().configurar_estatico(ia_corretor="true", modelo_corretor="cli-codex:padrao", **extras)

    def _aviso(self):
        caminho = os.path.join(self.env["XDG_RUNTIME_DIR"], "clippit-correct", "corretor-aviso")
        with open(caminho, encoding="utf-8") as f:
            return json.load(f)

    @unittest.skipUnless(dicionario_real_disponivel(), "hunspell/dicionários pt_BR não instalados")
    def test_servidor_de_pe_e_corretor_cai_para_o_dicionario_com_o_motivo(self):
        # O servidor não pode cair só porque o modelo local que serviria de reserva não abre.
        antes = self.uso_registrado()
        corrigido = self.post("oi voce esta ai", "/correct")
        self.assertIn("você", corrigido)
        aviso = self._aviso()
        self.assertEqual(aviso["codigo"], "provedor_lento")
        self.assertIn("Escolha outro modelo", aviso["texto"])
        # A assinatura não foi chamada para corrigir texto (não gasta o limite do plano à toa).
        self.assertEqual(self.uso_desde(antes)["pedidos"], 0)

    def test_o_chat_segue_funcionando(self):
        r = self.post({"pergunta": "oi", "historico": []})
        self.assertIn("mundo", r["resposta"].lower())


class CodexAuthTest(AgenteServidorBase):
    cenario = "auth"

    def test_auth(self):
        r = self.post({"pergunta": "oi", "historico": []})
        self.assertIn("entrar", r["resposta"].lower())


class CodexLentoTest(AgenteServidorBase):
    cenario = "lento"
    lento_sec = "25"  # o turno só acabaria daqui a 25 s: o que passar disso é o Parar não funcionando

    def parar(self):
        os.makedirs(os.path.dirname(self.cancel_path), exist_ok=True)
        open(self.cancel_path, "w").close()

    def test_parar(self):
        resultado = [None]
        antes = self.uso_registrado()

        def rodar():
            resultado[0] = self.post({"pergunta": "demora", "historico": []}, timeout=90)

        th = threading.Thread(target=rodar)
        th.start()
        time.sleep(0.6)
        t0 = time.monotonic()
        self.parar()
        th.join(40)
        self.assertEqual(resultado[0]["resposta"], "Parado.")
        self.assertLess(time.monotonic() - t0, 12.0, "o Parar esperou o turno do programa acabar")
        self.assertEqual(self.programas_abertos_pelo_servidor(), [], "o programa continuou rodando")
        self.assertEqual(self.uso_desde(antes)["pedidos"], 1, "o Parar devolveu um pedido que já tinha saído")

    def test_correct_nao_bloqueia(self):
        def lento():
            self.post({"pergunta": "demora", "historico": []}, timeout=90)

        th = threading.Thread(target=lento)
        th.start()
        time.sleep(0.5)
        t0 = time.time()
        self.post(FRASE, caminho="/correct", timeout=30)
        self.assertLess(time.time() - t0, 2.0)
        self.parar()
        th.join(40)


class CodexStopTest(AgenteServidorBase):
    cenario = "aprovacao_comando"

    def test_stop_fecha_pendente(self):
        r = self.post({"pergunta": "x", "historico": []})
        self.assertIsNotNone(r.get("aprovar"))
        abertos = self.programas_abertos_pelo_servidor()
        self.assertEqual(len(abertos), 1, "o programa devia estar parado esperando a aprovação")
        os.kill(self.pid_do_servidor(), signal.SIGTERM)
        esperar_ate = time.monotonic() + 8
        while time.monotonic() < esperar_ate and os.path.exists(f"/proc/{abertos[0]}"):
            time.sleep(0.1)
        self.assertFalse(os.path.exists(f"/proc/{abertos[0]}"), "o programa sobrou depois de desligar o servidor")


class ClaudeServidorTest(AgenteServidorBase):
    provedor = "cli-claude"

    def test_simples(self):
        r = self.post({"pergunta": "oi", "historico": []})
        self.assertIn("Linux", r["resposta"])
        self.conferir_que_a_chave_de_api_nao_chegou()


class PerguntarTerminalTest(AgenteServidorBase):
    @classmethod
    def configurar_estatico(cls, **extras):
        super().configurar_estatico(modo_chat="terminal", **extras)

    def test_perguntar_abre_terminal(self):
        fake_term = os.path.join(os.path.dirname(self.script), "fake-terminal")
        with open(fake_term, "w", encoding="utf-8") as f:
            # Um argumento por linha: é o que o terminal de verdade receberia para rodar.
            f.write('#!/bin/sh\nprintf "%s\\n" "$@" > ' + shlex.quote(self.fake_log + ".term") + "\n")
        os.chmod(fake_term, 0o755)
        env = dict(self.env)
        env["TERMINAL"] = fake_term
        r = subprocess.run(
            [sys.executable, "-I", self.script, "--perguntar"],
            input=json.dumps({"pergunta": "como vai?"}),
            env=env,
            capture_output=True,
            text=True,
            timeout=30,
        )
        self.assertEqual(r.returncode, 0, r.stderr)
        saida = json.loads(r.stdout)
        self.assertEqual(saida["resposta"], "Abri o Codex no fake-terminal com a sua pergunta.")
        self.assertTrue(os.path.exists(self.fake_log + ".term"))
        with open(self.fake_log + ".term", encoding="utf-8") as f:
            recebido = f.read().splitlines()
        # O terminal já aberto usa o ambiente da sessão, não o nosso: a chave de API sai de dentro do embrulho.
        i = recebido.index("env")
        self.assertEqual(recebido[i:i + 3], ["env", "-u", "OPENAI_API_KEY"], recebido)
        self.assertIn(self.env["HOME"], recebido)
        self.assertEqual(recebido[-1], "como vai?")


class ClaudeDuasAprovacoesTest(AgenteServidorBase):
    provedor = "cli-claude"
    cenario = "duas_aprovacoes"

    def test_duas_aprovacoes_seguidas(self):
        r1 = self.post({"pergunta": "x", "historico": []})
        ap1 = r1["aprovar"]
        r2 = self.post({"pergunta": "x", "historico": [], "aprovacao": {"id": ap1["id"], "decisao": "permitir"}})
        ap2 = r2["aprovar"]
        self.assertIsNotNone(ap2, f"a segunda aprovação não chegou: {r2.get('resposta')}")
        self.assertNotEqual(ap2["id"], ap1["id"])
        r3 = self.post({"pergunta": "x", "historico": [], "aprovacao": {"id": ap2["id"], "decisao": "permitir"}})
        self.assertIsNone(r3.get("aprovar"))
        self.assertIn("Permitido", r3["resposta"])


class ClaudeAprovacaoTest(AgenteServidorBase):
    provedor = "cli-claude"
    cenario = "aprovacao"

    def test_aprovacao(self):
        r1 = self.post({"pergunta": "x", "historico": []})
        self.assertIsNotNone(r1.get("aprovar"))
        ap = r1["aprovar"]
        r2 = self.post({"pergunta": "x", "historico": [], "aprovacao": {"id": ap["id"], "decisao": "permitir"}})
        self.assertIsNone(r2.get("aprovar"))


if __name__ == "__main__":
    unittest.main()