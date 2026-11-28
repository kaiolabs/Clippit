"""A vida do servidor do clippit-correct: o servidor de verdade (outro processo), um `llama-server` falso e um
`codex` falso (o `app-server` do agente) que demora para responder, como a assinatura de verdade.

O que estes testes protegem (um dia o chat com o Codex falhou por causa disto): sobrou um llama-server de um
servidor que morreu, preso na porta do modelo. O servidor novo não conseguia subir o dele, achava que o modelo
tinha caído e se desligava dois segundos depois, no meio da pergunta. A pergunta ao Codex morria, o cliente a
repetia (mais um pedido gasto da assinatura) e a segunda também morria."""

import json
import os
import re
import shlex
import signal
import subprocess
import sys
import tempfile
import textwrap
import threading
import time
import unittest
import urllib.request

from .test_agente_util import FAKE_CODEX
from .test_clippit_correct import ORIGINAL, SCRIPTS, portas_livres

RESPOSTA = "Oii, Kaio!"
PERGUNTA = json.dumps({"pergunta": "oii", "historico": []})

# O programa falso do Codex: o `app-server` (o chat é um agente) é o programa falso dos testes do agente, que guarda o
# que recebeu, demora `atraso` segundos e responde; o resto que o Clippit pergunta ao programa (a versão) é uma linha.
# O argumento `--marca-teste` põe a pasta temporária na linha de comando, para a limpeza achar o que sobrar.
CODEX_FALSO = """\
#!/bin/sh
case "$*" in
  *app-server*)
    CLIPPIT_FAKE_OUT={registro} CLIPPIT_FAKE_CENARIO=simple CLIPPIT_FAKE_ATRASO={atraso} \\
    CLIPPIT_FAKE_RESPOSTA={resposta} exec {python} {fake} "$@" --marca-teste={base} ;;
  *--version*) echo "codex-cli 0.171.0" ;;
esac
exit 0
"""

# O llama-server falso: serve /health na porta que recebeu e, se a porta já estiver ocupada, sai com o mesmo
# erro do de verdade. O arquivo `morrer` (ao lado dele) faz ele sair, como se tivesse caído.
LLAMA_FALSO = """\
#!{python}
import http.server, os, sys, threading, time
if "--list-devices" in sys.argv:
    sys.exit(0)
porta = int(sys.argv[sys.argv.index("--port") + 1])
class H(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass
    def do_GET(self):
        self.send_response(200 if self.path == "/health" else 404)
        self.end_headers()
try:
    srv = http.server.ThreadingHTTPServer(("127.0.0.1", porta), H)
except OSError:
    print("E srv start: couldn't bind HTTP server socket, hostname: 127.0.0.1, port: %d" % porta, flush=True)
    sys.exit(1)
threading.Thread(target=srv.serve_forever, daemon=True).start()
while not os.path.exists({morrer!r}):
    time.sleep(0.1)
os.remove({morrer!r})  # cai uma vez só: o que subir depois dele fica de pé
sys.exit(1)
"""


def vivo(pid):
    """O processo existe e não é só um zumbi esperando o pai."""
    try:
        with open(f"/proc/{pid}/stat", encoding="utf-8") as f:
            return f.read().rsplit(")", 1)[1].split()[0] != "Z"
    except (OSError, IndexError):
        return False


def esperar(condicao, segundos=20.0, passo=0.1):
    fim = time.time() + segundos
    while time.time() < fim:
        if condicao():
            return True
        time.sleep(passo)
    return bool(condicao())


class ServidorVivoTest(unittest.TestCase):
    atraso_codex = 5.0

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        base = self.tmp.name
        llama, pipe, embed = portas_livres(3)
        self.porta_llama = llama
        # Uma cópia com portas livres: o servidor de verdade do usuário pode estar rodando nas portas de sempre.
        with open(ORIGINAL, encoding="utf-8") as f:
            codigo = f.read()
        for nome, porta in (("LLAMA_PORT", llama), ("PIPE_PORT", pipe), ("EMBED_PORT", embed)):
            codigo, trocas = re.subn(rf"^{nome} = \d+", f"{nome} = {porta}", codigo, flags=re.M)
            assert trocas == 1, nome
        self.script = os.path.join(base, "bin", "clippit-correct")
        os.makedirs(os.path.dirname(self.script))
        with open(self.script, "w", encoding="utf-8") as f:
            f.write(codigo)

        self.registro = os.path.join(base, "codex-registro.jsonl")
        self.morrer = os.path.join(base, "llama-morrer")
        self.pasta_llama = os.path.join(base, "llama")
        os.makedirs(self.pasta_llama)
        self.llama_bin = os.path.join(self.pasta_llama, "llama-server")
        self.escrever_executavel(self.llama_bin, LLAMA_FALSO.format(python=sys.executable, morrer=self.morrer))
        self.pasta_codex = os.path.join(base, "programas")
        os.makedirs(self.pasta_codex)
        self.escrever_executavel(os.path.join(self.pasta_codex, "codex"), CODEX_FALSO.format(
            python=shlex.quote(sys.executable), fake=shlex.quote(FAKE_CODEX), registro=shlex.quote(self.registro),
            atraso=self.atraso_codex, resposta=shlex.quote(RESPOSTA), base=shlex.quote(base)))

        # PATH só com o codex falso: nem o chaveiro nem a placa de vídeo de verdade de quem roda o teste.
        self.env = {
            "PATH": self.pasta_codex, "HOME": os.path.join(base, "home"),
            "XDG_CONFIG_HOME": os.path.join(base, "config"), "XDG_STATE_HOME": os.path.join(base, "state"),
            "XDG_CACHE_HOME": os.path.join(base, "cache"), "XDG_RUNTIME_DIR": os.path.join(base, "run"),
            "CLIPPIT_IA_DIR": SCRIPTS,
        }
        os.makedirs(self.env["HOME"])
        os.makedirs(self.env["XDG_RUNTIME_DIR"], mode=0o700)
        self.pasta_conf = os.path.join(self.env["XDG_CONFIG_HOME"], "clippit")
        os.makedirs(self.pasta_conf)
        self.pasta_run = os.path.join(self.env["XDG_RUNTIME_DIR"], "clippit-correct")
        # Só o chat vai para a nuvem (Codex): as outras tarefas seguem no modelo local, e é por isso que o
        # servidor sobe o llama-server.
        with open(os.path.join(self.pasta_conf, "corretor.conf"), "w", encoding="utf-8") as f:
            f.write("".join(f"{k} = {v}\n" for k, v in {
                "modelo_chat": "cli-codex:gpt-6-luna", "esforco_chat": "low", "nuvem": "true",
                "idle_seconds": "3600", "aprender": "false", "llama_dir": self.pasta_llama}.items()))

        self.processos = []
        self.addCleanup(self.limpar)

    @staticmethod
    def escrever_executavel(caminho, texto):
        with open(caminho, "w", encoding="utf-8") as f:
            f.write(texto)
        os.chmod(caminho, 0o755)

    def limpar(self):
        subprocess.run([sys.executable, "-I", self.script, "--stop"], env=self.env, capture_output=True, timeout=60)
        for p in self.processos:
            if p.poll() is None:
                p.kill()
            p.wait()
        # Rede de segurança: nada deste teste pode sobrar rodando na máquina de quem testa. A pasta temporária é
        # única e aparece na linha de comando de tudo o que o teste lançou (servidor, llama-server, codex).
        for nome in os.listdir("/proc"):
            if not nome.isdigit():
                continue
            try:
                with open(f"/proc/{nome}/cmdline", "rb") as f:
                    linha = f.read().replace(b"\0", b" ").decode("utf-8", "replace")
            except OSError:
                continue
            if self.tmp.name in linha:
                try:
                    os.kill(int(nome), signal.SIGKILL)
                except OSError:
                    pass

    # ---- ajudantes

    def executar(self, *args, entrada=""):
        return subprocess.run([sys.executable, "-I", self.script, *args], input=entrada, env=self.env,
                              capture_output=True, text=True, timeout=90)

    def perguntar_em_paralelo(self):
        """Faz a pergunta numa thread e devolve (thread, resultado); o resultado se enche quando terminar."""
        resultado = {}

        def rodar():
            resultado["r"] = self.executar("--perguntar", entrada=PERGUNTA)

        thread = threading.Thread(target=rodar, daemon=True)
        thread.start()
        return thread, resultado

    def registro_do_codex(self):
        try:
            with open(self.registro, encoding="utf-8") as f:
                return [json.loads(linha) for linha in f if linha.strip()]
        except OSError:
            return []

    def chamadas_do_codex(self):
        """Uma por turno que chegou ao programa: é o que gasta a assinatura."""
        return [linha["turn_start"] for linha in self.registro_do_codex() if "turn_start" in linha]

    def pid_do_servidor(self):
        try:
            with open(os.path.join(self.pasta_run, "server.pid"), encoding="utf-8") as f:
                return int(f.read())
        except (OSError, ValueError):
            return None

    def modelo_saudavel(self):
        try:
            return urllib.request.urlopen(f"http://127.0.0.1:{self.porta_llama}/health", timeout=0.5).status == 200
        except OSError:
            return False

    def iniciar_modelo_orfao(self):
        """Um llama-server que ninguém mais gerencia, preso na porta do modelo."""
        p = subprocess.Popen([self.llama_bin, "--port", str(self.porta_llama), "-m", "modelo-antigo.gguf"],
                             start_new_session=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.processos.append(p)
        self.assertTrue(esperar(self.modelo_saudavel, 10), "o llama-server falso não subiu")
        return p

    def uso_da_nuvem(self):
        with open(os.path.join(self.env["XDG_STATE_HOME"], "clippit", "uso-nuvem.json"), encoding="utf-8") as f:
            return json.load(f)

    def conferir_resposta(self, r):
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(json.loads(r.stdout)["resposta"], RESPOSTA)


class ModeloOrfaoTest(ServidorVivoTest):
    def test_modelo_que_sobrou_nao_derruba_a_pergunta(self):
        orfao = self.iniciar_modelo_orfao()
        r = self.executar("--perguntar", entrada=PERGUNTA)
        self.conferir_resposta(r)
        chamadas = self.chamadas_do_codex()
        self.assertEqual(len(chamadas), 1, "a pergunta foi repetida: cada pedido gasta a assinatura")
        abertura = next(linha["thread_start"] for linha in self.registro_do_codex() if "thread_start" in linha)
        self.assertEqual(abertura.get("model"), "gpt-6-luna")
        self.assertEqual(chamadas[0].get("effort"), "low")
        uso = self.uso_da_nuvem()
        self.assertEqual(uso["por_provedor"]["cli-codex"],
                         {"pedidos": 1, "tokens_entrada": 10, "tokens_saida": 5})
        # O que sobrou saiu da frente e o modelo de verdade subiu no lugar.
        self.assertIsNotNone(orfao.poll(), "o llama-server que sobrou continua preso na porta")
        self.assertTrue(esperar(self.modelo_saudavel, 5), "o modelo novo não subiu")

    def test_parar_encerra_o_modelo_que_sobrou_mesmo_sem_servidor(self):
        orfao = self.iniciar_modelo_orfao()
        self.assertIsNone(self.pid_do_servidor())
        r = self.executar("--stop")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertTrue(esperar(lambda: orfao.poll() is not None, 10), "o --stop deixou o modelo na memória")
        self.assertFalse(self.modelo_saudavel())

    def test_modelo_de_outra_porta_nao_e_tocado(self):
        # Só o que está na porta do Clippit é dele: um llama-server do próprio usuário, em outra, fica em paz.
        porta_outra, = portas_livres(1)
        alheio = subprocess.Popen([self.llama_bin, "--port", str(porta_outra)], start_new_session=True,
                                  stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.processos.append(alheio)
        self.assertTrue(esperar(lambda: _saudavel(porta_outra), 10))
        self.conferir_resposta(self.executar("--perguntar", entrada=PERGUNTA))
        self.executar("--stop")
        self.assertIsNone(alheio.poll(), "um llama-server de outra porta foi encerrado")


class ServidorOcupadoTest(ServidorVivoTest):
    def esperar_pergunta_chegar_ao_codex(self):
        self.assertTrue(esperar(lambda: self.chamadas_do_codex(), 20), "a pergunta não chegou ao Codex")

    def test_parar_espera_a_pergunta_terminar(self):
        # O painel manda o --stop ao salvar uma escolha: se isso cair no meio de uma resposta, ela não se perde.
        thread, resultado = self.perguntar_em_paralelo()
        self.esperar_pergunta_chegar_ao_codex()
        self.executar("--stop")
        thread.join(60)
        self.conferir_resposta(resultado["r"])
        self.assertEqual(len(self.chamadas_do_codex()), 1)
        self.assertTrue(esperar(lambda: self.pid_do_servidor() is None, 20), "o servidor não desligou depois")

    def test_modelo_que_cai_no_meio_da_pergunta_nao_derruba_o_servidor(self):
        thread, resultado = self.perguntar_em_paralelo()
        self.esperar_pergunta_chegar_ao_codex()
        self.assertTrue(esperar(self.modelo_saudavel, 10))
        open(self.morrer, "w").close()  # o llama-server cai agora
        thread.join(60)
        self.conferir_resposta(resultado["r"])
        self.assertEqual(len(self.chamadas_do_codex()), 1)
        # Passada a pergunta, o servidor se desliga sozinho: o próximo pedido sobe um modelo novo.
        self.assertTrue(esperar(lambda: self.pid_do_servidor() is None, 20))

    def test_servidor_que_morre_no_meio_nao_repete_a_pergunta(self):
        thread, resultado = self.perguntar_em_paralelo()
        self.esperar_pergunta_chegar_ao_codex()
        os.kill(self.pid_do_servidor(), signal.SIGKILL)
        thread.join(60)
        r = resultado["r"]
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("reiniciou", r.stderr)
        time.sleep(1.5)  # tempo de uma segunda tentativa, se houvesse
        self.assertEqual(len(self.chamadas_do_codex()), 1, "a pergunta foi repetida e gastou outro pedido")


def _saudavel(porta):
    try:
        return urllib.request.urlopen(f"http://127.0.0.1:{porta}/health", timeout=0.5).status == 200
    except OSError:
        return False


if __name__ == "__main__":
    unittest.main()
