#!/usr/bin/env -S python3 -I
"""Testes do servidor MCP externo (scripts/clippit-mcp)."""

import json
import os
import sqlite3
import stat
import subprocess
import sys
import tempfile
import textwrap
import io
import unittest
from datetime import datetime, timedelta, timezone
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parents[1]
MCP = ROOT / "clippit-mcp"
BUSCA = ROOT / "clippit-busca"


def schema_novo(db_path):
    con = sqlite3.connect(db_path)
    con.executescript(
        """
        CREATE TABLE clipboard_history (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            content_type TEXT NOT NULL,
            content_text TEXT,
            image_path TEXT,
            ocr_text TEXT,
            timestamp TEXT NOT NULL
        );
        """
    )
    con.close()


def mcp_env(tmp, cfg_lines, correct_stub: Path | None = None):
    config_dir = os.path.join(tmp, "config", "clippit")
    os.makedirs(config_dir, mode=0o700)
    conf = os.path.join(config_dir, "corretor.conf")
    with open(conf, "w", encoding="utf-8") as f:
        f.write("\n".join(cfg_lines) + "\n")
    data = os.path.join(tmp, "data")
    os.makedirs(data, exist_ok=True)
    env = {
        "XDG_CONFIG_HOME": os.path.join(tmp, "config"),
        "XDG_DATA_HOME": os.path.join(tmp, "xdg-data"),
        "CLIPPIT_DATA_DIR": data,
        "CLIPPIT_BUSCA_CMD": str(BUSCA),
        "CLIPPIT_IA_DIR": str(ROOT),
        # Sem stub, o corretor é um comando que só falha: o teste nunca chega ao clippit-correct instalado
        # nem a um servidor de IA de verdade.
        "CLIPPIT_CORRECT_CMD": str(correct_stub) if correct_stub else "/bin/false",
        # `~` do filho é a pasta temporária: `~/.local/bin/clippit-*` do usuário não é encontrado.
        "HOME": tmp,
    }
    return env, data


def ambiente_do_filho(env):
    """Ambiente do processo MCP: só o necessário para rodar mais o que o teste definiu.

    Nada do ambiente de quem roda os testes (HOME, XDG_*, CLIPPIT_*) vaza para o filho.
    """
    return {"PATH": os.environ.get("PATH", "/usr/bin:/bin"), "LANG": "C.UTF-8", **env}


class McpSession:
    def __init__(self, env):
        self._seq = 0
        self._fechada = False
        self.proc = subprocess.Popen(
            [sys.executable, str(MCP)],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            env=ambiente_do_filho(env),
        )
        self._init()

    def _init(self):
        self.call("initialize", {"protocolVersion": "2024-11-05", "capabilities": {}})

    def call(self, method, params=None):
        self._seq += 1
        msg = {"jsonrpc": "2.0", "id": self._seq, "method": method, "params": params or {}}
        assert self.proc.stdin is not None
        assert self.proc.stdout is not None
        self.proc.stdin.write(json.dumps(msg) + "\n")
        self.proc.stdin.flush()
        line = self.proc.stdout.readline()
        if not line:
            raise RuntimeError("MCP encerrou stdout")
        return json.loads(line)

    def tool(self, name, arguments=None):
        return self.call("tools/call", {"name": name, "arguments": arguments or {}})

    def close(self):
        if self._fechada:
            return
        self._fechada = True
        try:
            if self.proc.stdin:
                self.proc.stdin.close()
            self.proc.terminate()
            self.proc.wait(timeout=3)
        except subprocess.TimeoutExpired:
            self.proc.kill()
            self.proc.wait(timeout=3)
        if self.proc.stderr:
            self.proc.stderr.close()
        if self.proc.stdout:
            self.proc.stdout.close()


def secret_like_line():
    return "api" + "_" + "key" + "=" + "x" * 24


class TestMcpExterno(unittest.TestCase):
    @staticmethod
    def _matar(proc):
        if proc.poll() is None:
            proc.kill()
            proc.wait(timeout=3)

    def sessao(self, env):
        """Abre o servidor e garante que ele fecha mesmo se uma asserção falhar no meio."""
        s = McpSession(env)
        self.addCleanup(s.close)
        return s

    def test_handshake_e_lista_vazia_desligado(self):
        with tempfile.TemporaryDirectory() as tmp:
            env, _ = mcp_env(tmp, ["mcp_externo = false"])
            s = self.sessao(env)
            resp = s.call("tools/list")
            self.assertEqual(resp["result"]["tools"], [])
            s.close()

    def test_quatro_ferramentas_ligado(self):
        with tempfile.TemporaryDirectory() as tmp:
            env, _ = mcp_env(
                tmp,
                [
                    "mcp_externo = true",
                    "mcp_externo_historico = true",
                    "mcp_externo_documentos = true",
                    "docs_ativo = true",
                ],
            )
            s = self.sessao(env)
            tools = s.call("tools/list")["result"]["tools"]
            self.assertEqual(len(tools), 4)
            names = {t["name"] for t in tools}
            self.assertEqual(
                names,
                {"historico_buscar", "historico_item", "documentos_buscar", "clippit_status"},
            )
            s.close()

    def test_call_recusado_desligado(self):
        with tempfile.TemporaryDirectory() as tmp:
            env, _ = mcp_env(tmp, ["mcp_externo = false"])
            s = self.sessao(env)
            r = s.tool("historico_buscar", {"consulta": "foo"})
            self.assertTrue(r["result"]["isError"])
            self.assertIn("Agentes externos", r["result"]["content"][0]["text"])
            s.close()

    def test_busca_historico_e_redacao(self):
        with tempfile.TemporaryDirectory() as tmp:
            stub = Path(tmp) / "correct-stub.py"
            stub.write_text(
                textwrap.dedent(
                    """\
                    #!/usr/bin/env python3
                    import json, sys
                    if '--semantica-historico' in sys.argv:
                        json.loads(sys.stdin.read() or '{}')
                        print(json.dumps({"pronto": True, "itens": []}))
                    elif '--documentos-status' in sys.argv:
                        print(json.dumps({"arquivos": 0, "trechos": 0}))
                    elif '--documentos-buscar' in sys.argv:
                        print(json.dumps({"itens": []}))
                    """
                ),
                encoding="utf-8",
            )
            stub.chmod(stat.S_IRWXU)
            env, data = mcp_env(
                tmp,
                ["mcp_externo = true", "ia = false", "historico_semantico = true"],
                stub,
            )
            db = os.path.join(data, "history.db")
            schema_novo(db)
            now = datetime.now(timezone.utc).isoformat()
            seg = secret_like_line()
            with sqlite3.connect(db) as c:
                c.execute(
                    "INSERT INTO clipboard_history (content_type, content_text, timestamp) VALUES (?,?,?)",
                    ("text", "nota sobre gatos", now),
                )
                c.execute(
                    "INSERT INTO clipboard_history (content_type, content_text, timestamp) VALUES (?,?,?)",
                    ("text", f"normal\\n{seg}", now),
                )
            s = self.sessao(env)
            r = s.tool("historico_buscar", {"consulta": "gatos", "limite": 5})
            self.assertFalse(r["result"]["isError"])
            payload = json.loads(r["result"]["content"][0]["text"])
            self.assertEqual(len(payload["itens"]), 1)
            self.assertIn("gatos", payload["itens"][0]["texto"])
            r2 = s.tool("historico_buscar", {"consulta": "normal", "limite": 5})
            p2 = json.loads(r2["result"]["content"][0]["text"])
            self.assertIn("omitido", p2["itens"][0]["texto"])
            s.close()

    def test_fixado_segredo_omitido(self):
        with tempfile.TemporaryDirectory() as tmp:
            stub = Path(tmp) / "stub.py"
            stub.write_text("#!/usr/bin/env python3\n", encoding="utf-8")
            stub.chmod(stat.S_IRWXU)
            env, data = mcp_env(tmp, ["mcp_externo = true"], stub)
            db = os.path.join(data, "history.db")
            schema_novo(db)
            fixados = os.path.join(data, "fixados.json")
            seg = secret_like_line()
            with open(fixados, "w", encoding="utf-8") as f:
                json.dump(
                    [
                        {
                            "id": "p99",
                            "texto": seg,
                            "tipo": "text",
                            "quando": datetime.now(timezone.utc).isoformat(),
                        }
                    ],
                    f,
                )
            s = self.sessao(env)
            r = s.tool("historico_buscar", {"consulta": "api", "limite": 10})
            payload = json.loads(r["result"]["content"][0]["text"])
            self.assertEqual(payload["itens"], [])
            s.close()

    def test_argumentos_invalidos(self):
        with tempfile.TemporaryDirectory() as tmp:
            env, _ = mcp_env(tmp, ["mcp_externo = true"])
            s = self.sessao(env)
            r = s.tool("historico_buscar", {})
            self.assertTrue(r["result"]["isError"])
            r2 = s.tool("historico_item", {"id": "nao-int"})
            self.assertTrue(r2["result"]["isError"])
            s.close()

    def test_json_invalido_ignorado(self):
        with tempfile.TemporaryDirectory() as tmp:
            env, _ = mcp_env(tmp, ["mcp_externo = true"])
            proc = subprocess.Popen(
                [sys.executable, str(MCP)],
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                text=True,
                env=ambiente_do_filho(env),
            )
            self.addCleanup(self._matar, proc)
            assert proc.stdin and proc.stdout
            proc.stdin.write("lixo\n")
            proc.stdin.write("{\n")
            proc.stdin.write(
                json.dumps(
                    {
                        "jsonrpc": "2.0",
                        "id": 1,
                        "method": "initialize",
                        "params": {"protocolVersion": "2024-11-05"},
                    }
                )
                + "\n"
            )
            proc.stdin.flush()
            line = proc.stdout.readline()
            self.assertIn("result", json.loads(line))
            proc.stdin.close()
            proc.terminate()
            proc.wait(timeout=3)
            proc.stdout.close()

    def test_metodo_desconhecido(self):
        with tempfile.TemporaryDirectory() as tmp:
            env, _ = mcp_env(tmp, ["mcp_externo = true"])
            s = self.sessao(env)
            s._seq += 1
            msg = {"jsonrpc": "2.0", "id": s._seq, "method": "foo/bar", "params": {}}
            assert s.proc.stdin
            s.proc.stdin.write(json.dumps(msg) + "\n")
            s.proc.stdin.flush()
            assert s.proc.stdout
            resp = json.loads(s.proc.stdout.readline())
            self.assertEqual(resp["error"]["code"], -32601)
            s.close()

    def test_mensagens_estranhas_nao_derrubam_o_servidor(self):
        with tempfile.TemporaryDirectory() as tmp:
            env, _ = mcp_env(tmp, ["mcp_externo = true"])
            s = self.sessao(env)
            assert s.proc.stdin and s.proc.stdout
            for linha in [
                "[1, 2, 3]",
                "42",
                '"texto"',
                "null",
                json.dumps({"jsonrpc": "2.0", "id": 77, "result": {}}),  # resposta do cliente: não se responde
                json.dumps({"jsonrpc": "2.0", "method": 5}),  # sem id: nada a responder
            ]:
                s.proc.stdin.write(linha + "\n")
            s.proc.stdin.write(json.dumps({"jsonrpc": "2.0", "id": 5, "method": 5}) + "\n")
            s.proc.stdin.flush()
            resp = json.loads(s.proc.stdout.readline())
            self.assertEqual(resp["id"], 5)
            self.assertEqual(resp["error"]["code"], -32600)
            # o servidor continua vivo e responde normalmente
            self.assertEqual(s.call("ping")["result"], {})
            # "arguments" que não é objeto também não derruba
            r = s.call("tools/call", {"name": "historico_buscar", "arguments": [1, 2]})
            self.assertTrue(r["result"]["isError"])

    def test_erro_dentro_da_ferramenta_vira_iserror(self):
        import clippit_ia.mcp_externo as me

        saidas = []
        msg = {"jsonrpc": "2.0", "id": 1, "method": "tools/call",
               "params": {"name": "historico_buscar", "arguments": {}}}
        with mock.patch.object(me, "_chamar_ferramenta", side_effect=RuntimeError("detalhe interno")), \
                mock.patch.object(me, "_escrever_saida", side_effect=saidas.append):
            me._tratar(msg)
        self.assertEqual(len(saidas), 1)
        self.assertTrue(saidas[0]["result"]["isError"])
        # o agente não precisa ver o que deu errado por dentro
        self.assertNotIn("detalhe interno", saidas[0]["result"]["content"][0]["text"])

    def test_servir_responde_erro_interno_e_continua(self):
        import clippit_ia.mcp_externo as me

        linhas = "\n".join([
            json.dumps({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
            json.dumps({"jsonrpc": "2.0", "id": 2, "method": "ping"}),
        ]) + "\n"
        saidas = []
        with mock.patch.object(me, "ferramentas_visiveis", side_effect=ValueError("x")), \
                mock.patch.object(me, "_escrever_saida", side_effect=saidas.append), \
                mock.patch("sys.stdin", io.StringIO(linhas)):
            me.servir()
        self.assertEqual(saidas[0]["error"]["code"], -32603)
        self.assertEqual(saidas[1]["result"], {})

    def test_consulta_que_parece_opcao_e_so_texto(self):
        with tempfile.TemporaryDirectory() as tmp:
            env, data = mcp_env(tmp, ["mcp_externo = true", "ia = false"])
            db = os.path.join(data, "history.db")
            schema_novo(db)
            agora = datetime.now(timezone.utc)
            # O item mais recente também tem "--", mas NÃO tem "--limite=1": se a consulta virasse opção,
            # a busca sobraria só com "--" e devolveria este item no lugar do certo.
            itens_db = [
                ("rode com --limite=1 para ver", agora - timedelta(hours=2)),
                ("uso: foo --bar", agora),
                ("ainda outra coisa", agora - timedelta(hours=1)),
            ]
            with sqlite3.connect(db) as c:
                for texto, quando in itens_db:
                    c.execute(
                        "INSERT INTO clipboard_history (content_type, content_text, timestamp) VALUES (?,?,?)",
                        ("text", texto, quando.isoformat()),
                    )
            s = self.sessao(env)
            r = s.tool("historico_buscar", {"consulta": "--limite=1", "limite": 5})
            self.assertFalse(r["result"]["isError"])
            itens = json.loads(r["result"]["content"][0]["text"])["itens"]
            self.assertEqual(len(itens), 1)
            self.assertIn("--limite=1", itens[0]["texto"])

    def test_testar_flag(self):
        with tempfile.TemporaryDirectory() as tmp:
            env, _ = mcp_env(tmp, ["mcp_externo = true"])
            r = subprocess.run(
                [sys.executable, str(MCP), "--testar"],
                env=ambiente_do_filho(env),
                capture_output=True,
                text=True,
                timeout=30,
            )
            self.assertIn("ligado", r.stdout)
            self.assertEqual(r.returncode, 0)

    def test_semantica_via_stub(self):
        with tempfile.TemporaryDirectory() as tmp:
            stub = Path(tmp) / "correct.py"
            stub.write_text(
                textwrap.dedent(
                    """\
                    #!/usr/bin/env python3
                    import json, sys
                    if '--semantica-historico' in sys.argv:
                        d = json.loads(sys.stdin.read() or '{}')
                        print(json.dumps({"pronto": True, "itens": [{"id": 1, "score": 0.9}]}))
                    elif '--documentos-status' in sys.argv:
                        print("{}")
                    """
                ),
                encoding="utf-8",
            )
            stub.chmod(stat.S_IRWXU)
            env, data = mcp_env(
                tmp,
                ["mcp_externo = true", "ia = true", "historico_semantico = true"],
                stub,
            )
            db = os.path.join(data, "history.db")
            schema_novo(db)
            now = datetime.now(timezone.utc).isoformat()
            with sqlite3.connect(db) as c:
                c.execute(
                    "INSERT INTO clipboard_history (id, content_type, content_text, timestamp) VALUES (1, 'text', ?, ?)",
                    ("alpha beta", now),
                )
            s = self.sessao(env)
            r = s.tool("historico_buscar", {"consulta": "xyz", "significado": True, "limite": 5})
            payload = json.loads(r["result"]["content"][0]["text"])
            self.assertTrue(any(i.get("por_significado") for i in payload["itens"]))
            s.close()

    def test_mutation_guard_ferramentas_visiveis(self):
        """Sem mcp_externo a lista in-process deve ficar vazia."""
        import clippit_ia.mcp_externo as me

        cfg = {"mcp_externo": "false"}
        self.assertEqual(me.ferramentas_visiveis(cfg), [])

    def test_sanitizar_linhas_tira_a_linha_que_parece_segredo(self):
        import clippit_ia.mcp_externo as me

        seg = secret_like_line()
        texto, n = me._sanitizar_linhas("ok\n" + seg)
        self.assertGreater(n, 0)
        self.assertNotIn(seg, texto)
        self.assertIn("ok", texto)

    def test_sanitizar_linhas_tira_o_bloco_inteiro_da_chave_privada(self):
        # O miolo em base64 não parece segredo linha a linha: se só as pontas saíssem, a chave vazava.
        import clippit_ia.mcp_externo as me

        import base64

        miolo1 = base64.b64encode(b"primeira-linha-do-miolo-" * 2).decode()
        miolo2 = base64.b64encode(b"segunda-linha-do-miolo--" * 2).decode()
        pem = "-----BEGIN " + "OPENSSH PRIVATE KEY-----\n" + miolo1 + "\n" + miolo2 + "\n-----END " + "OPENSSH PRIVATE KEY-----"
        texto, n = me._sanitizar_linhas("antes\n" + pem + "\ndepois")
        self.assertGreater(n, 0)
        for pedaco in (miolo1, miolo2, "PRIVATE KEY"):
            self.assertNotIn(pedaco, texto)
        self.assertIn("antes", texto)
        self.assertIn("depois", texto)
        # Sem a linha de fim (texto cortado), tudo depois do BEGIN sai.
        cortado, n = me._sanitizar_linhas("antes\n-----BEGIN " + "RSA PRIVATE KEY-----\n" + miolo1 + "\n" + miolo2)
        self.assertGreater(n, 0)
        self.assertNotIn(miolo1, cortado)
        self.assertNotIn(miolo2, cortado)
        self.assertIn("antes", cortado)


if __name__ == "__main__":
    unittest.main()