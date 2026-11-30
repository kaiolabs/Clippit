"""Ganchos de auditoria em clippit-correct (sem modelo)."""

import json
import os
import tempfile
import unittest

from tests.test_correct_status import carregar_correct


class GanchosAuditoriaTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.correct = carregar_correct()

    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="c3-hook-")
        self.conf = os.path.join(self.tmp, "config", "clippit")
        os.makedirs(self.conf, exist_ok=True)
        os.environ["CLIPPIT_DATA_DIR"] = self.tmp
        os.environ["XDG_CONFIG_HOME"] = os.path.join(self.tmp, "config")
        os.environ["HOME"] = self.tmp
        self.correct.DATA = self.tmp
        self.correct.NOTAS = os.path.join(self.tmp, "notas.json")
        with open(os.path.join(self.conf, "corretor.conf"), "w", encoding="utf-8") as f:
            f.write("atividade_registro = true\n")
        self.correct.ia_auditoria._CFG_CACHE.clear()
        self.correct.PENDING.clear()
        self.correct.CONFIRMED.clear()
        self.correct.OUTPUTS.clear()

    def tearDown(self):
        os.environ.pop("CLIPPIT_DATA_DIR", None)
        os.environ.pop("XDG_CONFIG_HOME", None)
        os.environ.pop("HOME", None)

    def test_organizar_pendente_com_pares(self):
        base = os.path.join(self.tmp, "arq")
        a = os.path.join(base, "x.txt")
        os.makedirs(base, exist_ok=True)
        with open(a, "w", encoding="utf-8") as f:
            f.write("1")
        dest = os.path.join(base, "pasta", "x.txt")
        r = self.correct.tool_organizar_arquivos({
            "operacoes": [{"acao": "mover", "de": a, "para": dest}],
        })
        self.assertEqual(r, "AGUARDANDO_CONFIRMACAO")
        self.assertEqual(len(self.correct.PENDING), 1)
        cmd = self.correct.PENDING[0]
        self.assertIn(self.correct.ia_auditoria.AUDIT_TAG, cmd)

    def test_nota_registra(self):
        r = self.correct._invocar_ferramenta(
            "notas", self.correct.tool_notas, {"acao": "criar", "texto": "lista de mercado"},
        )
        self.assertIn("Anotado", r)
        itens = self.correct.ia_auditoria.listar(dados_dir=self.tmp)
        self.assertTrue(any("lista" in (i.get("resumo") or "").lower() for i in itens))


if __name__ == "__main__":
    unittest.main()