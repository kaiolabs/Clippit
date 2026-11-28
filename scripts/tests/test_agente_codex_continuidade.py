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
            # O Codex soma a conversa inteira no `total`: cada turno conta só o que ele mesmo gastou.
            self.assertEqual(r1.uso, {"tokens_entrada": 10, "tokens_saida": 5})
            self.assertEqual(r2.uso, {"tokens_entrada": 10, "tokens_saida": 5})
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

    def test_completo_mantem_as_ferramentas_do_clippit(self):
        """`agente_completo` não desliga plugins/memórias do Codex, mas o MCP do Clippit tem de ir do mesmo jeito."""
        with tempfile.NamedTemporaryFile("w+", delete=False) as tmp:
            caminho = tmp.name
        try:
            mcp = {"clippit": {"command": "/usr/bin/python3", "args": ["-I", "/x/clippit-correct", "--mcp"]}}
            p = params_codex_cenario("simple", out_path=caminho, enxuto=False, mcp=mcp)
            criar_sessao(p).enviar("x", self._sem_mudar)
            with open(caminho, encoding="utf-8") as f:
                ts = next(json.loads(ln)["thread_start"] for ln in f if "thread_start" in ln)
            cfg = ts.get("config") or {}
            self.assertEqual(cfg.get("mcp_servers", {}).get("clippit", {}).get("command"), "/usr/bin/python3")
            self.assertNotIn("features", cfg)
            self.assertNotIn("memories", cfg)
        finally:
            os.unlink(caminho)
            os.unlink(caminho + ".ambiente")

    def test_config_so_texto_desliga_os_mcps_pessoais_e_nao_manda_o_do_clippit(self):
        from clippit_ia.agente.codex import montar_config_codex

        with tempfile.TemporaryDirectory() as casa:
            with open(os.path.join(casa, "config.toml"), "w", encoding="utf-8") as f:
                f.write('[mcp_servers.node_repl]\ncommand = "node"\n\n[mcp_servers.outro]\nurl = "http://x"\n')
            amb = {"CODEX_HOME": casa}
            mcp = {"clippit": {"command": "/usr/bin/python3", "args": ["--mcp"]}}
            texto = montar_config_codex(params_codex("simple", ambiente=amb, somente_texto=True, enxuto=True, mcp=mcp))
            # Um pedido só de texto não usa ferramenta nenhuma: as da pessoa só pesariam no prompt.
            self.assertEqual(texto["mcp_servers"], {"node_repl": {"enabled": False}, "outro": {"enabled": False}})
            agente = montar_config_codex(params_codex("simple", ambiente=amb, somente_texto=False, enxuto=True, mcp=mcp))
            self.assertEqual(agente["mcp_servers"]["node_repl"], {"enabled": False})
            self.assertEqual(agente["mcp_servers"]["clippit"]["command"], "/usr/bin/python3")
            # `agente_completo`: nada da pessoa é desligado; só o MCP do Clippit vai.
            completo = montar_config_codex(params_codex("simple", ambiente=amb, somente_texto=False, enxuto=False, mcp=mcp))
            self.assertEqual(list(completo["mcp_servers"]), ["clippit"])
            self.assertNotIn("features", completo)

    def test_resume_nao_manda_campos_que_so_o_thread_start_tem(self):
        with tempfile.NamedTemporaryFile("w+", delete=False) as tmp:
            caminho = tmp.name
        try:
            p = params_codex_cenario("simple", out_path=caminho, persistente=True)
            s = criar_sessao(p)
            tid = s.enviar("a", self._sem_mudar).sessao_id
            s.fechar()
            s2 = criar_sessao(params_codex_cenario("simple", out_path=caminho, persistente=True, retomar=tid))
            s2.enviar("b", self._sem_mudar)
            with open(caminho, encoding="utf-8") as f:
                resume = next(json.loads(ln)["thread_resume"] for ln in f if "thread_resume" in ln)
            self.assertEqual(resume.get("threadId"), tid)
            self.assertNotIn("ephemeral", resume)
            self.assertNotIn("serviceName", resume)
        finally:
            os.unlink(caminho)
            os.unlink(caminho + ".ambiente")


if __name__ == "__main__":
    unittest.main()