"""MCP do Clippit no driver Claude Code."""

from __future__ import annotations

import json
import os
import tempfile
import unittest

from clippit_ia.agente import criar_sessao, sessao
from tests.test_agente_util import params_claude


def _params(cenario: str, out_path: str = "", **kw) -> sessao.ParametrosSessao:
    env = dict(os.environ)
    env["CLIPPIT_FAKE_CENARIO"] = cenario
    env.pop("CLIPPIT_FAKE_OUT", None)
    if out_path:
        env["CLIPPIT_FAKE_OUT"] = out_path
    return params_claude(cenario, ambiente=env, **{k: v for k, v in kw.items() if k != "ambiente"})


class ClaudeMcpTest(unittest.TestCase):
    def _sem_mudar(self, passos, pensando, texto):
        pass

    def test_mcp_config_em_arquivo_nao_argv(self):
        with tempfile.NamedTemporaryFile("w+", delete=False) as tmp:
            caminho = tmp.name
        mcp = {
            "clippit": {
                "command": "/bin/true",
                "args": ["--mcp"],
                "env": {"CLIP_TOKEN": "segredo-nao-pode-vazar"},
            }
        }
        try:
            s = criar_sessao(_params("simple", caminho, mcp=mcp))
            s.enviar("oi", self._sem_mudar)
            argv = s._argv()
            self.assertNotIn("segredo", " ".join(argv))
            self.assertTrue(s._mcp_arquivo is None)
            with open(caminho, encoding="utf-8") as f:
                registros = [json.loads(ln) for ln in f if ln.strip()]
            self.assertTrue(any("mcp_config_lido" in r for r in registros))
        finally:
            os.unlink(caminho)
            os.unlink(caminho + ".ambiente")

    def test_allowed_tools_liberadas(self):
        argv = criar_sessao(_params("simple", liberadas=("ler_algo",)))._argv()
        self.assertIn("--allowedTools", argv)
        self.assertIn("mcp__clippit__ler_algo", argv)

    def test_cartao_mcp(self):
        r = criar_sessao(_params("mcp_elicitacao")).enviar("x", self._sem_mudar)
        self.assertEqual(r.fim, "aprovacao")
        self.assertIn("mudar_algo", r.aprovacao.titulo)

    def test_liberada_sem_cartao(self):
        r = criar_sessao(_params("mcp_liberada", liberadas=("ler_algo",))).enviar("x", self._sem_mudar)
        self.assertEqual(r.fim, "completo")
        self.assertTrue(any("ler_algo" in (p.get("titulo") or "") for p in r.passos))

    def test_mcp_falhou_aviso(self):
        r = criar_sessao(_params("mcp_falhou", mcp={"clippit": {"command": "x", "args": []}})).enviar("x", self._sem_mudar)
        self.assertEqual(r.fim, "completo")
        self.assertTrue(any("Clippit" in (p.get("titulo") or "") for p in r.passos))


if __name__ == "__main__":
    unittest.main()