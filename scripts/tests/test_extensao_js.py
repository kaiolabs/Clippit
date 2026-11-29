"""O trecho da extensão do GNOME que descobre quem responde a IA (core.js) é JavaScript: o teste de verdade roda no
node (scripts/test-ia-rotulo.mjs). Aqui só se chama esse script, para ele entrar na mesma bateria dos testes
Python (no CI e na máquina de quem desenvolve), sem depender de um passo à parte."""

import os
import shutil
import subprocess
import unittest

SCRIPTS = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


class RotulosDaExtensaoTest(unittest.TestCase):
    @unittest.skipUnless(shutil.which("node"), "sem node não dá para testar o JavaScript da extensão")
    def test_trecho_dos_rotulos_no_node(self):
        r = subprocess.run(["node", os.path.join(SCRIPTS, "test-ia-rotulo.mjs")], capture_output=True, text=True,
                           timeout=60)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("ok", r.stdout)


class AprovacaoDaExtensaoTest(unittest.TestCase):
    @unittest.skipUnless(shutil.which("node"), "sem node não dá para testar o JavaScript da extensão")
    def test_trecho_da_aprovacao_no_node(self):
        r = subprocess.run(["node", os.path.join(SCRIPTS, "test-aprovacao.mjs")], capture_output=True, text=True,
                           timeout=60)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("ok", r.stdout)


if __name__ == "__main__":
    unittest.main()
