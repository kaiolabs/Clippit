#!/usr/bin/env -S python3 -I
"""`clippit-busca atividade` e `limpar-atividade`: opções numéricas estragadas não apagam nada."""

import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
BUSCA = str(ROOT / "clippit-busca")
DIA_MS = 86_400_000


class AtividadeArgsTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="c3-ativ-")
        self.addCleanup(shutil.rmtree, self.tmp, ignore_errors=True)
        pasta = os.path.join(self.tmp, "atividade")
        os.makedirs(pasta, mode=0o700)
        self.registro = os.path.join(pasta, "registro.jsonl")
        agora = int(time.time() * 1000)
        entradas = [
            {"id": "novo", "ts_ms": agora, "resumo": "agora"},
            {"id": "medio", "ts_ms": agora - 10 * DIA_MS, "resumo": "10 dias"},
            {"id": "velho", "ts_ms": agora - 40 * DIA_MS, "resumo": "40 dias"},
        ]
        with open(self.registro, "w", encoding="utf-8") as f:
            for e in entradas:
                f.write(json.dumps(e) + "\n")
        # Ambiente fechado: o processo filho só enxerga a pasta temporária, nunca os dados reais.
        self.env = {
            "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
            "HOME": self.tmp,
            "LANG": "C.UTF-8",
            "CLIPPIT_DATA_DIR": self.tmp,
            "XDG_CONFIG_HOME": os.path.join(self.tmp, "config"),
            "XDG_DATA_HOME": os.path.join(self.tmp, "data"),
        }

    def rodar(self, *args):
        return subprocess.run(
            [sys.executable, "-I", BUSCA, *args],
            env=self.env,
            capture_output=True,
            text=True,
            timeout=30,
        )

    def ids_no_registro(self):
        with open(self.registro, encoding="utf-8") as f:
            return [json.loads(linha)["id"] for linha in f if linha.strip()]

    def test_limpar_sem_dias_apaga_tudo_como_documentado(self):
        r = self.rodar("limpar-atividade")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(json.loads(r.stdout), {"ok": True, "removidos": 3})
        self.assertEqual(self.ids_no_registro(), [])

    def test_limpar_com_dias_so_remove_o_que_passou_do_prazo(self):
        r = self.rodar("limpar-atividade", "--dias", "30")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(json.loads(r.stdout), {"ok": True, "removidos": 1})
        self.assertEqual(self.ids_no_registro(), ["novo", "medio"])

    def test_limpar_aceita_dias_com_igual(self):
        r = self.rodar("limpar-atividade", "--dias=5")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(json.loads(r.stdout)["removidos"], 2)
        self.assertEqual(self.ids_no_registro(), ["novo"])

    def test_dias_estragado_nao_vira_apagar_tudo(self):
        for args in (
            ["--dias"],  # sem valor
            ["--dias", "abc"],
            ["--dias", ""],
            ["--dias", "0"],
            ["--dias", "-3"],
            ["--dias", "--limite"],
            ["--dias="],
            ["--dias", "1.5"],
        ):
            with self.subTest(args=args):
                r = self.rodar("limpar-atividade", *args)
                self.assertEqual(r.returncode, 2, (r.stdout, r.stderr))
                resposta = json.loads(r.stdout)
                self.assertIs(resposta["ok"], False)
                self.assertEqual(resposta["removidos"], 0)
                self.assertIn("--dias", resposta["erro"])
                self.assertEqual(self.ids_no_registro(), ["novo", "medio", "velho"])

    def test_atividade_respeita_limite_e_traz_o_mais_recente_primeiro(self):
        r = self.rodar("atividade", "--limite", "2")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual([i["id"] for i in json.loads(r.stdout)], ["novo", "medio"])
        r = self.rodar("atividade")
        self.assertEqual(len(json.loads(r.stdout)), 3)

    def test_limite_estragado_sai_com_erro_e_lista_vazia(self):
        for args in (["--limite"], ["--limite", "abc"], ["--limite", "0"], ["--limite=-1"]):
            with self.subTest(args=args):
                r = self.rodar("atividade", *args)
                self.assertEqual(r.returncode, 2, (r.stdout, r.stderr))
                self.assertEqual(json.loads(r.stdout), [])
                self.assertIn("--limite", r.stderr)
                self.assertEqual(self.ids_no_registro(), ["novo", "medio", "velho"])


if __name__ == "__main__":
    unittest.main()
