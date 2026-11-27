import io
import json
import os
import sys
import tempfile
import textwrap
import time
import unittest
from types import SimpleNamespace
from unittest import mock

from clippit_ia import base, erros, instalador, programas, rede, registro

# Nenhuma máquina tem um programa com este nome: os testes não acham o de verdade de quem os roda.
NOME = "clippit-programa-de-teste"
URL = "https://exemplo.invalid/instalar.sh"


def provedor_cli(cli=None, **kw):
    dados_cli = {
        "comando": NOME,
        "login": ["login", "status"],
        "entrar": f"{NOME} login",
        "remover_env": ["OPENAI_API_KEY"],
        "instalar": {"script": URL, "interpretador": "sh", "env": {"CODEX_NON_INTERACTIVE": "1"},
                     "docs": "https://exemplo.invalid/docs"},
    }
    dados_cli.update(cli or {})
    dados = dict(id="cli-teste", nome="Programa de Teste (sua assinatura)", protocolo="cli",
                 auth={"tipo": "nenhuma"}, cli=dados_cli)
    dados.update(kw)
    return base.Provedor(**dados)


class ReceitaTest(unittest.TestCase):
    def test_receita_completa(self):
        r = instalador.receita(provedor_cli())
        self.assertEqual(r["script"], URL)
        self.assertEqual(r["interpretador"], "sh")
        self.assertEqual(r["env"], {"CODEX_NON_INTERACTIVE": "1"})
        self.assertEqual(r["docs"], "https://exemplo.invalid/docs")
        self.assertEqual(r["comando"], f"curl -fsSL {URL} | sh")

    def test_so_o_catalogo_manda_baixar_e_rodar_um_script(self):
        # Um provedor adicionado pela pessoa (arquivo em provedores.d) nunca ganha o botão Instalar.
        self.assertIsNone(instalador.receita(provedor_cli(personalizado=True)))

    def test_receita_malformada_nao_serve(self):
        invalidas = [
            {"script": "http://exemplo.invalid/i.sh", "interpretador": "sh"},  # sem https
            {"script": "https://", "interpretador": "sh"},
            {"script": "ftp://exemplo.invalid/i.sh", "interpretador": "sh"},
            {"script": URL, "interpretador": "python"},  # só sh e bash
            {"script": URL, "interpretador": "sh; rm -rf ~"},
            {"script": URL},
            {"interpretador": "sh"},
            {"script": 3, "interpretador": "sh"},
            "texto",
            None,
        ]
        for instalar in invalidas:
            with self.subTest(instalar=instalar):
                self.assertIsNone(instalador.receita(provedor_cli(cli={"instalar": instalar})))

    def test_sem_receita(self):
        provedor = provedor_cli()
        del provedor.cli["instalar"]
        self.assertIsNone(instalador.receita(provedor))

    def test_so_programas_tem_receita(self):
        api = base.Provedor(id="x", nome="X", protocolo="openai", auth={"tipo": "bearer"})
        self.assertIsNone(instalador.receita(api))

    def test_docs_so_com_https_e_env_so_com_dicionario(self):
        r = instalador.receita(provedor_cli(cli={"instalar": {
            "script": URL, "interpretador": "bash", "docs": "javascript:alert(1)", "env": ["A=1"]}}))
        self.assertEqual(r["docs"], "")
        self.assertEqual(r["env"], {})

    def test_o_catalogo_do_clippit_sabe_instalar_os_dois_programas(self):
        with tempfile.TemporaryDirectory() as config:
            reg = registro.carregar(config, "http://127.0.0.1:18089")
            claude = instalador.receita(reg.obter("cli-claude"))
            codex = instalador.receita(reg.obter("cli-codex"))
            self.assertEqual(claude["comando"], "curl -fsSL https://claude.ai/install.sh | bash")
            self.assertEqual(codex["comando"], "curl -fsSL https://chatgpt.com/codex/install.sh | sh")
            self.assertEqual(codex["env"], {"CODEX_NON_INTERACTIVE": "1"})
            for provedor in (reg.obter("cli-claude"), reg.obter("cli-codex")):
                for item in provedor.cli["procurar"]:
                    # Só procura dentro da casa da pessoa.
                    self.assertTrue(programas._padrao_valido(item["glob"]), item)
                    self.assertTrue(item["origem"])


class BaixarTest(unittest.TestCase):
    def baixa(self, corpo):
        with mock.patch.object(rede, "abrir", return_value=io.BytesIO(corpo)) as abrir:
            return instalador._baixar(URL), abrir

    def test_script_normal(self):
        corpo, abrir = self.baixa(b"#!/bin/sh\necho oi\n")
        self.assertEqual(corpo, b"#!/bin/sh\necho oi\n")
        self.assertEqual(abrir.call_args.args[0], URL)
        self.assertEqual(abrir.call_args.kwargs["metodo"], "GET")
        self.assertIn("instalador", abrir.call_args.kwargs["provedor"].nome)

    def test_pagina_de_erro_nao_e_script(self):
        with self.assertRaises(erros.ErroConteudo) as e:
            self.baixa(b"<!doctype html><html>404</html>")
        self.assertIn("não devolveu um script", e.exception.mensagem)

    def test_script_grande_demais(self):
        with self.assertRaises(erros.ErroConteudo):
            self.baixa(b"#!/bin/sh\n" + b"#" * instalador._SCRIPT_MAXIMO)

    def test_vazio(self):
        with self.assertRaises(erros.ErroConteudo):
            self.baixa(b"")

    def test_so_https(self):
        with self.assertRaises(erros.ErroConfiguracao):
            instalador._baixar("http://exemplo.invalid/instalar.sh")


class SemRede(unittest.TestCase):
    """Casa falsa, PATH e ambiente de mentira e um cliente de mentira: nada aqui toca a máquina de quem roda."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.casa = os.path.join(self.tmp.name, "casa")
        os.makedirs(self.casa)
        self.ambiente = {"PATH": "/usr/bin:/bin", "HOME": self.casa}
        self.provedor = provedor_cli()
        self.logado = False
        self.eventos = []
        self.cliente = SimpleNamespace(
            registro=SimpleNamespace(obter=lambda i: self.provedor if i == self.provedor.id else None),
            criar_adaptador=lambda p: SimpleNamespace(status=lambda: {"logado": self.logado, "conta": "ChatGPT"}),
        )

    def tearDown(self):
        self.tmp.cleanup()

    def emitir(self, evento):
        self.eventos.append(evento)

    def arquivo(self, nome):
        return os.path.join(self.casa, nome)

    def ler(self, nome):
        with open(self.arquivo(nome), encoding="utf-8") as f:
            return f.read()

    def pid_morreu(self, nome="pid", espera=3.0):
        pid = int(self.ler(nome))
        limite = time.monotonic() + espera
        while time.monotonic() < limite:
            try:
                os.kill(pid, 0)
            except ProcessLookupError:
                return True
            time.sleep(0.05)
        return False


class InstalarTest(SemRede):
    def instalar(self, script, **kw):
        """Roda `instalar` com um instalador falso (texto de um script sh) no lugar do download."""
        self.baixou = []

        def baixar(url):
            self.baixou.append(url)
            return ("#!/bin/sh\n" + textwrap.dedent(script)).encode()

        kw.setdefault("ambiente", self.ambiente)
        kw.setdefault("home", self.casa)
        return instalador.instalar(self.cliente, "cli-teste", self.emitir, baixar=baixar, **kw)

    def instala_o_programa(self, versao="1.2.3"):
        return f'''
            mkdir -p "$HOME/.local/bin"
            printf '#!/bin/sh\\necho "{NOME} {versao}"\\n' > "$HOME/.local/bin/{NOME}"
            chmod +x "$HOME/.local/bin/{NOME}"
        '''

    def estados(self):
        return [e["estado"] for e in self.eventos]

    def test_instala_e_conta_o_andamento(self):
        resultado = self.instalar("echo 'Instalando o teste...'\n" + self.instala_o_programa() + "\necho Pronto\n")
        self.assertEqual(self.baixou, [URL])
        self.assertEqual(resultado, self.eventos[-1])
        self.assertEqual(resultado["estado"], "ok")
        self.assertEqual(resultado["caminho"], os.path.join(self.casa, ".local", "bin", NOME))
        self.assertEqual(resultado["origem"], "~/.local/bin")
        self.assertEqual(resultado["versao"], "1.2.3")
        self.assertEqual(self.estados()[0], "baixando")
        self.assertEqual(self.estados()[1], "instalando")
        self.assertEqual(self.eventos[1]["linha"], "Instalando o teste...")

    def test_barra_de_progresso_vira_numero(self):
        self.instalar(r"""
            printf '\r##          10,0%%'
            printf '\r#####       55,5%%'
            printf '\r#####       55,9%%'
            printf '\r########## 100,0%%\n'
        """ + self.instala_o_programa())
        progresso = [e["progresso"] for e in self.eventos if "progresso" in e]
        self.assertEqual(progresso, [10, 55, 100])
        # A barra não vira texto.
        self.assertFalse([e for e in self.eventos if "%" in e.get("linha", "")])

    def test_sem_cores_e_sem_chaves_na_tela(self):
        self.instalar(r"""
            printf '\033[31mvermelho\033[0m chave sk-or-v1-abcdefghijklmnopqrstuvwxyz0123\n'
        """ + self.instala_o_programa())
        linha = next(e["linha"] for e in self.eventos if "linha" in e)
        self.assertEqual(linha, "vermelho chave ***")

    def test_nao_inunda_o_painel(self):
        self.instalar("i=0; while [ $i -lt 300 ]; do echo linha$i; i=$((i+1)); done\n" + self.instala_o_programa())
        linhas = [e for e in self.eventos if "linha" in e]
        self.assertTrue(0 < len(linhas) < 60, len(linhas))
        self.assertEqual(self.eventos[-1]["estado"], "ok")

    def test_ja_instalado_nao_baixa_nada(self):
        self.instalar(self.instala_o_programa())
        self.eventos.clear()
        resultado = self.instalar("echo nao-deveria-rodar > \"$HOME/rodou\"\n")
        self.assertEqual(self.baixou, [])
        self.assertEqual(resultado["estado"], "ok")
        self.assertTrue(resultado["ja_instalado"])
        self.assertEqual(self.estados(), ["ok"])
        self.assertFalse(os.path.exists(self.arquivo("rodou")))

    def test_o_script_nao_ve_segredos_e_acha_a_pasta_do_usuario(self):
        self.ambiente.update({"OPENAI_API_KEY": "sk-segredo-aaaaaaaaaaaa", "GITHUB_TOKEN": "ghp_x",
                              "MEU_SEGREDO": "s", "SENHA_DO_BANCO": "p", "KEEP_ME": "1",
                              "PATH": "/usr/bin:/bin:/usr/local/bin"})
        self.instalar('env > "$HOME/ambiente.txt"\n' + self.instala_o_programa())
        env = dict(l.split("=", 1) for l in self.ler("ambiente.txt").splitlines() if "=" in l)
        for segredo in ("OPENAI_API_KEY", "GITHUB_TOKEN", "MEU_SEGREDO", "SENHA_DO_BANCO"):
            self.assertNotIn(segredo, env)
        self.assertEqual(env["KEEP_ME"], "1")
        self.assertEqual(env["HOME"], self.casa)
        self.assertEqual(env["CODEX_NON_INTERACTIVE"], "1")  # da receita
        self.assertEqual(env["NO_COLOR"], "1")
        self.assertEqual(env["TERM"], "dumb")
        # ~/.local/bin vem primeiro: o instalador não acha que falta no PATH e não mexe no .bashrc.
        self.assertEqual(env["PATH"].split(os.pathsep)[0], os.path.join(self.casa, ".local", "bin"))

    def test_roda_numa_pasta_temporaria_que_some(self):
        self.instalar('pwd > "$HOME/pasta.txt"\n' + self.instala_o_programa())
        pasta = self.ler("pasta.txt").strip()
        self.assertIn("clippit-instalar-", pasta)
        self.assertFalse(os.path.exists(pasta))

    def test_script_que_falha_mostra_a_ultima_mensagem(self):
        resultado = self.instalar("echo 'baixando'\necho 'Erro: disco cheio'\nexit 3\n")
        self.assertEqual(resultado["estado"], "erro")
        self.assertIn("falhou (código 3)", resultado["erro"])
        self.assertIn("Erro: disco cheio", resultado["erro"])
        self.assertIn("Programa de Teste", resultado["erro"])

    def test_script_que_falha_sem_dizer_nada(self):
        resultado = self.instalar("exit 1\n")
        self.assertEqual(resultado["erro"], "O instalador do Programa de Teste falhou (código 1).")

    def test_script_que_diz_que_deu_certo_mas_nao_instalou(self):
        resultado = self.instalar("echo tudo certo\n")
        self.assertEqual(resultado["estado"], "erro")
        self.assertIn("não achei o Programa de Teste depois dele", resultado["erro"])
        self.assertIn(f"{NOME} --version", resultado["erro"])

    def test_download_que_falha_nao_executa_nada(self):
        def baixar(url):
            raise erros.ErroRede("Sem conexão com o site do instalador.")
        resultado = instalador.instalar(self.cliente, "cli-teste", self.emitir, baixar=baixar,
                                        ambiente=self.ambiente, home=self.casa)
        self.assertEqual(self.estados(), ["baixando", "erro"])
        self.assertEqual(resultado["erro"], "Sem conexão com o site do instalador.")
        self.assertFalse(os.path.exists(os.path.join(self.casa, ".local")))

    def test_provedor_que_o_clippit_nao_sabe_instalar(self):
        self.provedor = provedor_cli(personalizado=True)
        resultado = self.instalar("echo nao > \"$HOME/rodou\"\n")
        self.assertEqual(self.baixou, [])
        self.assertEqual(resultado["estado"], "erro")
        self.assertIn("não sabe instalar", resultado["erro"])

    def test_nao_e_um_programa(self):
        self.provedor = base.Provedor(id="cli-teste", nome="API", protocolo="openai", auth={"tipo": "bearer"})
        resultado = self.instalar("true\n")
        self.assertEqual(resultado["estado"], "erro")
        self.assertEqual(self.baixou, [])

    def test_provedor_que_nao_existe(self):
        resultado = instalador.instalar(self.cliente, "fantasma", self.emitir, ambiente=self.ambiente,
                                        home=self.casa)
        self.assertEqual(resultado["estado"], "erro")
        self.assertIn("fantasma", resultado["erro"])

    def test_sem_o_interpretador(self):
        with mock.patch("shutil.which", return_value=None):
            resultado = self.instalar("true\n")
        self.assertEqual(resultado["estado"], "erro")
        self.assertIn("`sh`", resultado["erro"])

    def test_sistema_que_nao_deixa_abrir_o_processo(self):
        def abrir_processo(*a, **kw):
            raise PermissionError(13, "Permissão negada")
        resultado = self.instalar("true\n", abrir_processo=abrir_processo)
        self.assertEqual(resultado["estado"], "erro")
        self.assertIn("Permissão negada", resultado["erro"])

    def test_demora_demais_e_encerra_tudo_o_que_o_instalador_abriu(self):
        resultado = self.instalar('echo $$ > "$HOME/pid"\nsleep 30\n', tempo_limite=0.6)
        self.assertEqual(resultado["estado"], "erro")
        self.assertIn("demorou demais", resultado["erro"])
        self.assertTrue(self.pid_morreu())

    def test_painel_fechado_encerra_o_instalador(self):
        chamadas = []

        def emitir(evento):
            chamadas.append(evento)
            if len(chamadas) == 3:
                raise BrokenPipeError()

        with self.assertRaises(BrokenPipeError):
            instalador.instalar(
                self.cliente, "cli-teste", emitir, ambiente=self.ambiente, home=self.casa,
                baixar=lambda url: b'#!/bin/sh\necho $$ > "$HOME/pid"\nwhile true; do echo oi; sleep 0.05; done\n')
        self.assertTrue(self.pid_morreu())


class EntrarTest(SemRede):
    def cli_falso(self, corpo):
        destino = os.path.join(self.casa, ".local", "bin", NOME)
        os.makedirs(os.path.dirname(destino), exist_ok=True)
        with open(destino, "w", encoding="utf-8") as f:
            f.write(f"#!/usr/bin/env {sys.executable}\n" + textwrap.dedent(corpo))
        os.chmod(destino, 0o755)

    def entrar(self, **kw):
        kw.setdefault("ambiente", self.ambiente)
        kw.setdefault("home", self.casa)
        return instalador.entrar(self.cliente, "cli-teste", self.emitir, **kw)

    ENTRA = """
        import json, os, sys
        casa = os.environ["HOME"]
        json.dump({"argv": sys.argv[1:], "openai": os.environ.get("OPENAI_API_KEY")},
                  open(casa + "/chamada.json", "w"))
        print("Abrindo o navegador em https://auth.exemplo.com/oauth?x=1&y=2. Se não abrir, copie o link.")
        print("outra https://auth.exemplo.com/outra")
        open(casa + "/logado", "w").close()
    """

    def test_entra_e_avisa_da_pagina_de_login(self):
        self.cli_falso(self.ENTRA)
        self.cliente.criar_adaptador = lambda p: SimpleNamespace(status=lambda: {
            "logado": os.path.exists(self.arquivo("logado")), "conta": "ChatGPT"})
        resultado = self.entrar()
        self.assertEqual(self.eventos, [
            {"estado": "aguardando"},
            {"estado": "navegador", "url": "https://auth.exemplo.com/oauth?x=1&y=2"},  # sem o ponto final
            {"estado": "ok", "conta": "ChatGPT"},
        ])
        self.assertEqual(resultado, self.eventos[-1])

    def test_roda_so_o_login_do_proprio_programa_e_sem_a_chave_de_api(self):
        self.cli_falso(self.ENTRA)
        self.ambiente["OPENAI_API_KEY"] = "sk-segredo-aaaaaaaaaaaa"
        self.entrar()
        chamada = json.loads(self.ler("chamada.json"))
        self.assertEqual(chamada["argv"], ["login"])
        self.assertIsNone(chamada["openai"])  # `remover_env` do catálogo: o login é da assinatura, não da chave

    def test_o_programa_nao_esta_instalado(self):
        resultado = self.entrar()
        self.assertEqual(resultado["estado"], "erro")
        self.assertIn("ainda não está instalado", resultado["erro"])
        self.assertEqual([e["estado"] for e in self.eventos], ["erro"])

    def test_login_que_nao_concluiu(self):
        self.cli_falso('print("Error: port 1455 is already in use")\n')
        resultado = self.entrar()
        self.assertEqual(self.eventos[0], {"estado": "aguardando"})
        self.assertEqual(resultado["estado"], "erro")
        self.assertIn("Error: port 1455 is already in use", resultado["erro"])
        self.assertIn(f"{NOME} login", resultado["erro"])

    def test_login_que_nao_acaba_nunca(self):
        self.cli_falso("import os, time\nopen(os.environ['HOME'] + '/pid', 'w').write(str(os.getpid()))\ntime.sleep(30)\n")
        resultado = self.entrar(tempo_limite=0.8)
        self.assertEqual(resultado["estado"], "erro")
        self.assertIn("Demorou demais", resultado["erro"])
        self.assertTrue(self.pid_morreu())

    def test_so_avisa_a_pagina_uma_vez(self):
        self.cli_falso(self.ENTRA)
        self.entrar()
        self.assertEqual([e["estado"] for e in self.eventos].count("navegador"), 1)

    def test_catalogo_que_nao_comeca_pelo_proprio_programa(self):
        self.cli_falso("pass\n")
        for entrar in ("outra-coisa login", "", "claude 'sem fechar"):
            with self.subTest(entrar=entrar):
                self.eventos.clear()
                self.provedor = provedor_cli(cli={"entrar": entrar})
                resultado = self.entrar()
                self.assertEqual(resultado["estado"], "erro")
                self.assertIn("não diz como entrar", resultado["erro"])

    def test_nao_e_um_programa(self):
        self.provedor = base.Provedor(id="cli-teste", nome="API", protocolo="openai", auth={"tipo": "bearer"})
        self.assertEqual(self.entrar()["estado"], "erro")

    def test_sistema_que_nao_deixa_abrir_o_programa(self):
        self.cli_falso("pass\n")

        def abrir_processo(*a, **kw):
            raise OSError(8, "Formato do executável incorreto")
        resultado = self.entrar(abrir_processo=abrir_processo)
        self.assertEqual(resultado["estado"], "erro")
        self.assertIn("Formato do executável incorreto", resultado["erro"])


if __name__ == "__main__":
    unittest.main()
