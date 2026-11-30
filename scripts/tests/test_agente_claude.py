import json
import os
import tempfile
import unittest

from clippit_ia import erros
from clippit_ia.agente import claude, criar_sessao
from clippit_ia.agente.claude import SessaoClaude
from tests.test_agente_util import apagar_saida_fake, params_claude


class ClaudeAgenteTest(unittest.TestCase):
    def _sem_mudar(self, passos, pensando, texto):
        pass

    def test_argv_acesso_leitura(self):
        p = params_claude("simple", acesso="leitura")
        s = criar_sessao(p)
        argv = s._argv()
        self.assertIn("--permission-prompts", argv)
        self.assertIn("none", argv)
        self.assertNotIn("--permission-prompt-tool", argv)

    def test_argv_total(self):
        argv = criar_sessao(params_claude("simple", acesso="total"))._argv()
        self.assertIn("--dangerously-skip-permissions", argv)

    def test_argv_edicoes(self):
        argv = criar_sessao(params_claude("simple", acesso="edicoes"))._argv()
        self.assertIn("acceptEdits", " ".join(argv))

    def test_completo(self):
        r = criar_sessao(params_claude("simple")).enviar("oi", self._sem_mudar)
        self.assertEqual(r.fim, "completo")
        self.assertIn("Linux", r.texto)
        self.assertTrue(any(p["ferramenta"] == "comando" for p in r.passos))

    def test_aprovacao(self):
        s = criar_sessao(params_claude("aprovacao", acesso="perguntar"))
        r1 = s.enviar("mexe", self._sem_mudar)
        self.assertEqual(r1.fim, "aprovacao")
        self.assertRegex(r1.aprovacao.titulo, r"^O .+ quer (rodar um comando|editar um arquivo|usar a ferramenta .+)$")
        r2 = s.responder(r1.aprovacao.id, "permitir", self._sem_mudar)
        self.assertEqual(r2.fim, "completo")
        self.assertIn("Permitido", r2.texto)

    def test_titulo_do_cartao_tem_verbo_no_infinitivo(self):
        # O título do passo é gerúndio ("Rodando comando") e dava "O Claude Code quer rodando comando".
        casos = {
            "Bash": "O Claude Code quer rodar um comando",
            "Read": "O Claude Code quer ler um arquivo",
            "Edit": "O Claude Code quer editar um arquivo",
            "Write": "O Claude Code quer editar um arquivo",
            "MultiEdit": "O Claude Code quer editar um arquivo",
            "Glob": "O Claude Code quer procurar arquivos",
            "WebSearch": "O Claude Code quer pesquisar na internet",
            "WebFetch": "O Claude Code quer abrir uma página da internet",
            "Task": "O Claude Code quer usar um subagente",
            "mcp__github__criar_issue": "O Claude Code quer usar a ferramenta criar_issue",
            "Qualquer": "O Claude Code quer usar a ferramenta Qualquer",
            "": "O Claude Code quer usar a ferramenta desconhecida",
        }
        for ferramenta, esperado in casos.items():
            with self.subTest(ferramenta=ferramenta):
                self.assertEqual(claude.titulo_aprovacao("Claude Code", ferramenta), esperado)

    def test_aprovacao_sessao_updated_permissions(self):
        with tempfile.NamedTemporaryFile("w+", delete=False) as tmp:
            caminho = tmp.name
        try:
            env = dict(os.environ)
            env["CLIPPIT_FAKE_CENARIO"] = "aprovacao"
            env["CLIPPIT_FAKE_OUT"] = caminho
            s = criar_sessao(params_claude("aprovacao", ambiente=env))
            r1 = s.enviar("x", self._sem_mudar)
            s.responder(r1.aprovacao.id, "sessao", self._sem_mudar)
            with open(caminho, encoding="utf-8") as f:
                obj = None
                for ln in f:
                    candidato = json.loads(ln)
                    if "aprovacao" in candidato:
                        obj = candidato
                        break
                self.assertIsNotNone(obj)
            perm = obj["aprovacao"]["response"]["response"]["updatedPermissions"]
            self.assertTrue(perm)
            self.assertEqual(perm[0].get("destination"), "session")
        finally:
            apagar_saida_fake(caminho)

    def test_tool_result_redigido(self):
        env = dict(os.environ)
        env["CLIPPIT_FAKE_CENARIO"] = "saida_segredo"
        r = criar_sessao(params_claude("simple", ambiente=env)).enviar("x", self._sem_mudar)
        p = next(x for x in r.passos if x["ferramenta"] == "comando")
        self.assertIn("***", p.get("resumo") or "")
        self.assertNotIn("sk-", p.get("resumo") or "")

    def test_auth(self):
        with self.assertRaises(erros.ErroAutenticacao):
            criar_sessao(params_claude("auth")).enviar("x", self._sem_mudar)

    def test_modelo_invalido(self):
        with self.assertRaises(erros.ErroConfiguracao):
            criar_sessao(params_claude("simple", modelo=";rm")).enviar("x", self._sem_mudar)


def tool_use(tid: str, nome: str, entrada: dict) -> dict:
    return {"type": "assistant", "message": {"content": [{"type": "tool_use", "id": tid, "name": nome, "input": entrada}]}}


def tool_result(tid: str, erro: bool = False) -> dict:
    bloco = {"type": "tool_result", "tool_use_id": tid, "content": "ok", "is_error": erro}
    return {"type": "user", "message": {"content": [bloco]}}


class ClaudeArquivosTest(unittest.TestCase):
    """Os arquivos que o Claude Code grava ou edita aparecem no passo que mexeu neles."""

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.pasta = os.path.realpath(tmp.name)
        self.s = self.nova_sessao()

    def nova_sessao(self) -> SessaoClaude:
        return SessaoClaude(params_claude("simple", cwd=self.pasta))

    def criar(self, nome: str) -> str:
        caminho = os.path.join(self.pasta, nome)
        with open(caminho, "w", encoding="utf-8") as f:
            f.write("x")
        return caminho

    def rodar(self, nome: str, entrada: dict, erro: bool = False) -> dict:
        self.s._processar_evento(tool_use("t1", nome, entrada))
        self.s._processar_evento(tool_result("t1", erro))
        return self.s._passos.obter("t1")

    def test_ferramentas_que_gravam_mostram_o_arquivo(self):
        casos = [
            ("Write", "file_path", "salvo"),
            ("Edit", "file_path", "editado"),
            ("MultiEdit", "file_path", "editado"),
            ("NotebookEdit", "notebook_path", "editado"),
        ]
        for nome, chave, acao in casos:
            with self.subTest(ferramenta=nome):
                self.s = self.nova_sessao()
                caminho = self.criar("a.txt")
                passo = self.rodar(nome, {chave: caminho, "content": "x" * 1000})
                self.assertEqual([(a["caminho"], a["tipo"], a["acao"]) for a in passo["arquivos"]],
                                 [(caminho, "arquivo", acao)])
                self.assertEqual(self.s._arquivos_do_turno, {})  # nada preso à espera do resultado

    def test_caminho_relativo_vale_a_partir_da_pasta_da_sessao(self):
        caminho = self.criar("rel.png")
        passo = self.rodar("Write", {"file_path": "rel.png"})
        self.assertEqual([(a["caminho"], a["tipo"]) for a in passo["arquivos"]], [(caminho, "imagem")])

    def test_erro_ou_arquivo_que_nao_existe_nao_mostra_nada(self):
        self.assertNotIn("arquivos", self.rodar("Edit", {"file_path": self.criar("a.txt")}, erro=True))
        self.assertNotIn("arquivos", self.rodar("Write", {"file_path": os.path.join(self.pasta, "nao-existe.txt")}))

    def test_ferramentas_que_so_leem_nao_mostram_arquivo(self):
        self.assertNotIn("arquivos", self.rodar("Read", {"file_path": self.criar("a.txt")}))
