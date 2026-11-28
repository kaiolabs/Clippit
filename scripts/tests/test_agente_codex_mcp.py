"""MCP do Clippit no driver Codex."""

from __future__ import annotations

import json
import os
import tempfile
import unittest

from clippit_ia.agente import criar_sessao
from tests.test_agente_util import params_codex_cenario


class CodexMcpTest(unittest.TestCase):
    def _sem_mudar(self, passos, pensando, texto):
        pass

    def test_cartao_mcp_forma_real(self):
        s = criar_sessao(params_codex_cenario("mcp_elicitacao_aprovacao"))
        r = s.enviar("x", self._sem_mudar)
        self.assertEqual(r.fim, "aprovacao")
        self.assertEqual(r.aprovacao.titulo, "Usar a ferramenta mudar_algo de clippit")
        self.assertIn("valor", r.aprovacao.detalhe)

    def test_liberada_sem_cartao(self):
        p = params_codex_cenario("mcp_liberada", liberadas=("ler_algo",))
        r = criar_sessao(p).enviar("x", self._sem_mudar)
        self.assertEqual(r.fim, "completo")
        self.assertTrue(any("ler_algo" in (x.get("titulo") or x.get("resumo") or "") for x in r.passos))

    def test_formulario_negado(self):
        s = criar_sessao(params_codex_cenario("mcp_formulario"))
        r = s.enviar("x", self._sem_mudar)
        self.assertEqual(r.fim, "completo")
        self.assertTrue(any("Formulário" in (p.get("titulo") or "") for p in r.passos))

    def test_mcp_falhou_aviso(self):
        r = criar_sessao(params_codex_cenario("mcp_falhou")).enviar("x", self._sem_mudar)
        self.assertEqual(r.fim, "completo")
        self.assertTrue(any("Clippit" in (p.get("titulo") or "") for p in r.passos))


if __name__ == "__main__":
    unittest.main()