import io
import json
import threading
import unittest
from datetime import datetime
from unittest import mock

from clippit_ia.agente import passos, processo
from tests.test_agente_util import params_codex


class ComandoLegivelTest(unittest.TestCase):
    def test_tira_o_shell_de_login_que_o_codex_poe_em_volta(self):
        casos = {
            "/usr/bin/zsh -lc 'uname -sr'": "uname -sr",
            "bash -lc \"cd /tmp && ls -la\"": "cd /tmp && ls -la",
            "/bin/sh -c 'echo \"oi mundo\"'": 'echo "oi mundo"',
            "dash -c 'printf oi > /tmp/a.txt'": "printf oi > /tmp/a.txt",
            "  /usr/bin/bash -lc 'ls'  ": "ls",
            "zsh -ic 'git status'": "git status",
        }
        for entrada, esperado in casos.items():
            with self.subTest(entrada=entrada):
                self.assertEqual(passos.comando_legivel(entrada), esperado)

    def test_o_script_de_varias_linhas_continua_inteiro(self):
        self.assertEqual(passos.comando_legivel("bash -lc 'a\nb && c'"), "a\nb && c")

    def test_o_que_nao_e_exatamente_shell_flag_script_fica_como_veio(self):
        casos = [
            "ls -la /tmp",
            "bash script.sh",
            "bash -lc 'a' extra",  # argumento sobrando: não é o embrulho
            "bash -x -c 'ls'",
            "python3 -c 'print(1)'",  # -c de outro programa
            "env FOO=1 bash -lc 'ls'",
            "bash -lc 'aspas abertas",  # shlex não entende: mostra o texto cru
            "bash -lc ''",  # embrulho vazio: não troca o comando por nada
        ]
        for entrada in casos:
            with self.subTest(entrada=entrada):
                self.assertEqual(passos.comando_legivel(entrada), entrada.strip())

    def test_vazio_ou_none(self):
        self.assertEqual(passos.comando_legivel(""), "")
        self.assertEqual(passos.comando_legivel(None), "")


class StatusTest(unittest.TestCase):
    def test_normalizar_status_junta_os_dois_estilos_do_codex(self):
        for status in ("inProgress", "in_progress", "in-progress", "INPROGRESS"):
            with self.subTest(status=status):
                self.assertEqual(passos.normalizar_status(status), "inprogress")
        self.assertEqual(passos.normalizar_status(None), "")

    def test_em_andamento_em_qualquer_estilo(self):
        for status in ("inProgress", "in_progress"):
            with self.subTest(status=status):
                self.assertEqual(passos.concluir_execucao(status, None)[0], "rodando")
                self.assertEqual(passos.concluir_arquivo(status), ("rodando", ""))
                self.assertEqual(passos.concluir_mcp(status), ("rodando", ""))
                self.assertEqual(passos.concluir_imagem(status), ("rodando", ""))

    def test_imagem_concluida_ou_falha(self):
        self.assertEqual(passos.concluir_imagem("completed"), ("feito", ""))
        for status in ("failed", "error", "declined", "cancelled"):
            with self.subTest(status=status):
                self.assertEqual(passos.concluir_imagem(status), ("erro", ""))
        # Uma falha informada vale mesmo que o status venha como se tivesse dado certo.
        self.assertEqual(passos.concluir_imagem("completed", {"type": "outraFalha"})[0], "erro")

    def test_imagem_sem_cota_diz_ate_quando(self):
        renova = 1700003600
        hora = datetime.fromtimestamp(renova).strftime("%H:%M")
        falha = {"type": "usageLimitExceeded", "limitId": "images", "resetsAt": renova}
        self.assertEqual(passos.concluir_imagem("failed", falha), ("erro", f"limite de imagens atingido (renova às {hora})"))
        sem_hora = {"type": "usageLimitExceeded", "resetsAt": None}
        self.assertEqual(passos.concluir_imagem("failed", sem_hora), ("erro", "limite de imagens atingido"))


class ArquivosDoPassoTest(unittest.TestCase):
    def arq(self, nome: str) -> dict:
        return {"caminho": f"/tmp/{nome}", "nome": nome, "tipo": "imagem", "acao": "gerado"}

    def registro(self) -> passos.RegistroPassos:
        reg = passos.RegistroPassos()
        reg.iniciar("k", "imagem", "Gerando imagem")
        return reg

    def test_passo_so_tem_arquivos_quando_ha(self):
        self.assertNotIn("arquivos", passos.novo_passo("comando", "Rodando comando"))
        self.assertNotIn("arquivos", passos.novo_passo("comando", "Rodando comando", arquivos=[]))
        self.assertEqual(passos.novo_passo("imagem", "x", arquivos=[self.arq("a.png")])["arquivos"], [self.arq("a.png")])

    def test_anexar_sem_repetir_caminho(self):
        reg = self.registro()
        reg.anexar_arquivos("k", [self.arq("a.png"), self.arq("a.png")])
        reg.anexar_arquivos("k", [self.arq("a.png"), self.arq("b.png")])
        self.assertEqual([a["nome"] for a in reg.obter("k")["arquivos"]], ["a.png", "b.png"])

    def test_anexar_respeita_o_teto(self):
        reg = self.registro()
        reg.anexar_arquivos("k", [self.arq(f"{i}.png") for i in range(passos.MAX_ARQUIVOS_POR_PASSO + 3)])
        reg.anexar_arquivos("k", [self.arq("outra.png")])
        self.assertEqual(len(reg.obter("k")["arquivos"]), passos.MAX_ARQUIVOS_POR_PASSO)

    def test_anexar_nada_nao_cria_a_chave(self):
        reg = self.registro()
        reg.anexar_arquivos("k", [])
        reg.anexar_arquivos("k", [None, "texto", {"nome": "sem caminho"}])
        reg.anexar_arquivos("outro-passo", [self.arq("a.png")])
        self.assertNotIn("arquivos", reg.obter("k"))

    def test_caminhos_atribuidos_a_todos_os_passos(self):
        reg = self.registro()
        reg.iniciar("j", "arquivo", "Editando arquivos")
        reg.anexar_arquivos("k", [self.arq("a.png")])
        reg.anexar_arquivos("j", [self.arq("b.png")])
        self.assertEqual(reg.caminhos_atribuidos(), {"/tmp/a.png", "/tmp/b.png"})

    def test_caminho_da_entrada_do_claude(self):
        self.assertEqual(passos.caminho_da_entrada_claude({"file_path": "/a"}), "/a")
        self.assertEqual(passos.caminho_da_entrada_claude({"notebook_path": "/n.ipynb"}), "/n.ipynb")
        self.assertEqual(passos.caminho_da_entrada_claude({"path": "/p"}), "/p")
        self.assertEqual(passos.caminho_da_entrada_claude(["não é dict"]), "")


class FalsoProcesso:
    """O suficiente de um `Popen` para o leitor de stdout: as linhas de um texto e o fim."""

    def __init__(self, texto: str):
        self.stdout = io.StringIO(texto)

    def poll(self):
        return 0


def json_linha(obj) -> str:
    return json.dumps(obj) + "\n"


class LimiteLinhaTest(unittest.TestCase):
    def ler(self, texto: str) -> list:
        dono = processo.ProcessoLinhas(params_codex("simple"), [])
        processo._ler_stdout(FalsoProcesso(texto), dono, threading.Event())
        saida = []
        while not dono._fila.empty():
            saida.append(dono._fila.get_nowait())
        return saida

    def test_o_png_em_base64_do_codex_cabe_numa_linha(self):
        # O `result` de uma imagem gerada passa de 3 MiB (e de 4 MiB nas maiores): tem de chegar inteiro.
        item = {"method": "item/completed", "params": {"item": {"result": "A" * (5 * 1024 * 1024)}}}
        self.assertEqual(self.ler(json_linha(item)), [item, None])

    def test_linha_acima_do_limite_e_recusada(self):
        with mock.patch.object(processo, "_LIMITE_LINHA", 1024):
            self.assertEqual(self.ler(json_linha({"d": "x" * 2048})), [{"_erro": "linha_grande"}, None])
            self.assertEqual(self.ler(json_linha({"d": "x"})), [{"d": "x"}, None])


if __name__ == "__main__":
    unittest.main()
