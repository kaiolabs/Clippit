import os
import stat
import subprocess
import tempfile
import unittest
from types import SimpleNamespace

from clippit_ia import programas

# Um nome que nenhuma máquina tem: os testes não podem achar o programa de verdade de quem roda.
NOME = "clippit-programa-de-teste"


class CasaFalsa(unittest.TestCase):
    """Uma casa e um PATH de mentira: nada aqui olha para a máquina de quem roda os testes."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.casa = os.path.join(self.tmp.name, "casa")
        os.makedirs(self.casa)
        self.ambiente = {"PATH": ""}

    def tearDown(self):
        self.tmp.cleanup()

    def programa(self, pasta, nome=NOME, executavel=True):
        """Cria `pasta/nome` (relativo à casa, ou absoluto) e devolve o caminho."""
        pasta = pasta if os.path.isabs(pasta) else os.path.join(self.casa, pasta)
        os.makedirs(pasta, exist_ok=True)
        caminho = os.path.join(pasta, nome)
        with open(caminho, "w", encoding="utf-8") as f:
            f.write("#!/bin/sh\nexit 0\n")
        os.chmod(caminho, stat.S_IRWXU if executavel else stat.S_IRUSR | stat.S_IWUSR)
        return caminho

    def achar(self, procurar=(), nome=NOME):
        return programas.localizar(nome, procurar, ambiente=self.ambiente, home=self.casa)


class LocalizarTest(CasaFalsa):
    def test_acha_no_path(self):
        caminho = self.programa(os.path.join(self.tmp.name, "bin"))
        self.ambiente["PATH"] = os.path.dirname(caminho)
        achado = self.achar()
        self.assertEqual(achado.caminho, caminho)

    def test_acha_em_local_bin_mesmo_fora_do_path(self):
        # O caso real: a sessão gráfica não tem ~/.local/bin no PATH.
        caminho = self.programa(".local/bin")
        achado = self.achar()
        self.assertEqual(achado.caminho, caminho)
        self.assertEqual(achado.origem, "~/.local/bin")

    def test_pastas_de_sempre_do_node(self):
        for pasta in (".bun/bin", ".npm-global/bin", ".volta/bin"):
            with self.subTest(pasta):
                caminho = self.programa(pasta, nome=NOME + pasta.split("/")[0].strip("."))
                achado = self.achar(nome=os.path.basename(caminho))
                self.assertEqual(achado.caminho, caminho)

    def test_path_vence_as_pastas_de_sempre(self):
        self.programa(".local/bin")
        do_path = self.programa(os.path.join(self.tmp.name, "bin"))
        self.ambiente["PATH"] = os.path.dirname(do_path)
        self.assertEqual(self.achar().caminho, do_path)

    def test_nvm_pega_a_versao_mais_nova_comparando_numeros(self):
        # "v9" é menor que "v22", embora venha depois na ordem alfabética.
        for versao in ("v9.0.0", "v22.1.0", "v20.9.0"):
            self.programa(f".nvm/versions/node/{versao}/bin")
        achado = self.achar()
        self.assertIn("/v22.1.0/", achado.caminho)

    def test_programa_dentro_de_extensao_de_editor(self):
        caminho = self.programa(".cursor/extensions/openai.chatgpt-26.1120.50957-linux-x64/bin/linux-x86_64")
        procurar = [{"glob": ".cursor/extensions/openai.chatgpt-*/bin/*/" + NOME, "origem": "extensão do Cursor"}]
        achado = self.achar(procurar)
        self.assertEqual(achado.caminho, caminho)
        self.assertEqual(achado.origem, "extensão do Cursor")

    def test_extensao_mais_nova_vence(self):
        self.programa(".cursor/extensions/openai.chatgpt-26.200.1-linux-x64/bin/linux-x86_64")
        nova = self.programa(".cursor/extensions/openai.chatgpt-26.1120.50957-linux-x64/bin/linux-x86_64")
        self.programa(".cursor/extensions/openai.chatgpt-25.9.9-linux-x64/bin/linux-x86_64")
        procurar = [{"glob": ".cursor/extensions/openai.chatgpt-*/bin/*/" + NOME, "origem": "extensão do Cursor"}]
        self.assertEqual(self.achar(procurar).caminho, nova)

    def test_extensao_so_vale_depois_do_resto(self):
        de_sempre = self.programa(".local/bin")
        self.programa(".cursor/extensions/openai.chatgpt-26.1-linux-x64/bin/x")
        procurar = [{"glob": ".cursor/extensions/openai.chatgpt-*/bin/*/" + NOME}]
        self.assertEqual(self.achar(procurar).caminho, de_sempre)

    def test_extensao_sem_origem_usa_a_pasta(self):
        self.programa(".vscode/extensions/x-1.0.0/bin")
        achado = self.achar([{"glob": ".vscode/extensions/x-*/bin/" + NOME}])
        self.assertEqual(achado.origem, "~/.vscode/extensions/x-1.0.0/bin")

    def test_padroes_fora_da_casa_sao_ignorados(self):
        fora = self.programa(os.path.join(self.tmp.name, "fora"))
        for padrao in (fora, os.path.join(os.path.dirname(fora), "*", NOME), "../fora/" + NOME,
                       ".local/../../fora/" + NOME, "", None, 3):
            with self.subTest(padrao=padrao):
                self.assertIsNone(self.achar([{"glob": padrao}]))
        self.assertIsNone(self.achar(["não é um dict", None]))

    def test_ignora_arquivo_sem_permissao_de_execucao(self):
        self.programa(".local/bin", executavel=False)
        self.assertIsNone(self.achar())

    def test_ignora_pasta_com_o_nome_do_programa(self):
        os.makedirs(os.path.join(self.casa, ".local", "bin", NOME))
        self.assertIsNone(self.achar())

    def test_caminho_absoluto(self):
        caminho = self.programa(os.path.join(self.tmp.name, "qualquer"))
        achado = programas.localizar(caminho, ambiente=self.ambiente, home=self.casa)
        self.assertEqual(achado.caminho, caminho)
        self.assertEqual(achado.origem, "caminho informado")
        self.assertIsNone(programas.localizar(caminho + "-nao-existe", ambiente=self.ambiente, home=self.casa))

    def test_ausente(self):
        self.assertIsNone(self.achar())
        self.assertIsNone(programas.localizar("", ambiente=self.ambiente, home=self.casa))
        self.assertIsNone(programas.localizar(None, ambiente=self.ambiente, home=self.casa))

    def test_abreviar_troca_a_casa_por_til(self):
        self.assertEqual(programas.abreviar(self.casa + "/.local/bin", self.casa), "~/.local/bin")
        self.assertEqual(programas.abreviar(self.casa, self.casa), "~")
        # Outra pasta que só começa com o mesmo texto não é a casa.
        self.assertEqual(programas.abreviar(self.casa + "-outra/bin", self.casa), self.casa + "-outra/bin")
        self.assertEqual(programas.abreviar("/usr/bin", self.casa), "/usr/bin")


class AmbienteTest(CasaFalsa):
    def test_path_tem_a_pasta_do_programa_e_as_de_sempre(self):
        caminho = self.programa(".cursor/extensions/e-1/bin")
        self.programa(".local/bin", nome="outro")
        env = programas.ambiente_de_execucao(caminho, self.ambiente, self.casa)
        pastas = env["PATH"].split(os.pathsep)
        self.assertEqual(pastas[0], os.path.dirname(caminho))
        self.assertIn(os.path.join(self.casa, ".local", "bin"), pastas)

    def test_so_pastas_que_existem_e_sem_repetir(self):
        self.programa(".local/bin")
        pasta = os.path.join(self.casa, ".local", "bin")
        self.ambiente["PATH"] = os.pathsep.join([pasta, pasta, "/pasta/que/nao/existe"])
        pastas = programas.ambiente_de_execucao(None, self.ambiente, self.casa)["PATH"].split(os.pathsep)
        self.assertEqual(pastas.count(pasta), 1)
        self.assertNotIn("/pasta/que/nao/existe", pastas)
        self.assertTrue(all(os.path.isdir(p) for p in pastas))

    def test_nao_mexe_no_ambiente_de_quem_chamou(self):
        self.ambiente["PATH"] = "/usr/bin"
        self.ambiente["FOO"] = "1"
        env = programas.ambiente_de_execucao(None, self.ambiente, self.casa)
        self.assertEqual(self.ambiente["PATH"], "/usr/bin")
        self.assertEqual(env["FOO"], "1")
        self.assertIsNot(env, self.ambiente)


class VersaoTest(unittest.TestCase):
    def executa(self, saida="", erro="", falha=None):
        def executar(argv, **kw):
            self.argv = argv
            self.kw = kw
            if falha:
                raise falha
            return SimpleNamespace(stdout=saida, stderr=erro, returncode=0)
        return executar

    def test_formato_do_claude_code(self):
        v = programas.versao("/x/claude", executar=self.executa("2.1.330 (Claude Code)\n"))
        self.assertEqual(v, "2.1.330")
        self.assertEqual(self.argv, ["/x/claude", "--version"])
        self.assertEqual(self.kw["stdin"], subprocess.DEVNULL)

    def test_formato_do_codex_com_sufixo(self):
        self.assertEqual(programas.versao("/x/codex", executar=self.executa("codex-cli 0.171.0-alpha.13.2\n")),
                         "0.171.0-alpha.13.2")

    def test_versao_na_saida_de_erro(self):
        self.assertEqual(programas.versao("/x/p", executar=self.executa(erro="p v1.2.3\n")), "1.2.3")

    def test_sem_resposta_ou_sem_numero_devolve_vazio(self):
        for executar in (self.executa(falha=OSError("sem permissão")),
                         self.executa(falha=subprocess.TimeoutExpired("p", 5)),
                         self.executa("nada de versão aqui\n")):
            self.assertEqual(programas.versao("/x/p", executar=executar), "")


if __name__ == "__main__":
    unittest.main()
