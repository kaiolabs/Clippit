import json
import os
import sys
import tempfile
import threading
import time
import unittest

from clippit_ia import erros
from clippit_ia.agente import claude, criar_sessao
from tests.test_agente_util import params_claude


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
            os.unlink(caminho)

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