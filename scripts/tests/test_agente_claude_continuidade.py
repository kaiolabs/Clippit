"""Sessão quente, retomada e config enxuta do Claude Code."""

from __future__ import annotations

import json
import os
import tempfile
import time
import unittest

from clippit_ia.agente import criar_sessao, sessao
from tests.test_agente_util import params_claude


def _params(cenario: str, out_path: str = "", **kw) -> sessao.ParametrosSessao:
    env = dict(os.environ)
    env["CLIPPIT_FAKE_CENARIO"] = cenario
    env.pop("CLIPPIT_FAKE_OUT", None)
    if out_path:
        env["CLIPPIT_FAKE_OUT"] = out_path
        env["CLIPPIT_FAKE_REGISTRAR_ARGV"] = "1"
    return params_claude(cenario, ambiente=env, **{k: v for k, v in kw.items() if k != "ambiente"})


class ClaudeContinuidadeTest(unittest.TestCase):
    def _sem_mudar(self, passos, pensando, texto):
        pass

    def test_dois_turnos_um_spawn(self):
        with tempfile.NamedTemporaryFile("w+", delete=False) as tmp:
            caminho = tmp.name
        try:
            p = _params("continuidade", caminho)
            p.ambiente["CLIPPIT_FAKE_CONTAR_SPAWN"] = "1"
            s = criar_sessao(p)
            s.manter_viva = True
            r1 = s.enviar("primeira", self._sem_mudar)
            self.assertEqual(r1.fim, "completo")
            self.assertEqual(r1.texto, "turno-1")
            self.assertTrue(s.aberta)
            t0 = time.monotonic()
            r2 = s.enviar("segunda", self._sem_mudar)
            tempo = time.monotonic() - t0
            self.assertEqual(r2.fim, "completo")
            self.assertEqual(r2.texto, "turno-2")
            with open(caminho, encoding="utf-8") as f:
                linhas = [json.loads(ln) for ln in f if ln.strip()]
            spawns = [x for x in linhas if "spawn" in x]
            turnos = [x for x in linhas if "user_turno" in x]
            self.assertEqual(len(spawns), 1)
            self.assertEqual(len(turnos), 2)
            self.assertLess(tempo, 0.5)
        finally:
            os.unlink(caminho)
            os.unlink(caminho + ".ambiente")

    def test_sessao_id_em_resultado(self):
        r = criar_sessao(_params("simple")).enviar("oi", self._sem_mudar)
        self.assertTrue(r.sessao_id)

    def test_retomar_ok(self):
        with tempfile.NamedTemporaryFile("w+", delete=False) as tmp:
            caminho = tmp.name
        try:
            r1 = criar_sessao(_params("simple", caminho)).enviar("a", self._sem_mudar)
            sid = r1.sessao_id
            s = criar_sessao(_params("simple", caminho, retomar=sid))
            r2 = s.enviar("só pergunta", self._sem_mudar)
            self.assertEqual(r2.fim, "completo")
            self.assertIs(s.retomou, True)
            with open(caminho, encoding="utf-8") as f:
                argv_linhas = [json.loads(ln)["argv"] for ln in f if '"argv"' in ln]
            self.assertTrue(any("--resume" in a for a in argv_linhas))
        finally:
            os.unlink(caminho)
            os.unlink(caminho + ".ambiente")

    def test_retomar_falha_usa_reserva(self):
        with tempfile.NamedTemporaryFile("w+", delete=False) as tmp:
            caminho = tmp.name
        try:
            s = criar_sessao(_params("resume_falha", caminho, retomar="id-invalido"))
            r = s.enviar("pergunta", self._sem_mudar, reserva="histórico completo\npergunta")
            self.assertEqual(r.fim, "completo")
            self.assertIs(s.retomou, False)
        finally:
            os.unlink(caminho)
            os.unlink(caminho + ".ambiente")

    def test_persistente_session_id(self):
        with tempfile.NamedTemporaryFile("w+", delete=False) as tmp:
            caminho = tmp.name
        try:
            criar_sessao(_params("simple", caminho, persistente=True)).enviar("oi", self._sem_mudar)
            with open(caminho, encoding="utf-8") as f:
                argv = next(json.loads(ln)["argv"] for ln in f if '"argv"' in ln)
            self.assertIn("--session-id", argv)
            self.assertNotIn("--no-session-persistence", argv)
        finally:
            os.unlink(caminho)
            os.unlink(caminho + ".ambiente")

    def test_efemera_argv(self):
        with tempfile.NamedTemporaryFile("w+", delete=False) as tmp:
            caminho = tmp.name
        try:
            criar_sessao(_params("simple", caminho, persistente=False)).enviar("x", self._sem_mudar)
            with open(caminho, encoding="utf-8") as f:
                argv = next(json.loads(ln)["argv"] for ln in f if '"argv"' in ln)
            self.assertIn("--no-session-persistence", argv)
        finally:
            os.unlink(caminho)
            os.unlink(caminho + ".ambiente")

    def test_argv_enxuto(self):
        with tempfile.NamedTemporaryFile("w+", delete=False) as tmp:
            caminho = tmp.name
        try:
            criar_sessao(_params("simple", caminho, enxuto=True)).enviar("x", self._sem_mudar)
            with open(caminho, encoding="utf-8") as f:
                argv = next(json.loads(ln)["argv"] for ln in f if '"argv"' in ln)
            self.assertIn("--setting-sources", argv)
            idx = argv.index("--setting-sources")
            self.assertEqual(argv[idx + 1], "")
            self.assertIn("--strict-mcp-config", argv)
        finally:
            os.unlink(caminho)
            os.unlink(caminho + ".ambiente")

    def test_argv_completo(self):
        with tempfile.NamedTemporaryFile("w+", delete=False) as tmp:
            caminho = tmp.name
        try:
            criar_sessao(_params("simple", caminho, enxuto=False)).enviar("x", self._sem_mudar)
            with open(caminho, encoding="utf-8") as f:
                argv = next(json.loads(ln)["argv"] for ln in f if '"argv"' in ln)
            # Completo é o Claude Code como a pessoa o configurou: usuário, projeto e local (o padrão dele).
            self.assertNotIn("--setting-sources", argv)
            self.assertNotIn("--strict-mcp-config", argv)
            self.assertNotIn("--disable-slash-commands", argv)
        finally:
            os.unlink(caminho)
            os.unlink(caminho + ".ambiente")

    def test_somente_texto_argv(self):
        argv = criar_sessao(_params("simple", somente_texto=True))._argv()
        self.assertIn("--tools", argv)
        idx = argv.index("--tools")
        self.assertEqual(argv[idx + 1], "")

    def test_automatico_argv(self):
        argv = criar_sessao(_params("simple", acesso="automatico"))._argv()
        self.assertIn("--permission-mode", argv)
        idx = argv.index("--permission-mode")
        self.assertEqual(argv[idx + 1], "auto")

    def test_automatico_indisponivel(self):
        # É um nível que falta, não o protocolo: quem pergunta pode seguir com as ferramentas num nível mais cauteloso.
        with self.assertRaises(sessao.NivelIndisponivel):
            criar_sessao(_params("auto_indisponivel", acesso="automatico")).enviar("x", self._sem_mudar)

    def test_so_o_automatico_depende_do_modo_automatico_da_conta(self):
        r = criar_sessao(_params("auto_indisponivel", acesso="perguntar")).enviar("x", self._sem_mudar)
        self.assertEqual(r.fim, "completo")

    def test_limites_no_turno(self):
        r = criar_sessao(_params("simple")).enviar("oi", self._sem_mudar)
        self.assertIsNotNone(r.limites)
        self.assertTrue(r.limites.get("limites"))


if __name__ == "__main__":
    unittest.main()