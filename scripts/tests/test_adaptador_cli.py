import json
import os
import stat
import sys
import tempfile
import textwrap
import time
import unittest
from types import SimpleNamespace
from unittest import mock

from clippit_ia import base, erros, programas
from clippit_ia.adaptadores import cli as adaptador_cli
from clippit_ia.adaptadores.cli import AdaptadorCli

_FIXTURES = os.path.join(os.path.dirname(__file__), "fixtures")
_FAKE_ENV_LOG = "CLIPPIT_FAKE_CLI_LOG"
_FAKE_ENV_MODE = "CLIPPIT_FAKE_CLI_MODE"
_FAKE_ENV_PID = "CLIPPIT_FAKE_CLI_PID"


def _escrever_fake(destino: str, corpo: str):
    with open(destino, "w", encoding="utf-8") as f:
        f.write(textwrap.dedent(corpo).lstrip())
    os.chmod(destino, stat.S_IRWXU)


def _provedor_claude(**kw):
    cli_padrao = dict(
        comando="claude",
        login=["auth", "status"],
        entrar="claude auth login",
        remover_env=["ANTHROPIC_API_KEY"],
        formato="claude-stream-json",
        args=[
            "-p", "--output-format", "stream-json", "--verbose",
            "--include-partial-messages", "--no-session-persistence",
            "--tools", "", "--disable-slash-commands",
            "--strict-mcp-config", "--setting-sources", "",
        ],
        args_modelo=["--model", "{modelo}"],
    )
    dados = dict(
        id="cli-claude",
        nome="Claude Code (sua assinatura)",
        protocolo="cli",
        auth={"tipo": "nenhuma"},
        modelos={"sugeridos": ["padrao", "sonnet", "haiku"]},
    )
    dados.update(kw)
    if "cli" in dados:
        dados["cli"] = {**cli_padrao, **dados["cli"]}
    else:
        dados["cli"] = cli_padrao
    return base.Provedor(**dados)


def _provedor_codex(**kw):
    cli_padrao = dict(
        comando="codex",
        login=["login", "status"],
        entrar="codex login",
        remover_env=["OPENAI_API_KEY"],
        formato="codex-json",
        args=["exec", "--json", "-s", "read-only", "--skip-git-repo-check", "-"],
        args_modelo=["-m", "{modelo}"],
    )
    dados = dict(
        id="cli-codex",
        nome="Codex (sua assinatura ChatGPT)",
        protocolo="cli",
        auth={"tipo": "nenhuma"},
        modelos={"sugeridos": ["padrao"]},
    )
    dados.update(kw)
    dados["cli"] = {**cli_padrao, **(dados.get("cli") or {})}
    return base.Provedor(**dados)


def _req(**kw):
    padrao = dict(modelo="padrao", mensagens=[{"role": "user", "content": "oi"}])
    padrao.update(kw)
    return base.Requisicao(**padrao)


class FakeCliMixin(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.log_path = os.path.join(self.tmp.name, "registro.json")
        self.pid_path = os.path.join(self.tmp.name, "filho.pid")

    def tearDown(self):
        self.tmp.cleanup()

    def _instalar_fake(self, corpo_extra: str) -> str:
        path = os.path.join(self.tmp.name, "fake-cli")
        cabeca = f'''#!/usr/bin/env {sys.executable}
import json, os, sys
log = os.environ.get("{_FAKE_ENV_LOG}", "")
pidf = os.environ.get("{_FAKE_ENV_PID}", "")
modo = os.environ.get("{_FAKE_ENV_MODE}", "")
if pidf:
    with open(pidf, "w", encoding="utf-8") as f:
        f.write(str(os.getpid()))
registro = {{
    "argv": sys.argv,
    "cwd": os.getcwd(),
    "stdin": sys.stdin.read(),
    "env_api_key": os.environ.get("ANTHROPIC_API_KEY"),
    "env_openai": os.environ.get("OPENAI_API_KEY"),
}}
if log:
    with open(log, "w", encoding="utf-8") as f:
        json.dump(registro, f)
'''
        _escrever_fake(path, cabeca + corpo_extra)
        return path

    def _adaptador(self, path, provedor=None):
        fabrica = provedor or _provedor_claude
        return AdaptadorCli(fabrica(cli={"comando": path}))


class ExecutarSucessoTest(FakeCliMixin):
    def test_stream_fixture_e_on_text_final(self):
        fixture = os.path.join(_FIXTURES, "claude_stream.jsonl")
        path = self._instalar_fake(f'''
if modo == "stream":
    with open({fixture!r}, encoding="utf-8") as src:
        for ln in src:
            sys.stdout.write(ln if ln.endswith("\\n") else ln + "\\n")
            sys.stdout.flush()
    sys.exit(0)
''')
        os.environ[_FAKE_ENV_MODE] = "stream"
        chamadas = []
        try:
            r = self._adaptador(path).executar(_req(on_text=chamadas.append))
        finally:
            os.environ.pop(_FAKE_ENV_MODE, None)
        self.assertEqual(r["content"], "ok")
        self.assertEqual(r["usage"]["prompt_tokens"], 42)
        self.assertEqual(chamadas[-1], "ok")

    def test_prompt_stdin_nao_argv(self):
        path = self._instalar_fake('''
sys.stdout.write('{"type":"result","subtype":"success","result":"x","is_error":false}\\n')
sys.exit(0)
''')
        os.environ[_FAKE_ENV_LOG] = self.log_path
        os.environ["ANTHROPIC_API_KEY"] = "sk-teste-SEGREDO1234567890"
        cwd_antes = os.getcwd()
        try:
            self._adaptador(path).executar(_req(
                mensagens=[{"role": "system", "content": "Regra"},
                           {"role": "user", "content": "pergunta"}],
            ))
        finally:
            os.environ.pop(_FAKE_ENV_LOG, None)
            os.environ.pop("ANTHROPIC_API_KEY", None)
        with open(self.log_path, encoding="utf-8") as f:
            reg = json.load(f)
        self.assertNotIn("pergunta", " ".join(reg["argv"]))
        self.assertIn("Usuário: pergunta", reg["stdin"])
        self.assertIn("Regra", reg["stdin"])
        self.assertIsNone(reg["env_api_key"])
        self.assertNotEqual(reg["cwd"], cwd_antes)

    def test_modelo_padrao_sem_flag_sonnet_com_flag(self):
        for modelo, deve_ter in [("padrao", False), ("sonnet", True)]:
            log = os.path.join(self.tmp.name, f"log-{modelo}.json")
            path = self._instalar_fake('''
sys.stdout.write('{"type":"result","subtype":"success","result":"y","is_error":false}\\n')
sys.exit(0)
''')
            os.environ[_FAKE_ENV_LOG] = log
            self._adaptador(path).executar(_req(modelo=modelo))
            os.environ.pop(_FAKE_ENV_LOG, None)
            with open(log, encoding="utf-8") as f:
                argv = json.load(f)["argv"]
            self.assertEqual("--model" in argv, deve_ter)

    def test_imagem_vira_marcador(self):
        path = self._instalar_fake('''
sys.stdout.write('{"type":"result","subtype":"success","result":"z","is_error":false}\\n')
sys.exit(0)
''')
        os.environ[_FAKE_ENV_LOG] = self.log_path
        self._adaptador(path).executar(_req(mensagens=[{
            "role": "user",
            "content": [{"type": "text", "text": "a"}, {"type": "image_url", "image_url": {"url": "x"}}],
        }]))
        os.environ.pop(_FAKE_ENV_LOG, None)
        with open(self.log_path, encoding="utf-8") as f:
            stdin = json.load(f)["stdin"]
        self.assertIn("[imagem omitida]", stdin)


class ErrosExecucaoTest(FakeCliMixin):
    def test_sem_binario(self):
        with self.assertRaises(erros.ErroConfiguracao) as ctx:
            AdaptadorCli(_provedor_claude(cli={"comando": "comando-inexistente-clippit-xyz"})).executar(_req())
        self.assertIn("não está instalado", str(ctx.exception))

    def test_nao_logado(self):
        path = self._instalar_fake('''
print("not logged in", file=sys.stderr)
sys.exit(1)
''')
        with self.assertRaises(erros.ErroAutenticacao) as ctx:
            self._adaptador(path).executar(_req())
        self.assertIn("auth login", ctx.exception.mensagem)

    def test_limite_uso(self):
        path = self._instalar_fake('''
print('{"type":"assistant","error":"rate_limit","is_api_error_message":true,'
      '"message":{"content":[{"type":"text","text":"usage limit reached for org"}]}}')
print('{"type":"result","subtype":"success","is_error":true,"result":"limit"}')
sys.exit(0)
''')
        with self.assertRaises(erros.ErroLimite):
            self._adaptador(path).executar(_req())

    def test_saida_nao_zero_sem_vazar_chave(self):
        path = self._instalar_fake('''
print("internal error sk-ant-teste-SEGREDO1234567890", file=sys.stderr)
sys.exit(2)
''')
        with self.assertRaises(erros.ErroServidor) as ctx:
            AdaptadorCli(_provedor_claude(cli={"comando": path})).executar(_req())
        self.assertNotIn("SEGREDO", ctx.exception.mensagem)

    def test_sem_ferramentas(self):
        path = self._instalar_fake("sys.exit(0)")
        with self.assertRaises(erros.ErroSemFerramentas):
            self._adaptador(path).executar(_req(ferramentas=[{"type": "function", "function": {"name": "x"}}]))

    def test_timeout_sem_linhas(self):
        path = self._instalar_fake('''
import time
time.sleep(30)
''')
        with self.assertRaises(erros.ErroRede) as ctx:
            self._adaptador(path).executar(_req(timeout=0.5))
        self.assertIn("demorou demais", ctx.exception.mensagem)

    def test_cancelamento_mata_filho(self):
        path = self._instalar_fake('''
import time
for _ in range(400):
    sys.stdout.write('{"type":"stream_event","event":{"type":"content_block_delta",'
                     '"delta":{"type":"text_delta","text":"."}}}\\n')
    sys.stdout.flush()
    time.sleep(0.03)
''')
        os.environ[_FAKE_ENV_PID] = self.pid_path
        n = 0

        def cancel():
            nonlocal n
            n += 1
            if n >= 2:
                raise RuntimeError("cancelado")

        t0 = time.time()
        try:
            with self.assertRaises(RuntimeError):
                self._adaptador(path).executar(_req(cancel_check=cancel, timeout=60))
        finally:
            os.environ.pop(_FAKE_ENV_PID, None)
        self.assertLess(time.time() - t0, 8)
        with open(self.pid_path, encoding="utf-8") as f:
            pid = int(f.read().strip())
        try:
            os.kill(pid, 0)
            vivo = True
        except ProcessLookupError:
            vivo = False
        self.assertFalse(vivo)


class CodexJsonTest(FakeCliMixin):
    def test_interpretador_codex(self):
        path = self._instalar_fake('''
print('{"type":"item.completed","item":{"id":"1","type":"agent_message","text":"Feito."}}')
print('{"type":"turn.completed","usage":{"input_tokens":10,"output_tokens":5}}')
''')
        r = AdaptadorCli(_provedor_codex(cli={"comando": path})).executar(_req())
        self.assertEqual(r["content"], "Feito.")
        self.assertEqual(r["usage"]["prompt_tokens"], 10)

    def test_reconexao_no_meio_nao_e_erro(self):
        # O Codex avisa "Reconnecting..." (como evento de erro) e segue tentando: se a resposta vem, valeu.
        path = self._instalar_fake('''
print('{"type":"thread.started","thread_id":"t"}')
print('{"type":"error","message":"Reconnecting... 1/5 (stream disconnected before completion)"}')
print('{"type":"error","message":"Reconnecting... 2/5 (stream disconnected before completion)"}')
print('{"type":"item.completed","item":{"id":"item_0","type":"agent_message","text":"Oii!"}}')
print('{"type":"turn.completed","usage":{"input_tokens":21431,"cached_input_tokens":7808,"output_tokens":11}}')
''')
        r = AdaptadorCli(_provedor_codex(cli={"comando": path})).executar(_req())
        self.assertEqual(r["content"], "Oii!")
        self.assertEqual(r["usage"], {"prompt_tokens": 21431, "completion_tokens": 11})

    def test_turno_concluido_supera_o_aviso_do_caminho(self):
        path = self._instalar_fake('''
print('{"type":"error","message":"stream error: connection reset"}')
print('{"type":"item.completed","item":{"id":"item_0","type":"agent_message","text":"Mesmo assim, oi."}}')
print('{"type":"turn.completed","usage":{"input_tokens":5,"output_tokens":3}}')
''')
        r = AdaptadorCli(_provedor_codex(cli={"comando": path})).executar(_req())
        self.assertEqual(r["content"], "Mesmo assim, oi.")

    def test_erro_de_verdade_mostra_o_motivo(self):
        # O erro do Codex vem em `message` (na raiz) ou em `error.message`; nunca a mensagem pode sumir.
        path = self._instalar_fake('''
print('{"type":"error","message":"The model gpt-x does not exist"}')
print('{"type":"turn.failed","error":{"message":"The model gpt-x does not exist"}}')
sys.exit(1)
''')
        with self.assertRaises(erros.ErroServidor) as ctx:
            AdaptadorCli(_provedor_codex(cli={"comando": path})).executar(_req())
        self.assertIn("The model gpt-x does not exist", ctx.exception.mensagem)

    def test_erro_so_na_raiz_mostra_o_motivo(self):
        path = self._instalar_fake('''
print('{"type":"error","message":"algo deu errado de verdade"}')
sys.exit(1)
''')
        with self.assertRaises(erros.ErroServidor) as ctx:
            AdaptadorCli(_provedor_codex(cli={"comando": path})).executar(_req())
        self.assertIn("algo deu errado de verdade", ctx.exception.mensagem)
        self.assertNotIn("{}", ctx.exception.mensagem)

    def test_turno_falho_vale_mesmo_com_texto_antes(self):
        path = self._instalar_fake('''
print('{"type":"item.completed","item":{"id":"item_0","type":"agent_message","text":"pela metade"}}')
print('{"type":"turn.failed","error":{"message":"conexão perdida"}}')
sys.exit(1)
''')
        with self.assertRaises(erros.ErroServidor) as ctx:
            AdaptadorCli(_provedor_codex(cli={"comando": path})).executar(_req())
        self.assertIn("conexão perdida", ctx.exception.mensagem)


class ClaudeEventosTest(FakeCliMixin):
    """Eventos que o Claude Code imprime no stream-json além do texto."""

    @staticmethod
    def _saida(*linhas):
        return "".join(f"print({ln!r})\n" for ln in linhas)

    def test_aviso_de_limite_permitido_nao_e_erro(self):
        # O Claude Code manda `rate_limit_event` a cada pedido, inclusive com status "allowed": é só o
        # medidor da assinatura. Tratar como erro derrubaria toda resposta.
        path = self._instalar_fake(self._saida(
            '{"type":"system","subtype":"init"}',
            '{"type":"rate_limit_event","rate_limit_info":{"status":"allowed","resetsAt":1795820400,'
            '"rateLimitType":"five_hour","overageStatus":"rejected","isUsingOverage":false}}',
            '{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"Oi"}}}',
            '{"type":"result","subtype":"success","result":"Oi","is_error":false,'
            '"usage":{"input_tokens":3,"output_tokens":1}}'))
        r = self._adaptador(path).executar(_req())
        self.assertEqual(r["content"], "Oi")
        self.assertEqual(r["usage"]["prompt_tokens"], 3)

    def test_aviso_de_limite_proximo_tambem_nao_e_erro(self):
        path = self._instalar_fake(self._saida(
            '{"type":"rate_limit_event","rate_limit_info":{"status":"allowed_warning","utilization":0.91}}',
            '{"type":"result","subtype":"success","result":"Oi","is_error":false}'))
        self.assertEqual(self._adaptador(path).executar(_req())["content"], "Oi")

    def test_limite_barrado_vira_erro_de_limite(self):
        path = self._instalar_fake(self._saida(
            '{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","rateLimitType":"five_hour"}}'))
        with self.assertRaises(erros.ErroLimite) as ctx:
            self._adaptador(path).executar(_req())
        self.assertFalse(ctx.exception.recuperavel)


class StatusTest(FakeCliMixin):
    def test_status_ausente(self):
        st = AdaptadorCli(_provedor_claude(cli={"comando": "nao-existe-clippit-cli"})).status()
        self.assertFalse(st["instalado"])

    def test_status_logado(self):
        path = self._instalar_fake('''
if sys.argv[-2:] == ["auth", "status"]:
    print('{"loggedIn": true}')
    sys.exit(0)
sys.exit(1)
''')
        st = AdaptadorCli(_provedor_claude(cli={"comando": path})).status()
        self.assertTrue(st["instalado"])
        self.assertTrue(st["logado"])

    def test_status_deslogado(self):
        path = self._instalar_fake('''
print('{"loggedIn": false}')
sys.exit(1)
''')
        st = AdaptadorCli(_provedor_claude(cli={"comando": path})).status()
        self.assertTrue(st["instalado"])
        self.assertFalse(st["logado"])

    def test_testar(self):
        ok_path = self._instalar_fake('''
if sys.argv[-2:] == ["auth", "status"]:
    print('{"loggedIn": true}')
''')
        self.assertTrue(AdaptadorCli(_provedor_claude(cli={"comando": ok_path})).testar()["ok"])
        bad = self._instalar_fake('print(\'{"loggedIn": false}\'); sys.exit(1)')
        t = AdaptadorCli(_provedor_claude(cli={"comando": bad})).testar()
        self.assertFalse(t["ok"])
        miss = AdaptadorCli(_provedor_claude(cli={"comando": "ausente-xyz"})).testar()
        self.assertFalse(miss["ok"])


class StatusCompletoTest(FakeCliMixin):
    """O que o painel mostra: onde o programa está, a versão e como a pessoa entrou."""

    def test_caminho_origem_versao_e_conta(self):
        path = self._instalar_fake('''
if sys.argv[-1] == "--version":
    print("2.1.330 (Claude Code)")
    sys.exit(0)
print(json.dumps({"loggedIn": True, "authMethod": "claude.ai"}, indent=2))
''')
        st = AdaptadorCli(_provedor_claude(cli={"comando": path})).status()
        self.assertTrue(st["instalado"] and st["logado"])
        self.assertEqual(st["caminho"], path)
        self.assertEqual(st["origem"], "caminho informado")
        self.assertEqual(st["versao"], "2.1.330")
        self.assertEqual(st["conta"], "claude.ai")  # o JSON vem indentado em várias linhas
        self.assertEqual(st["dica_login"], "claude auth login")

    def test_codex_diz_como_entrou_em_texto(self):
        casos = (("Logged in using ChatGPT", 0, True, "ChatGPT"),
                 ("Logged in using an API key - sk-proj-***ABCD", 0, True, "chave de API"),
                 ("Logged in", 0, True, ""),
                 ("Not logged in", 1, False, ""))
        for saida, codigo, logado, conta in casos:
            with self.subTest(saida):
                path = self._instalar_fake(f'''
if sys.argv[-1] == "--version":
    print("codex-cli 0.171.0-alpha.13.2")
    sys.exit(0)
print({saida!r})
sys.exit({codigo})
''')
                st = AdaptadorCli(_provedor_codex(cli={"comando": path})).status()
                self.assertEqual((st["logado"], st["conta"]), (logado, conta))
                self.assertEqual(st["versao"], "0.171.0-alpha.13.2")

    def test_deslogado_nao_tem_conta(self):
        path = self._instalar_fake('print(json.dumps({"loggedIn": False, "authMethod": "claude.ai"})); sys.exit(1)')
        st = AdaptadorCli(_provedor_claude(cli={"comando": path})).status()
        self.assertFalse(st["logado"])
        self.assertEqual(st["conta"], "")

    def test_nao_instalado_tem_todos_os_campos(self):
        st = AdaptadorCli(_provedor_claude(cli={"comando": "clippit-nao-existe-xyz"})).status()
        self.assertEqual(st, {"instalado": False, "logado": False, "comando": "clippit-nao-existe-xyz",
                              "caminho": "", "origem": "", "versao": "", "conta": "",
                              "dica_login": "claude auth login"})

    def test_login_nao_pode_ficar_esperando_entrada(self):
        # Um programa que pergunta algo no login não trava o painel: a entrada é vazia.
        path = self._instalar_fake('''
if sys.argv[-1] != "--version":
    resposta = sys.stdin.read()
    print(json.dumps({"loggedIn": resposta == ""}))
''')
        self.assertTrue(AdaptadorCli(_provedor_claude(cli={"comando": path})).status()["logado"])


class OndeEstaOProgramaTest(FakeCliMixin):
    """O painel roda com o PATH da sessão gráfica, que não tem ~/.local/bin nem as extensões do editor."""

    NOME = "clippit-cli-de-teste"

    def setUp(self):
        super().setUp()
        self.casa = os.path.join(self.tmp.name, "casa")
        os.makedirs(self.casa)
        patch = mock.patch.dict(os.environ, {"HOME": self.casa, "PATH": "/usr/bin:/bin"})
        patch.start()
        self.addCleanup(patch.stop)

    def instalar_em(self, pasta):
        fake = self._instalar_fake('''
if sys.argv[-1] == "--version":
    print("9.8.7")
    sys.exit(0)
if sys.argv[-2:] == ["auth", "status"]:
    print('{"loggedIn": true}')
    sys.exit(0)
print(json.dumps({"type": "result", "result": "ok", "usage": {}}))
''')
        destino = os.path.join(self.casa, pasta)
        os.makedirs(destino, exist_ok=True)
        caminho = os.path.join(destino, self.NOME)
        os.replace(fake, caminho)
        return caminho

    def provedor(self, **cli):
        return _provedor_claude(cli={"comando": self.NOME, **cli})

    def test_acha_em_local_bin_fora_do_path(self):
        caminho = self.instalar_em(".local/bin")
        st = AdaptadorCli(self.provedor()).status()
        self.assertTrue(st["instalado"] and st["logado"])
        self.assertEqual((st["caminho"], st["origem"], st["versao"]), (caminho, "~/.local/bin", "9.8.7"))

    def test_acha_dentro_de_extensao_do_editor(self):
        caminho = self.instalar_em(".cursor/extensions/anthropic.claude-code-2.1.332-linux-x64/resources/native-binary")
        procurar = [{"glob": ".cursor/extensions/anthropic.claude-code-*/resources/native-binary/" + self.NOME,
                     "origem": "extensão do Cursor"}]
        st = AdaptadorCli(self.provedor(procurar=procurar)).status()
        self.assertTrue(st["instalado"])
        self.assertEqual((st["caminho"], st["origem"]), (caminho, "extensão do Cursor"))

    def test_provedor_do_usuario_nao_procura_em_extensoes(self):
        self.instalar_em(".cursor/extensions/anthropic.claude-code-2.1.332-linux-x64/resources/native-binary")
        procurar = [{"glob": ".cursor/extensions/anthropic.claude-code-*/resources/native-binary/" + self.NOME}]
        provedor = _provedor_claude(cli={"comando": self.NOME, "procurar": procurar}, personalizado=True)
        self.assertFalse(AdaptadorCli(provedor).status()["instalado"])

    def test_executa_o_programa_achado_fora_do_path(self):
        self.instalar_em(".local/bin")
        r = AdaptadorCli(self.provedor()).executar(_req())
        self.assertEqual(r["content"], "ok")

    def test_nao_instalado_diz_isso_ao_executar(self):
        with self.assertRaises(erros.ErroConfiguracao) as e:
            AdaptadorCli(self.provedor()).executar(_req())
        self.assertIn("não está instalado", e.exception.mensagem)

    def test_o_programa_acha_o_node_e_os_vizinhos_no_proprio_path(self):
        # Programas instalados pelo npm começam com `#!/usr/bin/env node`: o PATH deles inclui a pasta do programa.
        caminho = self.instalar_em(".npm-global/bin")
        env = adaptador_cli.ambiente_cli(self.provedor().cli, caminho)
        self.assertEqual(env["PATH"].split(os.pathsep)[0], os.path.dirname(caminho))
        self.assertIn("/usr/bin", env["PATH"].split(os.pathsep))


ARGS_ESFORCO_CLAUDE = ["--effort", "{esforco}"]
ARGS_ESFORCO_CODEX = ["-c", 'model_reasoning_effort="{esforco}"']


class EsforcoNoArgvTest(unittest.TestCase):
    """Como o nível de esforço chega na linha de comando do programa."""

    def claude(self, **cli):
        return _provedor_claude(cli={"args_esforco": ARGS_ESFORCO_CLAUDE, **cli}).cli

    def codex(self):
        return _provedor_codex(cli={"args_esforco": ARGS_ESFORCO_CODEX}).cli

    def test_modelo_e_esforco_juntos(self):
        argv = adaptador_cli._argv_exec(self.claude(), "opus", "high")
        self.assertEqual(argv[-4:], ["--model", "opus", "--effort", "high"])

    def test_modelo_padrao_nao_manda_modelo_mas_o_esforco_vale(self):
        for padrao in ("padrao", "", None):
            argv = adaptador_cli._argv_exec(self.claude(), padrao, "xhigh")
            self.assertNotIn("--model", argv)
            self.assertEqual(argv[-2:], ["--effort", "xhigh"])

    def test_sem_esforco_nada_e_enviado(self):
        for vazio in ("", None, "   "):
            self.assertNotIn("--effort", adaptador_cli._argv_exec(self.claude(), "opus", vazio))
        self.assertNotIn("--effort", adaptador_cli._argv_exec(self.claude(), "opus"))

    def test_o_que_nao_e_nivel_nao_vira_argumento(self):
        for lixo in ("--model outro", "--dangerous", "a b", 'a"b', "-x", "high;ls"):
            argv = adaptador_cli._argv_exec(self.claude(), "opus", lixo)
            self.assertEqual(argv, adaptador_cli._argv_exec(self.claude(), "opus"), lixo)

    def test_maiusculas_e_espacos_sao_normalizados(self):
        self.assertEqual(adaptador_cli._argv_exec(self.claude(), "opus", " XHigh ")[-2:], ["--effort", "xhigh"])

    def test_programa_sem_args_esforco_ignora_o_esforco(self):
        argv = adaptador_cli._argv_exec(_provedor_claude().cli, "opus", "high")
        self.assertNotIn("--effort", argv)
        self.assertNotIn("high", argv)

    def test_codex_recebe_o_nivel_como_configuracao(self):
        argv = adaptador_cli._argv_exec(self.codex(), "gpt-6-luna", "max")
        self.assertEqual(argv[-4:], ["-m", "gpt-6-luna", "-c", 'model_reasoning_effort="max"'])


class EsforcoExecutadoTest(FakeCliMixin):
    """O pedido de verdade: o programa falso recebe (ou não) o modelo e o esforço."""

    def argv_do_pedido(self, provedor, **req):
        path = self._instalar_fake('''
sys.stdout.write('{"type":"result","subtype":"success","result":"y","is_error":false}\\n')
sys.exit(0)
''')
        os.environ[_FAKE_ENV_LOG] = self.log_path
        try:
            AdaptadorCli(provedor(cli={"comando": path, "args_esforco": ARGS_ESFORCO_CLAUDE})).executar(_req(**req))
        finally:
            os.environ.pop(_FAKE_ENV_LOG, None)
        with open(self.log_path, encoding="utf-8") as f:
            return json.load(f)["argv"]

    def test_o_esforco_do_pedido_chega_ao_programa(self):
        argv = self.argv_do_pedido(_provedor_claude, modelo="claude-opus-4-7", esforco="xhigh")
        self.assertEqual(argv[-4:], ["--model", "claude-opus-4-7", "--effort", "xhigh"])

    def test_sem_esforco_o_programa_usa_o_dele(self):
        self.assertNotIn("--effort", self.argv_do_pedido(_provedor_claude, modelo="opus"))

    def test_nome_de_modelo_que_parece_opcao_nem_roda_o_programa(self):
        path = self._instalar_fake("sys.exit(0)")
        os.environ[_FAKE_ENV_LOG] = self.log_path
        try:
            for nome in ("--dangerously-skip-permissions", "-x", "com espaço", "a;b"):
                with self.subTest(nome), self.assertRaises(erros.ErroConfiguracao) as ctx:
                    AdaptadorCli(_provedor_claude(cli={"comando": path})).executar(_req(modelo=nome))
                self.assertIn("não é válido", ctx.exception.mensagem)
        finally:
            os.environ.pop(_FAKE_ENV_LOG, None)
        self.assertFalse(os.path.exists(self.log_path))

    def test_nome_de_modelo_do_claude_com_colchetes_e_valido(self):
        argv = self.argv_do_pedido(_provedor_claude, modelo="opus[1m]", esforco="high")
        self.assertIn("opus[1m]", argv)


class ListarModelosTest(unittest.TestCase):
    def test_sugeridos_amigaveis(self):
        lista = AdaptadorCli(_provedor_claude()).listar_modelos()
        nomes = {m["id"]: m["nome"] for m in lista}
        self.assertEqual(nomes["padrao"], "Padrão da assinatura")


class MotorCodexAdaptadorTest(FakeCliMixin):
    def setUp(self):
        super().setUp()
        from clippit_ia.agente.utilitario import fechar_global
        from tests.test_agente_util import FAKE_CODEX

        fechar_global()
        self.fake_codex = FAKE_CODEX
        self.spawn_log = os.path.join(self.tmp.name, "spawns.jsonl")

    def tearDown(self):
        from clippit_ia.agente.utilitario import fechar_global

        fechar_global()
        super().tearDown()

    def _codex_com_agente(self, **kw):
        return _provedor_codex(
            cli={
                "agente": {"formato": "codex-app-server", "acessos": ["perguntar", "leitura"]},
                **(kw or {}),
            }
        )

    def _instalar_codex_fake(self, modo: str = "app") -> str:
        if modo == "app":
            path = os.path.join(self.tmp.name, "codex")
            with open(path, "w", encoding="utf-8") as f:
                f.write(f"#!/usr/bin/env {sys.executable}\nimport os, sys\n")
                f.write("if len(sys.argv) > 1 and sys.argv[1] == 'app-server':\n")
                f.write(f"  os.execv(sys.executable, [sys.executable, {self.fake_codex!r}] + sys.argv[1:])\n")
                f.write("if len(sys.argv) > 1 and sys.argv[1] == 'exec':\n")
                f.write("  import json\n  print(json.dumps({'type':'item.completed','item':{'type':'agent_message','text':'exec'}}))\n")
                f.write("  print(json.dumps({'type':'turn.completed','usage':{'input_tokens':1,'output_tokens':1}}))\n")
                f.write("  sys.exit(0)\n")
                f.write("sys.exit(1)\n")
            os.chmod(path, stat.S_IRWXU)
            return path
        path = os.path.join(self.tmp.name, "codex-morto")
        with open(path, "w", encoding="utf-8") as f:
            f.write(f"#!/usr/bin/env {sys.executable}\nimport sys, json\n")
            f.write("if len(sys.argv) > 1 and sys.argv[1] == 'app-server':\n  sys.exit(3)\n")
            f.write("if len(sys.argv) > 1 and sys.argv[1] == 'exec':\n")
            f.write("  print(json.dumps({'type':'item.completed','item':{'type':'agent_message','text':'exec'}}))\n")
            f.write("  print(json.dumps({'type':'turn.completed','usage':{'input_tokens':1,'output_tokens':1}}))\n")
            f.write("  sys.exit(0)\n")
            f.write("sys.exit(1)\n")
        os.chmod(path, stat.S_IRWXU)
        return path

    def _adaptador_motor(self, path, usar=True):
        ad = AdaptadorCli(self._codex_com_agente(comando=path))
        ad.usar_motor = usar
        ad.carregar_config = lambda: {"agente_completo": "false"}
        return ad

    def test_dois_pedidos_um_app_server(self):
        path = self._instalar_codex_fake()
        env = dict(os.environ)
        env["CLIPPIT_FAKE_CENARIO"] = "simple"
        env["CLIPPIT_FAKE_OUT"] = self.spawn_log
        with mock.patch.object(programas, "achar", return_value=SimpleNamespace(caminho=path, origem="teste")):
            with mock.patch.object(adaptador_cli, "ambiente_cli", return_value=env):
                ad = self._adaptador_motor(path)
                ad.executar(_req())
                ad.executar(_req())
        with open(self.spawn_log, encoding="utf-8") as f:
            spawns = [json.loads(ln) for ln in f if "spawn" in ln]
        self.assertEqual(len(spawns), 1)

    def test_usar_motor_falso_usa_exec(self):
        path = self._instalar_codex_fake()
        with mock.patch.object(programas, "achar", return_value=SimpleNamespace(caminho=path, origem="teste")):
            r = self._adaptador_motor(path, usar=False).executar(_req())
        self.assertIn("exec", r["content"])

    def test_app_server_indisponivel_cai_para_exec(self):
        path = self._instalar_codex_fake(modo="morte")
        with mock.patch.object(programas, "achar", return_value=SimpleNamespace(caminho=path, origem="teste")):
            with mock.patch.object(adaptador_cli, "ambiente_cli", return_value=dict(os.environ)):
                r = self._adaptador_motor(path).executar(_req())
        self.assertIn("exec", r["content"])

    def _executar_com_cenario(self, cenario: str):
        path = self._instalar_codex_fake()
        env = dict(os.environ)
        env["CLIPPIT_FAKE_CENARIO"] = cenario
        with mock.patch.object(programas, "achar", return_value=SimpleNamespace(caminho=path, origem="teste")):
            with mock.patch.object(adaptador_cli, "ambiente_cli", return_value=env):
                return self._adaptador_motor(path).executar(_req())

    def test_pedido_de_login_no_app_server_chega_a_pessoa_sem_repetir_no_exec(self):
        """O `exec` pediria o mesmo login (depois de esperar de novo): a mensagem certa vem do app-server."""
        with self.assertRaises(erros.ErroAutenticacao) as ctx:
            self._executar_com_cenario("auth")
        self.assertIn("codex login", str(ctx.exception))

    def test_falha_desconhecida_do_app_server_ainda_tenta_o_exec(self):
        r = self._executar_com_cenario("turno_falhou")
        self.assertIn("exec", r["content"])

    def test_tempo_esgotado_no_app_server_nao_espera_tudo_de_novo_no_exec(self):
        path = self._instalar_codex_fake()
        env = dict(os.environ)
        env["CLIPPIT_FAKE_CENARIO"] = "lento"
        with mock.patch.object(programas, "achar", return_value=SimpleNamespace(caminho=path, origem="teste")):
            with mock.patch.object(adaptador_cli, "ambiente_cli", return_value=env):
                inicio = time.monotonic()
                with self.assertRaises(erros.ErroRede):
                    self._adaptador_motor(path).executar(_req(timeout=0.8))
        self.assertLess(time.monotonic() - inicio, 6.0)


if __name__ == "__main__":
    unittest.main()