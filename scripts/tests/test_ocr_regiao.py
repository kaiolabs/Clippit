#!/usr/bin/env python3
"""OCR por região: idiomas do Tesseract vindos do config.toml e o subcomando --ocr-texto."""

import os
import stat
import subprocess
import tempfile
import unittest
from unittest import mock

from tests.test_correct_status import SCRIPTS, carregar_correct

CORRETOR = os.path.join(SCRIPTS, "clippit-correct")


class IdiomasTesseractTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.correct = carregar_correct()

    def _com_config(self, conteudo):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        with open(os.path.join(tmp.name, "config.toml"), "w", encoding="utf-8") as f:
            f.write(conteudo)
        return mock.patch.object(self.correct, "CONFIG_DIR", tmp.name)

    def test_sem_config_usa_o_padrao(self):
        with tempfile.TemporaryDirectory() as vazio, mock.patch.object(self.correct, "CONFIG_DIR", vazio):
            self.assertEqual(self.correct.ocr_languages_from_config(), "por+eng")

    def test_le_os_idiomas_da_secao_ocr(self):
        with self._com_config('[geral]\nlanguages = "xx"\n[ocr]\nlanguages = "por+eng+spa"  # idiomas\n'):
            self.assertEqual(self.correct.ocr_languages_from_config(), "por+eng+spa")

    def test_valor_que_parece_opcao_cai_no_padrao(self):
        for ruim in ('"--oem 1"', '"-l"', '"por;eng"', '"por eng"', '"../x"', '""'):
            with self._com_config(f"[ocr]\nlanguages = {ruim}\n"):
                self.assertEqual(self.correct.ocr_languages_from_config(), "por+eng", ruim)


class OcrTextoCliTest(unittest.TestCase):
    def test_sem_tesseract_explica_o_que_instalar(self):
        with tempfile.TemporaryDirectory() as tmp:
            png = os.path.join(tmp, "x.png")
            with open(png, "wb") as f:
                f.write(b"\x89PNG\r\n\x1a\n")
            bin_vazio = os.path.join(tmp, "bin")
            os.makedirs(bin_vazio)
            env = {
                "PATH": bin_vazio,
                "HOME": tmp,
                "XDG_CONFIG_HOME": os.path.join(tmp, "config"),
                "XDG_DATA_HOME": os.path.join(tmp, "data"),
                "XDG_RUNTIME_DIR": os.path.join(tmp, "run"),
            }
            os.makedirs(env["XDG_RUNTIME_DIR"], mode=0o700)
            r = subprocess.run(
                [os.path.realpath(os.sys.executable), CORRETOR, "--ocr-texto", png],
                capture_output=True, text=True, env=env, timeout=30, check=False,
            )
            self.assertEqual(r.returncode, 2, r.stderr)
            self.assertIn("Tesseract", r.stderr)
            self.assertIn("tesseract-ocr", r.stderr)

    def test_com_tesseract_falso_devolve_so_o_texto(self):
        with tempfile.TemporaryDirectory() as tmp:
            png = os.path.join(tmp, "x.png")
            with open(png, "wb") as f:
                f.write(b"\x89PNG\r\n\x1a\n")
            bin_falso = os.path.join(tmp, "bin")
            os.makedirs(bin_falso)
            falso = os.path.join(bin_falso, "tesseract")
            with open(falso, "w", encoding="utf-8") as f:
                f.write('#!/bin/sh\nprintf "linha um\\nlinha dois\\n"\n')
            os.chmod(falso, os.stat(falso).st_mode | stat.S_IXUSR)
            env = {
                "PATH": bin_falso + os.pathsep + "/usr/bin:/bin",
                "HOME": tmp,
                "XDG_CONFIG_HOME": os.path.join(tmp, "config"),
                "XDG_DATA_HOME": os.path.join(tmp, "data"),
                "XDG_RUNTIME_DIR": os.path.join(tmp, "run"),
            }
            os.makedirs(env["XDG_RUNTIME_DIR"], mode=0o700)
            r = subprocess.run(
                [os.path.realpath(os.sys.executable), CORRETOR, "--ocr-texto", png],
                capture_output=True, text=True, env=env, timeout=30, check=False,
            )
            self.assertEqual(r.returncode, 0, r.stderr)
            self.assertEqual(r.stdout, "linha um\nlinha dois")


if __name__ == "__main__":
    unittest.main()
