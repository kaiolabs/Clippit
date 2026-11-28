"""Sessão quente, retomada e config enxuta do Codex."""

from __future__ import annotations

import json
import os
import tempfile
import unittest

from clippit_ia.agente import criar_sessao
from tests.test_agente_util import FAKE_CODEX, params_codex, params_codex_cenario


class CodexContinuidadeTest(unittest.TestCase):
    def _sem_mudar(self, passos, pensando, texto):
        pass

    def test_dois_turnos_um_spawn(self):
        with tempfile.NamedTemporaryFile("w+", delete=False) as tmp:
            caminho = tmp.name
        try:
            p = params_codex_cenario("continuidade", out_path=caminho)
            s = criar_sessao(p)
            s.manter_viva = True
            r1 = s.enviar("primeira", self._sem_mudar)
            self.assertEqual(r1.fim, "completo")
            self.assertTrue(s.aberta)
            r2 = s.enviar("segunda", self._sem_mudar)
            self.assertEqual(r2.fim, "completo")
            with open(caminho, encoding="utf-8") as f:
                linhas = [json.loads(ln) for ln in f if ln.strip()]
            spawns = [x for x in linhas if "spawn" in x]
            turnos = [x for x in linhas if "turn_start" in x]
            self.assertEqual(len(spawns), 1)
            self.assertEqual(len(turnos), 2)
        finally:
            os.unlink(caminho)
            os.unlink(caminho + ".ambiente")

    def test_retomar_ok(self):
        with tempfile.NamedTemporaryFile("w+", delete=False) as tmp:
            caminho = tmp.name
        try:
            p = params_codex_cenario("simple", out_path=caminho)
            s = criar_sessao(p)
            r1 = s.enviar("a", self._sem_mudar)
            tid = r1.sessao_id
            self.assertTrue(tid)
            s.fechar()
            p2 = params_codex_cenario("simple", out_path=caminho, retomar=tid)
            s2 = criar_sessao(p2)
            r2 = s2.enviar("só pergunta", self._sem_mudar)
            self.assertEqual(r2.fim, "completo")
            self.assertIs(s2.retomou, True)
            with open(caminho, encoding="utf-8") as f:
                resumes = [json.loads(ln) for ln in f if "thread_resume" in ln]
            self.assertEqual(len(resumes), 1)
        finally:
            os.unlink(caminho)
            os.unlink(caminho + ".ambiente")

    def test_retomar_falha_usa_reserva(self):
        os.environ["CLIPPIT_FAKE_CENARIO"] = "resume_falha"
        with tempfile.NamedTemporaryFile("w+", delete=False) as tmp:
            caminho = tmp.name
        try:
            p = params_codex_cenario("resume_falha", out_path=caminho, retomar="id-invalido")
            s = criar_sessao(p)
            r = s.enviar("pergunta", self._sem_mudar, reserva="histórico completo\npergunta")
            self.assertEqual(r.fim, "completo")
            self.assertIs(s.retomou, False)
        finally:
            os.unlink(caminho)
            os.unlink(caminho + ".ambiente")

    def test_ephemeral_persistente(self):
        with tempfile.NamedTemporaryFile("w+", delete=False) as tmp:
            caminho = tmp.name
        try:
            p = params_codex_cenario("simple", out_path=caminho, persistente=True)
            criar_sessao(p).enviar("oi", self._sem_mudar)
            with open(caminho, encoding="utf-8") as f:
                ts = next(json.loads(ln)["thread_start"] for ln in f if "thread_start" in ln)
            self.assertFalse(ts.get("ephemeral"))
        finally:
            os.unlink(caminho)
            os.unlink(caminho + ".ambiente")

    def test_config_enxuto_no_thread_start(self):
        with tempfile.NamedTemporaryFile("w+", delete=False) as tmp:
            caminho = tmp.name
        try:
            p = params_codex_cenario("simple", out_path=caminho, enxuto=True)
            criar_sessao(p).enviar("x", self._sem_mudar)
            with open(caminho, encoding="utf-8") as f:
                ts = next(json.loads(ln)["thread_start"] for ln in f if "thread_start" in ln)
            cfg = ts.get("config") or {}
            self.assertFalse(cfg.get("features", {}).get("plugins", True))
        finally:
            os.unlink(caminho)
            os.unlink(caminho + ".ambiente")

    def test_enxuto_false_sem_config(self):
        with tempfile.NamedTemporaryFile("w+", delete=False) as tmp:
            caminho = tmp.name
        try:
            p = params_codex_cenario("simple", out_path=caminho, enxuto=False)
            criar_sessao(p).enviar("x", self._sem_mudar)
            with open(caminho, encoding="utf-8") as f:
                ts = next(json.loads(ln)["thread_start"] for ln in f if "thread_start" in ln)
            self.assertNotIn("config", ts)
        finally:
            os.unlink(caminho)
            os.unlink(caminho + ".ambiente")


if __name__ == "__main__":
    unittest.main()