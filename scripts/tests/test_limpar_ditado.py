#!/usr/bin/env -S python3 -I
"""CLI --limpar-ditado: com IA desligada devolve o texto sem alterar."""

import os
import subprocess
import tempfile
import unittest

SCRIPTS = os.path.join(os.path.dirname(__file__), "..")
CORRETOR = os.path.join(SCRIPTS, "clippit-correct")


class LimparDitadoCliTests(unittest.TestCase):
    def test_passthrough_sem_ia(self):
        with tempfile.TemporaryDirectory() as tmp:
            cfg = os.path.join(tmp, "config", "clippit")
            os.makedirs(cfg, exist_ok=True)
            with open(os.path.join(cfg, "corretor.conf"), "w", encoding="utf-8") as f:
                f.write("ia = false\nia_chat = false\nia_acoes = false\n")
            env = os.environ.copy()
            env["HOME"] = tmp
            env["XDG_CONFIG_HOME"] = os.path.join(tmp, "config")
            env["XDG_DATA_HOME"] = os.path.join(tmp, "data")
            env["XDG_RUNTIME_DIR"] = os.path.join(tmp, "runtime")
            os.makedirs(env["XDG_RUNTIME_DIR"], mode=0o700)
            texto = "oi tipo assim né"
            out = subprocess.run(
                [CORRETOR, "--limpar-ditado"],
                input=texto,
                text=True,
                capture_output=True,
                env=env,
                timeout=30,
                check=False,
            )
            self.assertEqual(out.returncode, 0, msg=out.stderr)
            self.assertEqual(out.stdout, texto)


if __name__ == "__main__":
    unittest.main()