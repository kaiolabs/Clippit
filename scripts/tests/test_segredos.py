import os
import tempfile
import unittest
from types import SimpleNamespace
from unittest import mock

from clippit_ia import base, erros, segredos


def provedor_api(id="teste", **kw):
    auth = kw.pop("auth", {"tipo": "bearer", "env": ["TESTE_API_KEY"]})
    return base.Provedor(id=id, nome="Teste", protocolo="openai", auth=auth, **kw)


def provedor_sem_chave():
    return base.Provedor(id="ollama", nome="Ollama", protocolo="openai", auth={"tipo": "nenhuma"})


class SegredosTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.config_dir = self.tmp.name
        self.chamadas = []
        self.env = {}
        self.t = 0.0

    def tearDown(self):
        self.tmp.cleanup()

    def executar(self, cmd, **kw):
        self.chamadas.append((list(cmd), kw))
        if cmd[0] == "secret-tool" and cmd[1] == "lookup":
            if cmd[-1] == "__teste__":
                return SimpleNamespace(returncode=1, stdout="", stderr="")
            pid = cmd[-1]
            chave = getattr(self, "_chaveiro", {}).get(pid)
            if chave:
                return SimpleNamespace(returncode=0, stdout=chave + "\n", stderr="")
            return SimpleNamespace(returncode=1, stdout="", stderr="")
        if cmd[0] == "secret-tool" and cmd[1] == "store":
            pid = cmd[cmd.index("provider") + 1]
            self._chaveiro = getattr(self, "_chaveiro", {})
            self._chaveiro[pid] = kw.get("input", "")
            return SimpleNamespace(returncode=0, stdout="", stderr="")
        if cmd[0] == "secret-tool" and cmd[1] == "clear":
            pid = cmd[-1]
            self._chaveiro.pop(pid, None)
            return SimpleNamespace(returncode=0, stdout="", stderr="")
        return SimpleNamespace(returncode=1, stdout="", stderr="")

    def s(self, **kw):
        return segredos.Segredos(
            self.config_dir,
            ambiente=self.env,
            executar=kw.get("executar", self.executar),
            agora=lambda: self.t,
        )

    def test_ler_chaveiro(self):
        self._chaveiro = {"openai": "sk-teste"}
        p = provedor_api("openai", auth={"tipo": "bearer", "env": ["OPENAI_API_KEY"]})
        self.assertEqual(self.s().ler(p), "sk-teste")
        self.assertEqual(self.s().fonte(p), "keyring")

    def test_chave_nunca_em_argv(self):
        self._chaveiro = {}
        s = self.s()
        p = provedor_api()
        try:
            s.salvar(p, "chave-secreta-123", permitir_arquivo=True)
        except erros.ErroConfiguracao:
            pass
        for cmd, kw in self.chamadas:
            self.assertNotIn("chave-secreta-123", " ".join(cmd))
            if "input" in kw:
                self.assertEqual(kw["input"], "chave-secreta-123")

    def test_ordem_env(self):
        p = provedor_api("gemini", auth={"tipo": "bearer", "env": ["GEMINI_API_KEY", "GOOGLE_API_KEY"]})
        self.env["GOOGLE_API_KEY"] = "g"
        self.assertEqual(self.s().ler(p), "g")
        self.env["GEMINI_API_KEY"] = "gem"
        s = self.s()
        s._cache.clear()
        self.assertEqual(s.ler(p), "gem")

    def test_clippit_id_api_key(self):
        p = provedor_api("cli-claude", auth={"tipo": "bearer"})
        self.env["CLIPPIT_CLI_CLAUDE_API_KEY"] = "x"
        self.assertEqual(self.s().ler(p), "x")

    def test_arquivo_gerenciado(self):
        p = provedor_api()
        pasta = os.path.join(self.config_dir, "segredos")
        os.makedirs(pasta, mode=0o700)
        with open(os.path.join(pasta, "teste.key"), "w") as f:
            f.write("arq\n")
        self.assertEqual(self.s().ler(p), "arq")
        self.assertEqual(self.s().fonte(p), "arquivo")

    def test_arquivo_declarado_no_provedor_e_externo_e_nao_se_apaga(self):
        """`auth.arquivo` (agenix, sops…) é de quem configurou: o Clippit lê, mas não o trata como seu."""
        externo = os.path.join(self.config_dir, "agenix.key")
        with open(externo, "w") as f:
            f.write("chave-do-agenix\n")
        p = provedor_api(auth={"tipo": "bearer", "arquivo": externo})
        self._chaveiro = {}
        s = self.s()
        self.assertEqual(s.ler(p), "chave-do-agenix")
        self.assertEqual(s.fonte(p), "externo")
        s.apagar(p)
        self.assertTrue(os.path.isfile(externo))
        self.assertEqual(self.s().ler(p), "chave-do-agenix")

    def test_salvar_arquivo_permissoes(self):
        def falha_store(cmd, **kw):
            if cmd[1] == "store":
                raise OSError("sem dbus")
            return self.executar(cmd, **kw)

        p = provedor_api()
        s = self.s(executar=falha_store)
        onde = s.salvar(p, "k123", permitir_arquivo=True)
        self.assertEqual(onde, "arquivo")
        caminho = os.path.join(self.config_dir, "segredos", "teste.key")
        self.assertTrue(os.path.isfile(caminho))
        self.assertEqual(os.stat(caminho).st_mode & 0o777, 0o600)
        self.assertEqual(os.stat(os.path.dirname(caminho)).st_mode & 0o777, 0o700)

    def test_sem_keyring(self):
        def falha(cmd, **kw):
            if cmd[1] == "store":
                raise OSError("x")
            return self.executar(cmd, **kw)

        p = provedor_api()
        with self.assertRaises(erros.ErroConfiguracao) as ctx:
            self.s(executar=falha).salvar(p, "k", permitir_arquivo=False)
        self.assertEqual(ctx.exception.detalhe, "sem_keyring")
        self.assertNotIn("k", ctx.exception.mensagem)

    def test_cache_ttl(self):
        self._chaveiro = {"teste": "a"}
        p = provedor_api()
        s = self.s()
        self.assertEqual(s.ler(p), "a")
        self._chaveiro.clear()
        self.assertEqual(s.ler(p), "a")
        self.t = 301
        self.assertIsNone(s.ler(p))

    def test_provedor_sem_chave(self):
        p = provedor_sem_chave()
        self.assertIsNone(self.s().ler(p))
        self.assertEqual(self.s().fonte(p), "nenhuma")

    def test_apagar(self):
        self._chaveiro = {"teste": "x"}
        p = provedor_api()
        s = self.s()
        s.salvar(p, "y", permitir_arquivo=True)
        s.apagar(p)
        self.assertIsNone(s.ler(p))

    def test_keyring_disponivel(self):
        with mock.patch("shutil.which", return_value="/usr/bin/secret-tool"):
            self.assertTrue(self.s().keyring_disponivel())

    def test_secret_tool_ausente(self):
        # Sem o binário o subprocess levanta FileNotFoundError.
        def sem_bin(cmd, **kw):
            raise FileNotFoundError("secret-tool")
        s2 = segredos.Segredos(self.config_dir, ambiente=self.env, executar=sem_bin, agora=lambda: self.t)
        self.assertFalse(s2.keyring_disponivel())
        p = provedor_api()
        self.assertIsNone(s2.ler(p))


class MascaraTest(unittest.TestCase):
    def test_chave_longa_mostra_o_comeco_e_o_fim(self):
        chave = "sk-or-v1-" + "0123456789abcdef" * 4
        self.assertEqual(segredos.mascarar(chave), "sk-or-********cdef")

    def test_chave_media_mostra_menos(self):
        self.assertEqual(segredos.mascarar("abcdefghijkl"), "ab********kl")  # 12
        self.assertEqual(segredos.mascarar("a" * 23), "aa********aa")

    def test_o_limite_entre_as_faixas(self):
        self.assertEqual(segredos.mascarar("x" * 24), "xxxxxx********xxxx")
        self.assertEqual(segredos.mascarar("x" * 11), "********")

    def test_chave_curta_so_ganha_os_asteriscos(self):
        for chave in ("a", "senha", "123456789ab"):
            with self.subTest(chave):
                resultado = segredos.mascarar(chave)
                self.assertEqual(resultado, "********")
                self.assertNotIn(chave, resultado)

    def test_sem_chave_nao_ha_o_que_mostrar(self):
        for vazio in (None, "", "   ", "\n"):
            self.assertEqual(segredos.mascarar(vazio), "")

    def test_espacos_das_pontas_nao_contam(self):
        self.assertEqual(segredos.mascarar("  abcdefghijkl\n"), "ab********kl")

    def test_nunca_devolve_a_chave_inteira(self):
        for n in range(1, 80):
            chave = "".join(chr(33 + (i * 7) % 90) for i in range(n))
            with self.subTest(n=n):
                self.assertNotEqual(segredos.mascarar(chave), chave)
                self.assertNotIn(chave, segredos.mascarar(chave))


if __name__ == "__main__":
    unittest.main()