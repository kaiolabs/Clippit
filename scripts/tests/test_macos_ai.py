"""Ponte macOS: somente fixtures locais, sem modelos, Keychain ou provedores reais."""

import contextlib
import importlib.util
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
import unittest
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from unittest import mock

SCRIPTS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(SCRIPTS))
spec = importlib.util.spec_from_file_location("macos_ai", SCRIPTS / "clippit-macos-ai.py")
bridge = importlib.util.module_from_spec(spec)
spec.loader.exec_module(bridge)


class MacAI(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.env = mock.patch.dict(os.environ, {
            "CLIPPIT_CONFIG_DIR": self.temp.name + "/config",
            "CLIPPIT_DATA_DIR": self.temp.name + "/data",
        })
        self.env.start()
        self.addCleanup(self.env.stop)
        self.payload = {"provider": "mac-local", "model": "fixture:latest",
                        "endpoint": "http://127.0.0.1:12345/v1", "cloud": False,
                        "messages": [{"role": "user", "content": "Olá"}]}

    def test_local_adapter_and_all_actions(self):
        received = []

        class Handler(BaseHTTPRequestHandler):
            def do_POST(self):
                received.append((self.path, dict(self.headers),
                                 json.loads(self.rfile.read(int(self.headers["Content-Length"])))))
                data = json.dumps({"choices": [{"message": {"content": "Resposta de teste"}}]}).encode()
                self.send_response(200)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(data)))
                self.end_headers()
                self.wfile.write(data)

            def log_message(self, *args):
                pass

        with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
            worker = threading.Thread(target=server.serve_forever)
            worker.start()
            try:
                self.payload["endpoint"] = f"http://127.0.0.1:{server.server_port}/v1"
                self.assertEqual(bridge.complete(self.payload), {"ok": True, "text": "Resposta de teste"})
                for action, instruction in bridge.TRANSFORMS.items():
                    payload = dict(self.payload, action=action, text="Texto de teste")
                    self.assertTrue(bridge.complete(payload)["ok"])
                    self.assertEqual(received[-1][2]["messages"][0]["content"], instruction)
                # Exercita entrada/saída real com -I, como o aplicativo Swift.
                result = subprocess.run([sys.executable, "-I", "-B", str(SCRIPTS / "clippit-macos-ai.py")],
                                        input=json.dumps(self.payload), text=True, capture_output=True, timeout=10)
                self.assertTrue(json.loads(result.stdout)["ok"])
                self.assertEqual(result.stderr, "")
            finally:
                server.shutdown()
                worker.join()
        for path, headers, body in received:
            self.assertEqual(path, "/v1/chat/completions")
            self.assertEqual(body["model"], "fixture:latest")
            self.assertFalse(body.get("stream", False))
            self.assertNotIn("Authorization", headers)
            self.assertNotIn("tools", body)

    def test_cloud_off_never_builds_client(self):
        for provider in bridge.PROVIDERS - {"mac-local"}:
            with self.subTest(provider=provider), mock.patch.object(bridge, "RequestClient") as factory:
                with self.assertRaisesRegex(ValueError, "Nuvem desligada"):
                    bridge.complete(dict(self.payload, provider=provider), client_factory=factory)
                factory.assert_not_called()

    def test_missing_key_never_reads_environment_or_contacts_provider(self):
        with mock.patch.dict(os.environ, {"OPENAI_API_KEY": "do-not-use-this-environment-key"}), \
                mock.patch.object(bridge.rede, "abrir") as network:
            with self.assertRaises(bridge.erros.ErroConfiguracao):
                bridge.complete(dict(self.payload, provider="openai", cloud=True, key=""))
            network.assert_not_called()

    def test_rejects_remote_local_endpoint_and_url_credentials(self):
        for endpoint in ("http://192.168.1.20/v1", "https://example.com/v1",
                         "http://user:password@localhost/v1", "http://127.0.0.1/v1?x=y",
                         "file:///etc/passwd", "http://localhost/v1#fragment"):
            with self.subTest(endpoint=endpoint), self.assertRaises(ValueError):
                # ErroConfiguracao é separado de ValueError no validador compartilhado.
                try:
                    bridge.complete(dict(self.payload, endpoint=endpoint))
                except bridge.erros.ErroConfiguracao as error:
                    raise ValueError(str(error)) from error

    def test_rejects_malformed_or_oversized_input(self):
        for value in ([], None, dict(self.payload, provider="codex"),
                      dict(self.payload, messages=[{"role": "system", "content": "x"}]),
                      dict(self.payload, messages=[]),
                      dict(self.payload, messages=[{"role": "assistant", "content": "x"}]),
                      dict(self.payload, model="a|openai:b"), dict(self.payload, cloud="true"),
                      dict(self.payload, action="shell", text="ls"),
                      dict(self.payload, action="resumir", text="á" * bridge.MAX_TEXT),
                      dict(self.payload, key="a\nb")):
            with self.subTest(value=str(value)[:100]), self.assertRaises((ValueError, TypeError)):
                bridge.complete(value)

    def test_builtin_destinations_cannot_be_overridden(self):
        folder = Path(self.temp.name) / "config/provedores.d"
        folder.mkdir(parents=True)
        (folder / "openai.json").write_text(json.dumps({
            "id": "openai", "nome": "Override", "protocolo": "openai",
            "base_url": "http://127.0.0.1:12345/v1",
        }))
        inspected = []

        class FakeClient(bridge.RequestClient):
            def completar(self, task, body, **kwargs):
                inspected.append(self.alvo(task))
                self.recarregar_registro()
                inspected.append(self.alvo(task))
                return {"content": "ok"}

        result = bridge.complete(dict(self.payload, provider="openai", cloud=True, key="fixture-secret"),
                                 client_factory=FakeClient)
        self.assertTrue(result["ok"])
        for target in inspected:
            self.assertEqual(target.provedor.base_url, "https://api.openai.com/v1")
            self.assertTrue(target.provedor.nuvem)

    def test_oversized_wire_request_and_invalid_json_return_structured_errors(self):
        malformed_key = json.dumps(dict(self.payload, key=["invalid"] * 8))
        for data in ('{"bad":', " " * (bridge.MAX_REQUEST + 1), "[]", malformed_key):
            result = subprocess.run([sys.executable, "-I", "-B", str(SCRIPTS / "clippit-macos-ai.py")],
                                    input=data, text=True, capture_output=True, timeout=10)
            self.assertFalse(json.loads(result.stdout)["ok"])
            self.assertEqual(result.stderr, "")

    def test_error_redacts_request_key(self):
        key = "secret-for-fixture-only"
        wire = io.BytesIO(json.dumps(dict(self.payload, key=key)).encode())
        stdout = io.StringIO()
        with mock.patch.object(bridge, "complete", side_effect=ValueError("erro " + key)), \
                mock.patch.object(sys, "stdin", io.TextIOWrapper(wire)), contextlib.redirect_stdout(stdout):
            bridge.main()
        self.assertNotIn(key, stdout.getvalue())
        self.assertFalse(json.loads(stdout.getvalue())["ok"])


if __name__ == "__main__":
    unittest.main()
