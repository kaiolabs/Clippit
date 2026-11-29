"""Servidor MCP stdio (`clippit-correct --mcp`) contra o servidor de teste."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import threading
import time
import unittest
import urllib.request

from clippit_ia import ferramentas_clippit as fc
from tests.test_agente_servidor import AgenteServidorBase


def _rpc(proc, metodo, ident=1, params=None):
    linha = json.dumps({"jsonrpc": "2.0", "id": ident, "method": metodo, "params": params or {}})
    proc.stdin.write(linha.encode() + b"\n")
    proc.stdin.flush()
    saida = proc.stdout.readline()
    return json.loads(saida.decode())


class _SuporteMcp:
    def _token(self):
        caminho = os.path.join(self.env["XDG_RUNTIME_DIR"], "clippit-correct", "mcp-token")
        with open(caminho, encoding="utf-8") as f:
            return f.read().strip(), caminho

    def _subir_mcp(self, acesso="perguntar"):
        token, arquivo = self._token()
        env = dict(self.env)
        env.update({
            "CLIPPIT_PORT": str(self.pipe_port),
            "CLIPPIT_TOKEN_FILE": arquivo,
            "CLIPPIT_ACESSO": acesso,
        })
        proc = subprocess.Popen(
            [sys.executable, "-I", self.script, "--mcp"],
            env=env,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        )
        def _fechar():
            try:
                proc.stdin.close()
            except OSError:
                pass
            proc.terminate()
            try:
                proc.wait(timeout=3)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait(timeout=3)
            for stream in (proc.stdout, proc.stderr):
                if stream:
                    stream.close()

        self.addCleanup(_fechar)
        return proc, token


class McpStdioTest(_SuporteMcp, AgenteServidorBase):
    def test_initialize_rapido_e_tools_list(self):
        proc, _ = self._subir_mcp("perguntar")
        t0 = time.perf_counter()
        resp = _rpc(proc, "initialize", params={"protocolVersion": "2024-11-05"})
        dt = time.perf_counter() - t0
        # Sob carga do CI o subprocess pode passar de 0,3 s sem regressão real; 2 s ainda pega travamentos.
        self.assertLess(dt, 2.0, f"initialize levou {dt:.3f}s")
        self.assertEqual(resp["result"]["serverInfo"]["name"], "clippit")
        lista = _rpc(proc, "tools/list", ident=2)
        nomes = {t["name"] for t in lista["result"]["tools"]}
        self.assertEqual(nomes, set(fc.oferecidas("perguntar")))
        proc.stdin.close()
        proc.wait(timeout=5)
        proc_ler, _ = self._subir_mcp("leitura")
        lista_ler = _rpc(proc_ler, "tools/list", ident=1)
        nomes_ler = {t["name"] for t in lista_ler["result"]["tools"]}
        self.assertEqual(nomes_ler, set(fc.oferecidas("leitura")))


class McpDuranteTurnoTest(_SuporteMcp, AgenteServidorBase):
    cenario = "lento"

    @classmethod
    def configurar_estatico(cls, **extras):
        super().configurar_estatico(acesso_chat="leitura", **extras)

    def test_tools_call_durante_turno(self):
        proc, _ = self._subir_mcp("leitura")
        _rpc(proc, "initialize")
        erro = None
        pronto = threading.Event()

        def _pergunta():
            nonlocal erro
            try:
                self.post({"pergunta": "demora", "historico": []}, timeout=120)
            except Exception as e:
                erro = e

        t = threading.Thread(target=_pergunta, daemon=True)
        t.start()
        for _ in range(80):
            if os.path.exists(self.status_path):
                pronto.set()
                break
            time.sleep(0.05)
        self.assertTrue(pronto.wait(5), "o turno do agente não começou")
        chamada = _rpc(proc, "tools/call", ident=4, params={"name": "data_hora", "arguments": {}})
        texto = chamada["result"]["content"][0]["text"]
        self.assertFalse(chamada["result"].get("isError"))
        self.assertTrue(texto.strip())

        recusada = _rpc(proc, "tools/call", ident=5,
                        params={"name": "escrever_no_campo", "arguments": {"texto": "x"}})
        self.assertTrue(recusada["result"].get("isError"))
        texto_recusa = recusada["result"]["content"][0]["text"]
        self.assertTrue("Só ler" in texto_recusa or "não está disponível" in texto_recusa, texto_recusa)

        req = urllib.request.Request(
            f"http://127.0.0.1:{self.pipe_port}/tool",
            json.dumps({"ferramenta": "processos", "args": {}}).encode(),
            {"Content-Type": "application/json", "X-Clippit-Token": "errado"},
        )
        with self.assertRaises(urllib.error.HTTPError) as ctx:
            urllib.request.urlopen(req, timeout=5)
        self.assertEqual(ctx.exception.code, 403)

        t.join(timeout=120)
        self.assertIsNone(erro)


class McpForaDoTurnoTest(_SuporteMcp, AgenteServidorBase):
    def test_ponte_409_sem_turno(self):
        _, arquivo = self._token()
        with open(arquivo, encoding="utf-8") as f:
            token = f.read().strip()
        req = urllib.request.Request(
            f"http://127.0.0.1:{self.pipe_port}/tool",
            json.dumps({"ferramenta": "processos", "args": {}}).encode(),
            {"Content-Type": "application/json", "X-Clippit-Token": token},
        )
        with self.assertRaises(urllib.error.HTTPError) as ctx:
            urllib.request.urlopen(req, timeout=5)
        self.assertEqual(ctx.exception.code, 409)


if __name__ == "__main__":
    unittest.main()