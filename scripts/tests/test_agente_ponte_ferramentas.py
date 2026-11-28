"""Ponte POST /tool e `confirmado` no modo agente."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import threading
import time
import unittest

from tests.test_agente_servidor import AgenteServidorBase


class PonteConfirmadoTest(AgenteServidorBase):
    cenario = "lento"

    def test_confirmado_rodar_entrega_ao_agente(self):
        conv = "conv-conf-1"
        hist = [{"role": "user", "content": "organize"}, {"role": "assistant", "content": "confirme"}]
        comando = "echo confirmado-teste"
        r = self.post({
            "pergunta": "continue",
            "historico": hist,
            "conversa": conv,
            "confirmado": comando,
        })
        self.assertTrue(r.get("saidas"), "a saída do comando deveria aparecer")
        self.assertTrue(any(comando in p for p in r.get("passos") or []))
        logs = self.ler_log_fake()
        turnos = [x.get("turn_start") for x in logs if "turn_start" in x]
        self.assertTrue(turnos, "faltou turno no fake")
        texto = turnos[-1].get("input", [{}])[0].get("text", "")
        self.assertIn("confirmou na tela", texto)
        self.assertIn(comando, texto)


class ProvedorContaTest(AgenteServidorBase):
    def test_provedor_conta_json_sem_email_completo(self):
        env = dict(self.env)
        env["CLIPPIT_FAKE_CENARIO"] = "conta_ok"
        proc = subprocess.run(
            [sys.executable, "-I", self.script, "--provedor-conta", "cli-codex"],
            env=env, capture_output=True, text=True, timeout=60,
        )
        self.assertEqual(proc.returncode, 0)
        dados = json.loads(proc.stdout)
        self.assertIn("limites", dados)
        self.assertIn("***", dados.get("conta") or "")
        conta = dados.get("conta") or ""
        self.assertTrue(conta.startswith("t***") or "***" in conta, conta)


class McpNoTurnoCodexTest(AgenteServidorBase):
    def test_mcp_sem_token_no_argv(self):
        r = self.post({"pergunta": "oi", "historico": []})
        self.assertIn("mundo", r["resposta"].lower())
        logs = self.ler_log_fake()
        ts = next(x["thread_start"] for x in logs if "thread_start" in x)
        cfg_thread = ts.get("config") or {}
        mcp = (cfg_thread.get("mcp_servers") or {}).get("clippit") or {}
        args = mcp.get("args") or []
        env = mcp.get("env") or {}
        self.assertIn("--mcp", args)
        argv = " ".join(str(a) for a in args).lower()
        self.assertNotIn("token", argv)
        self.assertIn("CLIPPIT_TOKEN_FILE", env)
        self.assertNotIn("CLIPPIT_TOKEN", env)


if __name__ == "__main__":
    unittest.main()