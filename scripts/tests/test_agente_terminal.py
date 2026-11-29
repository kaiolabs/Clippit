import os
import shlex
import shutil
import stat
import subprocess
import tempfile
import textwrap
import unittest
from types import SimpleNamespace

from clippit_ia import erros
from clippit_ia.agente import terminal as term


def _agente(programa=None, nome="Codex", ambiente=None, remover_env=()):
    return SimpleNamespace(
        programa=programa or ["/tmp/falso-codex"],
        nome=nome,
        ambiente=ambiente or {"DISPLAY": ":1", "HOME": "/home/ana", "PATH": ""},
        remover_env=remover_env,
    )


class TerminalFalsoTest(unittest.TestCase):
    """Terminal falso grava o argv recebido (sem abrir janela)."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.argv_file = os.path.join(self.tmp.name, "argv.txt")
        self.bin_dir = os.path.join(self.tmp.name, "bin")
        os.makedirs(self.bin_dir)
        self.env = {
            "HOME": "/home/ana",
            "DISPLAY": ":1",
            "PATH": self.bin_dir,
        }
        self.lancados = []

        def lancar(argv, env, cwd):
            self.lancados.append((list(argv), dict(env), cwd))

        self.lancar = lancar

    def tearDown(self):
        self.tmp.cleanup()

    def _script_terminal(self, nome: str) -> str:
        corpo = textwrap.dedent(
            f"""\
            #!/bin/sh
            printf '%s\\0' "$@" > {shlex.quote(self.argv_file)}
            """
        )
        caminho = os.path.join(self.bin_dir, nome)
        with open(caminho, "w", encoding="utf-8") as f:
            f.write(corpo)
        os.chmod(caminho, os.stat(caminho).st_mode | stat.S_IXUSR)
        return caminho

    def _argv_decodificado(self) -> list[str]:
        self.assertTrue(self.lancados, "lancar não foi chamado")
        return list(self.lancados[-1][0])

    def _limpar_terminais_falsos(self):
        for nome in os.listdir(self.bin_dir):
            os.remove(os.path.join(self.bin_dir, nome))

    def _abrir(self, terminal: str, pergunta: str, *, programa=None, env_extra=None, manter_outros=False):
        if not manter_outros:
            self._limpar_terminais_falsos()
        self._script_terminal(terminal)
        env = dict(self.env)
        if env_extra:
            env.update(env_extra)
        agente = _agente(programa=programa, ambiente=env)
        return term.abrir(agente, pergunta, ambiente=env, lancar=self.lancar, procurar=term._procurar_padrao)

    def _pergunta_no_emulador(self) -> str:
        gravado = self._argv_decodificado()
        inner = self._comando_interno(gravado)
        return inner[-1] if inner else ""

    def _comando_interno(self, argv_emulador: list[str]) -> list[str]:
        """Extrai o argv passado ao sh embrulho (depois de nome e programa)."""
        base = os.path.basename(argv_emulador[0])
        if base in ("gnome-terminal", "ptyxis", "konsole", "alacritty", "xterm", "x-terminal-emulator",
                    "xfce4-terminal"):
            if base in ("gnome-terminal", "ptyxis"):
                inner = argv_emulador[2:]
            elif base == "xfce4-terminal":
                inner = argv_emulador[2:]
            else:
                inner = argv_emulador[2:]  # -e ...
        elif base in ("kgx", "tilix"):
            inner = shlex.split(argv_emulador[2])
        elif base in ("kitty", "foot", "xdg-terminal-exec"):
            inner = argv_emulador[1:]
        elif base == "wezterm":
            inner = argv_emulador[3:]  # start --
        else:
            inner = argv_emulador[2:]
        self.assertEqual(inner[:2], ["sh", "-c"])
        self.assertEqual(inner[2], term._SCRIPT_ERRO)
        self.assertEqual(inner[3], "sh")
        return inner[4:]  # nome, pasta, [env -u VAR …], programa, (pergunta…)

    def test_script_embrulho_e_fixo(self):
        self._abrir("gnome-terminal", 'texto "com aspas"')
        script = self._argv_decodificado()[4]
        self.assertEqual(script, term._SCRIPT_ERRO)
        self.assertNotIn('texto "com aspas"', script)

    def test_cada_terminal_usa_a_sintaxe_certa(self):
        casos = {
            "gnome-terminal": (lambda a: a[1] == "--"),
            "ptyxis": (lambda a: a[1] == "--"),
            "kgx": (lambda a: a[1] == "-e" and a[2].startswith("sh ")),
            "konsole": (lambda a: a[1] == "-e" and a[2] == "sh"),
            "xfce4-terminal": (lambda a: a[1] == "-x"),
            "tilix": (lambda a: a[1] == "-e"),
            "alacritty": (lambda a: a[1] == "-e"),
            "kitty": (lambda a: a[1] == "sh"),
            "foot": (lambda a: a[1] == "sh"),
            "wezterm": (lambda a: a[1:3] == ["start", "--"]),
            "xterm": (lambda a: a[1] == "-e"),
            "x-terminal-emulator": (lambda a: a[1] == "-e"),
            "xdg-terminal-exec": (lambda a: a[1] == "sh"),
        }
        for nome, confere in casos.items():
            with self.subTest(terminal=nome):
                self.lancados.clear()
                self._abrir(nome, "oi")
                gravado = self._argv_decodificado()
                self.assertEqual(os.path.basename(gravado[0]), nome, gravado)
                self.assertTrue(confere(gravado), gravado)

    def test_pergunta_chega_como_um_argumento(self):
        perguntas = [
            'aspas "duplas" e simples',
            "$(echo perigo)",
            "`crase`",
            "ponto e vírgula; && e",
            "acentuação ção",
            "emoji 🦀",
            "quebra\nlinha",
        ]
        for p in perguntas:
            with self.subTest(pergunta=p[:30]):
                self.lancados.clear()
                self._abrir("gnome-terminal", p)
                inner = self._comando_interno(self._argv_decodificado())
                self.assertEqual(inner[-1], p)

    def test_kgx_tilix_round_trip_string_unica(self):
        for emul in ("kgx", "tilix"):
            with self.subTest(terminal=emul):
                texto = 'x "y" $(z)'
                self.lancados.clear()
                self._abrir(emul, texto)
                argv = self._argv_decodificado()
                self.assertEqual(argv[1], "-e")
                inner = shlex.split(argv[2])
                self.assertEqual(inner[-1], texto)

    def test_pergunta_comeca_com_hifen(self):
        self._abrir("gnome-terminal", "-flag estranha")
        inner = self._comando_interno(self._argv_decodificado())
        self.assertEqual(inner[-2:], ["--", "-flag estranha"])

    def test_pergunta_vazia(self):
        self._abrir("gnome-terminal", "")
        inner = self._comando_interno(self._argv_decodificado())
        self.assertEqual(len(inner), 3)  # só nome, pasta e programa

    def test_a_pasta_vai_para_dentro_do_embrulho(self):
        # Um terminal que já estava aberto (gnome-terminal-server, Ptyxis) ignora o cwd de quem o chamou.
        self._script_terminal("gnome-terminal")
        agente = _agente(ambiente=self.env)
        term.abrir(agente, "oi", cwd="/home/ana/projetos", ambiente=self.env, lancar=self.lancar)
        inner = self._comando_interno(self._argv_decodificado())
        self.assertEqual(inner[:2], ["Codex", "/home/ana/projetos"])

    def test_as_variaveis_que_o_catalogo_manda_tirar_saem_dentro_do_terminal(self):
        # O `ambiente` do agente já vem sem elas, mas o terminal aberto usa o ambiente da sessão, que as tem.
        self._script_terminal("gnome-terminal")
        agente = _agente(programa=["/usr/bin/codex"], ambiente=self.env,
                         remover_env=("OPENAI_API_KEY", "ANTHROPIC_API_KEY"))
        term.abrir(agente, "oi", ambiente=self.env, lancar=self.lancar)
        inner = self._comando_interno(self._argv_decodificado())
        self.assertEqual(inner[2:], ["env", "-u", "ANTHROPIC_API_KEY", "-u", "OPENAI_API_KEY", "/usr/bin/codex", "oi"])

    def test_nome_que_nao_e_variavel_nao_vira_argumento_do_env(self):
        self._script_terminal("gnome-terminal")
        agente = _agente(programa=["/usr/bin/codex"], ambiente=self.env,
                         remover_env=("A=B", "-x", "", "COM ESPAÇO", "CHAVE_1"))
        term.abrir(agente, "oi", ambiente=self.env, lancar=self.lancar)
        inner = self._comando_interno(self._argv_decodificado())
        self.assertEqual(inner[2:], ["env", "-u", "CHAVE_1", "/usr/bin/codex", "oi"])

    def test_sem_variaveis_para_tirar_o_env_nem_aparece(self):
        self._script_terminal("gnome-terminal")
        agente = _agente(programa=["/usr/bin/codex"], ambiente=self.env)
        term.abrir(agente, "oi", ambiente=self.env, lancar=self.lancar)
        inner = self._comando_interno(self._argv_decodificado())
        self.assertEqual(inner[2:], ["/usr/bin/codex", "oi"])

    def test_pergunta_longa_e_nul(self):
        longa = "a" * 9000 + "\0b"
        self._abrir("gnome-terminal", longa)
        got = self._pergunta_no_emulador()
        self.assertEqual(len(got), term._LIMITE_PERGUNTA)
        self.assertNotIn("\0", got)

    def test_ordem_xdg_terminal(self):
        self._limpar_terminais_falsos()
        self._script_terminal("xdg-terminal-exec")
        self._script_terminal("gnome-terminal")
        out = term.abrir(_agente(ambiente=self.env), "oi", ambiente=self.env, lancar=self.lancar)
        self.assertEqual(out["terminal"], "xdg-terminal-exec")

    def test_ordem_variavel_terminal(self):
        self._limpar_terminais_falsos()
        self._script_terminal("gnome-terminal")
        self._script_terminal("meu-term")
        self.env["TERMINAL"] = "meu-term"
        out = term.abrir(_agente(ambiente=self.env), "oi", ambiente=self.env, lancar=self.lancar)
        self.assertEqual(out["terminal"], "meu-term")

    def test_terminal_desconhecido_usa_convenção_e(self):
        self._script_terminal("fuzzterm")
        self.env["TERMINAL"] = "fuzzterm"
        term.abrir(_agente(ambiente=self.env), "oi", ambiente=self.env, lancar=self.lancar)
        gravado = self._argv_decodificado()
        self.assertEqual(gravado[0].split("/")[-1], "fuzzterm")
        self.assertEqual(gravado[1], "-e")

    def test_ordem_gsettings(self):
        self._limpar_terminais_falsos()
        self._script_terminal("gnome-terminal")

        def procurar(nome, env):
            if nome == "gsettings":
                return os.path.join(self.bin_dir, "gsettings")
            return term._procurar_padrao(nome, env)

        gsettings = os.path.join(self.bin_dir, "gsettings")
        with open(gsettings, "w", encoding="utf-8") as f:
            f.write("#!/bin/sh\necho \"'x-terminal-emulator'\"\n")
        os.chmod(gsettings, os.stat(gsettings).st_mode | stat.S_IXUSR)
        self._script_terminal("x-terminal-emulator")

        def lancar(argv, env, cwd):
            self.lancados.append(argv)

        out = term.abrir(
            _agente(ambiente=self.env),
            "oi",
            ambiente=self.env,
            lancar=lancar,
            procurar=procurar,
        )
        self.assertEqual(out["terminal"], "x-terminal-emulator")

    def test_nenhum_terminal_erro(self):
        env = {"PATH": self.bin_dir, "HOME": "/home/ana"}
        with self.assertRaises(erros.ErroConfiguracao) as ctx:
            term.abrir(_agente(ambiente=env), "oi", ambiente=env, lancar=self.lancar)
        self.assertIn("terminal", str(ctx.exception).lower())

    def test_lancar_oserror(self):
        self._script_terminal("gnome-terminal")

        def explode(*_a, **_k):
            raise OSError(2, "Arquivo não encontrado")

        with self.assertRaises(erros.ErroConfiguracao) as ctx:
            term.abrir(_agente(ambiente=self.env), "oi", ambiente=self.env, lancar=explode)
        self.assertIn("Não consegui abrir", str(ctx.exception))

    def test_ambiente_e_cwd(self):
        self._script_terminal("gnome-terminal")
        agente = _agente(ambiente={"HOME": "/home/ana", "PATH": self.bin_dir, "DISPLAY": ":9"})
        self.assertNotIn("OPENAI_API_KEY", agente.ambiente)
        term.abrir(agente, "oi", ambiente=agente.ambiente, lancar=self.lancar)
        self.assertEqual(self.lancados[0][2], "/home/ana")
        self.assertEqual(self.lancados[0][1].get("DISPLAY"), ":9")

    def test_nao_espera_o_programa(self):
        self._script_terminal("gnome-terminal")
        out = term.abrir(_agente(ambiente=self.env), "oi", ambiente=self.env, lancar=self.lancar)
        self.assertIn("argv", out)
        self.assertTrue(out["argv"])


class EmbrulhoExecutadoTest(unittest.TestCase):
    """O embrulho roda de verdade num `sh`: o dash do Debian e do Ubuntu não tem o `${@:3}` do bash, e os testes
    que só olham o argv não pegam isso."""

    PERGUNTAS = [
        "oi",
        'aspas "duplas" e \'simples\'',
        "$(echo perigo) `crase` $HOME ${HOME}",
        "ponto e vírgula; && | > < *",
        "acentuação ção 🦀",
        "quebra\nde linha",
        "  espaços  nas pontas  ",
    ]

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.saida = os.path.join(self.tmp.name, "argv.bin")
        self.programa = os.path.join(self.tmp.name, "programa-falso")
        with open(self.programa, "w", encoding="utf-8") as f:
            f.write(
                '#!/bin/sh\n: > "$SAIDA_FALSA"\n'
                'for a in "$@"; do printf "%s\\0" "$a" >> "$SAIDA_FALSA"; done\n'
                'exit "${CODIGO_FALSO:-0}"\n'
            )
        os.chmod(self.programa, 0o755)
        # Grava a pasta onde começou e o que viu da chave de API (a variável de teste não é uma chave de verdade).
        self.sonda = os.path.join(self.tmp.name, "sonda")
        with open(self.sonda, "w", encoding="utf-8") as f:
            f.write('#!/bin/sh\n{ pwd -P; printf "%s\\n" "${OPENAI_API_KEY-AUSENTE}"; } > "$SAIDA_FALSA"\n')
        os.chmod(self.sonda, 0o755)
        self.inicio = os.path.join(self.tmp.name, "inicio")
        os.makedirs(self.inicio)

    def _interpretadores(self):
        achados = [(nome, shutil.which(nome)) for nome in ("sh", "dash", "bash")]
        return [(nome, caminho) for nome, caminho in achados if caminho]

    def _rodar_sonda(self, interpretador, *, pasta="", remover=()):
        """Roda o embrulho com a sonda a partir de `inicio`; devolve (pasta onde o programa começou, chave vista)."""
        argv = term._argv_embrulho([self.sonda], "Codex", pasta, remover)
        argv[0] = interpretador
        ambiente = dict(os.environ, SAIDA_FALSA=self.saida, OPENAI_API_KEY="chave-de-teste")
        r = subprocess.run(argv, capture_output=True, text=True, timeout=10, env=ambiente, cwd=self.inicio)
        self.assertEqual((r.returncode, r.stdout, r.stderr), (0, "", ""))
        with open(self.saida, encoding="utf-8") as f:
            onde, chave = f.read().splitlines()
        return onde, chave

    def _rodar(self, interpretador, pergunta, *, codigo=0, nome="Codex", entrada=""):
        argv = term._argv_embrulho(term._argv_programa([self.programa], pergunta), nome)
        argv[0] = interpretador
        ambiente = dict(os.environ, SAIDA_FALSA=self.saida, CODIGO_FALSO=str(codigo))
        return subprocess.run(argv, input=entrada, capture_output=True, text=True, timeout=10, env=ambiente)

    def _argv_recebido(self):
        with open(self.saida, "rb") as f:
            bruto = f.read()
        return [parte.decode("utf-8") for parte in bruto.split(b"\0")[:-1]]

    def test_ha_um_interpretador_para_testar(self):
        self.assertTrue(self._interpretadores())

    def test_o_programa_recebe_a_pergunta_inteira_como_um_argumento(self):
        for nome, caminho in self._interpretadores():
            for pergunta in self.PERGUNTAS:
                with self.subTest(interpretador=nome, pergunta=pergunta[:20]):
                    r = self._rodar(caminho, pergunta)
                    self.assertEqual(r.returncode, 0, r.stderr)
                    self.assertEqual(self._argv_recebido(), [pergunta])

    def test_pergunta_que_comeca_com_hifen_vai_depois_de_dois_tracos(self):
        for nome, caminho in self._interpretadores():
            with self.subTest(interpretador=nome):
                self._rodar(caminho, "-n e outra coisa")
                self.assertEqual(self._argv_recebido(), ["--", "-n e outra coisa"])

    def test_sem_pergunta_o_programa_abre_sem_argumentos(self):
        for nome, caminho in self._interpretadores():
            with self.subTest(interpretador=nome):
                self._rodar(caminho, "")
                self.assertEqual(self._argv_recebido(), [])

    def test_o_programa_comeca_na_pasta_pedida(self):
        pasta = os.path.realpath(self.tmp.name)
        for nome, caminho in self._interpretadores():
            with self.subTest(interpretador=nome):
                self.assertEqual(self._rodar_sonda(caminho, pasta=pasta)[0], pasta)

    def test_pasta_que_nao_existe_ou_nao_e_absoluta_nao_derruba_o_programa(self):
        inicio = os.path.realpath(self.inicio)
        for nome, caminho in self._interpretadores():
            for pasta in ("", "relativa", os.path.join(self.tmp.name, "nao-existe"), "-n"):
                with self.subTest(interpretador=nome, pasta=pasta):
                    self.assertEqual(self._rodar_sonda(caminho, pasta=pasta)[0], inicio)

    def test_a_chave_de_api_some_so_quando_mandam_tirar(self):
        for nome, caminho in self._interpretadores():
            with self.subTest(interpretador=nome):
                self.assertEqual(self._rodar_sonda(caminho)[1], "chave-de-teste")
                self.assertEqual(self._rodar_sonda(caminho, remover=("OPENAI_API_KEY",))[1], "AUSENTE")

    def test_deu_certo_sai_calado_e_com_zero(self):
        for nome, caminho in self._interpretadores():
            with self.subTest(interpretador=nome):
                r = self._rodar(caminho, "oi", codigo=0)
                self.assertEqual((r.returncode, r.stdout, r.stderr), (0, "", ""))

    def test_com_erro_avisa_espera_o_enter_e_devolve_o_codigo(self):
        for nome, caminho in self._interpretadores():
            with self.subTest(interpretador=nome):
                r = self._rodar(caminho, "oi", codigo=3, nome="Claude Code", entrada="\n")
                self.assertEqual(r.returncode, 3)
                self.assertIn("Claude Code saiu com erro (3).", r.stdout)
                self.assertIn("Aperte Enter para fechar.", r.stdout)

    def test_com_erro_e_sem_teclado_nao_fica_esperando(self):
        for nome, caminho in self._interpretadores():
            with self.subTest(interpretador=nome):
                r = self._rodar(caminho, "oi", codigo=7, entrada="")
                self.assertEqual(r.returncode, 7)


if __name__ == "__main__":
    unittest.main()