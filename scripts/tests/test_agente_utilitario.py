"""Motor utilitário do Codex."""

from __future__ import annotations

import json
import os
import tempfile
import unittest

from clippit_ia.agente.utilitario import MotorUtilitario, fechar_global, motor_global
from tests.test_agente_util import params_codex_cenario


class MotorUtilitarioTest(unittest.TestCase):
    def setUp(self):
        fechar_global()

    def tearDown(self):
        fechar_global()

    def test_dois_pedidos_um_spawn(self):
        with tempfile.NamedTemporaryFile("w+", delete=False) as tmp:
            caminho = tmp.name
        try:
            motor = MotorUtilitario(ocioso=600)
            p = params_codex_cenario("simple", out_path=caminho, somente_texto=True)
            r1 = motor.completar(p, "um")
            r2 = motor.completar(p, "dois")
            self.assertIn("Olá", r1.texto)
            self.assertIn("Olá", r2.texto)
            with open(caminho, encoding="utf-8") as f:
                spawns = [json.loads(ln) for ln in f if "spawn" in ln]
            self.assertEqual(len(spawns), 1)
            motor.fechar()
        finally:
            os.unlink(caminho)
            os.unlink(caminho + ".ambiente")

    def test_motor_global_idempotente(self):
        m1 = motor_global()
        m2 = motor_global()
        self.assertIs(m1, m2)
        fechar_global()
        fechar_global()


if __name__ == "__main__":
    unittest.main()