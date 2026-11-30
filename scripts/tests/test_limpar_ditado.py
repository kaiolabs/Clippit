#!/usr/bin/env -S python3 -I
"""CLI --limpar-ditado: com IA desligada devolve o texto sem alterar."""

import os
import subprocess
import tempfile
import unittest
from unittest import mock

from tests.test_correct_status import carregar_correct

SCRIPTS = os.path.join(os.path.dirname(__file__), "..")
CORRETOR = os.path.join(SCRIPTS, "clippit-correct")


class LimparDitadoCliTests(unittest.TestCase):
    def test_sem_ia_nem_chega_a_chamar_o_modelo(self):
        # Se o desvio "IA desligada" sumisse e o modelo falhasse, o `except` devolveria o texto original e o teste de
        # passagem continuaria verde. Aqui o modelo é uma armadilha: chamar `chat_stream` falha o teste.
        correct = carregar_correct()
        texto = "oi tipo assim né"
        with mock.patch.object(correct, "load_config", return_value={"ia": "false"}), \
                mock.patch.object(correct, "chat_stream",
                                  side_effect=AssertionError("o modelo não pode ser chamado")) as chat:
            self.assertEqual(correct.limpar_ditado_texto(texto), texto)
        chat.assert_not_called()

    def test_com_ia_ligada_o_modelo_e_usado(self):
        # O contrário, para a armadilha acima valer: com a IA ligada o texto passa pelo modelo.
        correct = carregar_correct()
        with mock.patch.object(correct, "load_config", return_value={}), \
                mock.patch.object(correct.IA, "preparar"), \
                mock.patch.object(correct, "chat_stream", return_value={"content": "Oi, assim, né."}) as chat:
            self.assertEqual(correct.limpar_ditado_texto("oi tipo assim né"), "Oi, assim, né.")
        chat.assert_called_once()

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