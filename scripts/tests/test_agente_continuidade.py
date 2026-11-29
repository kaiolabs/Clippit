"""Continuidade de conversa no /ask com agente (sessões quentes e memória em disco)."""

from __future__ import annotations

import json
import os
import time
import unittest

from tests.test_agente_servidor import AgenteServidorBase


class ContinuidadeConversaTest(AgenteServidorBase):
    def _arquivo_memoria(self):
        return os.path.join(self.env["XDG_STATE_HOME"], "clippit", "agente-sessoes.json")

    def test_duas_perguntas_na_mesma_conversa_sem_historico_no_texto(self):
        conv = "conv-teste-1"
        r1 = self.post({"pergunta": "primeira", "historico": [], "conversa": conv})
        self.assertIn("mundo", r1["resposta"].lower())
        r2 = self.post({
            "pergunta": "segunda",
            "historico": [{"role": "user", "content": "primeira"}, {"role": "assistant", "content": r1["resposta"]}],
            "conversa": conv,
        })
        self.assertIn("mundo", r2["resposta"].lower())
        logs = self.ler_log_fake()
        turnos = [x.get("turn_start") for x in logs if "turn_start" in x]
        self.assertGreaterEqual(len(turnos), 2)
        texto2 = turnos[1].get("input", [{}])[0].get("text", "")
        self.assertNotIn("Conversa até aqui", texto2)
        self.assertIn("segunda", texto2)

    def test_memoria_guarda_id_da_sessao(self):
        conv = "conv-mem-2"
        self.post({"pergunta": "oi", "historico": [], "conversa": conv})
        caminho = self._arquivo_memoria()
        self.assertTrue(os.path.exists(caminho))
        with open(caminho, encoding="utf-8") as f:
            dados = json.load(f)
        self.assertIn(conv, dados.get("conversas", {}))

    def test_sem_conversa_reenvia_historico(self):
        hist = [{"role": "user", "content": "antes"}]
        self.post({"pergunta": "agora", "historico": hist})
        logs = self.ler_log_fake()
        turno = next(x["turn_start"] for x in logs if "turn_start" in x)
        texto = turno.get("input", [{}])[0].get("text", "")
        self.assertIn("Conversa até aqui", texto)
        self.assertIn("antes", texto)

    def test_conversa_invalida_vira_sem_continuidade(self):
        hist = [{"role": "user", "content": "x"}]
        self.post({"pergunta": "y", "historico": hist, "conversa": "id inválido com espaço"})
        logs = self.ler_log_fake()
        turno = next(x["turn_start"] for x in logs if "turn_start" in x)
        texto = turno.get("input", [{}])[0].get("text", "")
        self.assertIn("Conversa até aqui", texto)


class ServidorOciosoComQuenteTest(AgenteServidorBase):
    @classmethod
    def configurar_estatico(cls, **extras):
        super().configurar_estatico(idle_seconds="2", ia_corretor="false", **extras)

    def test_com_quente_o_servidor_fica_vivo(self):
        conv = "conv-idle"
        self.post({"pergunta": "oi", "historico": [], "conversa": conv})
        time.sleep(3.5)
        pid = self.pid_do_servidor()
        self.assertTrue(os.path.exists(f"/proc/{pid}"), "o servidor desligou com sessão quente")
        r = self.post({"pergunta": "de novo", "historico": [], "conversa": conv})
        self.assertTrue(r["resposta"].strip())


if __name__ == "__main__":
    unittest.main()