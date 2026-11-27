"""Testes que cobrem as correções da revisão OMNI (texto final, erros rápidos, pensando, etc.)."""

from __future__ import annotations

import json
import os
import signal
import sys
import tempfile
import threading
import time
import unittest

from clippit_ia import erros
from clippit_ia.agente import ProtocoloIndisponivel, criar_sessao
from clippit_ia.agente import mensagens, passos
from clippit_ia.agente.pensando import ControlePensando
from tests.test_agente_util import params_claude, params_codex, params_codex_cenario


class GestorMensagensTest(unittest.TestCase):
    def test_commentary_nao_entra_no_final(self):
        g = mensagens.GestorMensagensAgente()
        g.item_iniciado("a", phase="commentary")
        g.delta("a", "Vou verificar.")
        g.item_concluido("a", text="Vou verificar.", phase="commentary")
        g.item_iniciado("b", phase="final_answer")
        g.delta("b", "Resultado real.")
        self.assertEqual(g.texto_final(), "Resultado real.")

    def test_unica_sem_phase(self):
        g = mensagens.GestorMensagensAgente()
        g.delta("x", "Só isso.")
        self.assertEqual(g.texto_final(), "Só isso.")


class CodexCorrecoesTest(unittest.TestCase):
    def _sem(self, *a):
        pass

    def test_duas_fases_resposta_final(self):
        r = criar_sessao(params_codex("duas_fases")).enviar("oi", self._sem)
        self.assertNotIn("Vou verificar", r.texto)
        self.assertIn("resultado", r.texto.lower())

    def test_primeiro_ao_mudar_pensando(self):
        vistos = []

        def ao_mudar(p, pens, t):
            vistos.append(pens)

        criar_sessao(params_codex("simple")).enviar("x", ao_mudar)
        self.assertTrue(vistos and vistos[0])

    def test_comando_declined(self):
        r = criar_sessao(params_codex("command_declined")).enviar("x", self._sem)
        passo = [p for p in r.passos if p["ferramenta"] == "comando"][0]
        self.assertEqual(passo["estado"], "erro")
        self.assertIn("negado", passo["resumo"])

    def test_saida_enorme_truncada(self):
        r = criar_sessao(params_codex("saida_enorme")).enviar("x", self._sem)
        p = [x for x in r.passos if x["ferramenta"] == "comando"][0]
        self.assertLess(len(p.get("resumo") or ""), 200)

    def test_morre_handshake_rapido(self):
        t0 = time.monotonic()
        with self.assertRaises(erros.ErroAutenticacao):
            criar_sessao(params_codex("morre_handshake")).enviar("x", self._sem)
        self.assertLess(time.monotonic() - t0, 2.0)

    def test_sem_app_rapido(self):
        t0 = time.monotonic()
        with self.assertRaises(ProtocoloIndisponivel):
            criar_sessao(params_codex("sem_app")).enviar("x", self._sem)
        self.assertLess(time.monotonic() - t0, 2.0)

    def test_morre_apos_init(self):
        t0 = time.monotonic()
        with self.assertRaises(erros.ErroServidor):
            criar_sessao(params_codex("morre_apos_init")).enviar("x", self._sem)
        self.assertLess(time.monotonic() - t0, 2.0)

    def test_aprovacao_sessao_decisao(self):
        with tempfile.NamedTemporaryFile("w+", delete=False) as tmp:
            caminho = tmp.name
        try:
            p = params_codex_cenario("aprovacao_comando", out_path=caminho)
            s = criar_sessao(p)
            r1 = s.enviar("x", self._sem)
            r2 = s.responder(r1.aprovacao.id, "sessao", self._sem)
            self.assertEqual(r2.fim, "completo")
            with open(caminho, encoding="utf-8") as f:
                objs = [json.loads(ln) for ln in f if ln.strip()]
            apr = next(x["aprovacao"] for x in objs if "aprovacao" in x)
            self.assertEqual(apr["decision"], "acceptForSession")
        finally:
            os.unlink(caminho)

    def test_timeout_inatividade(self):
        p = params_codex("lento", timeout_inatividade=0.2, timeout_total=30.0)
        with self.assertRaises(erros.ErroRede):
            criar_sessao(p).enviar("x", self._sem)

    def test_leitura_sem_aprovacao(self):
        r = criar_sessao(params_codex("leitura_sem_aprov", acesso="leitura")).enviar("x", self._sem)
        self.assertEqual(r.fim, "completo")


class ClaudeCorrecoesTest(unittest.TestCase):
    def _sem(self, *a):
        pass

    def test_limite_no_result(self):
        with self.assertRaises(erros.ErroLimite):
            criar_sessao(params_claude("limite")).enviar("x", self._sem)

    def test_texto_zerado_ao_usar_ferramenta(self):
        vistas = []

        def ao_mudar(p, pens, t):
            if t == "":
                vistas.append("vazio")

        criar_sessao(params_claude("texto_antes_ferramenta")).enviar("x", ao_mudar)
        self.assertIn("vazio", vistas)

    def test_detalhe_read(self):
        r = criar_sessao(params_claude("simple")).enviar("x", self._sem)
        passo = next(p for p in r.passos if p["ferramenta"] == "comando")
        self.assertIn("uname", passo["detalhe"])

    def test_aprovacao_permitir_comportamento(self):
        with tempfile.NamedTemporaryFile("w+", delete=False) as tmp:
            caminho = tmp.name
        try:
            env = dict(os.environ)
            env["CLIPPIT_FAKE_CENARIO"] = "aprovacao"
            env["CLIPPIT_FAKE_OUT"] = caminho
            p = params_claude("aprovacao", ambiente=env)
            s = criar_sessao(p)
            r1 = s.enviar("x", self._sem)
            r2 = s.responder(r1.aprovacao.id, "permitir", self._sem)
            self.assertIn("Permitido", r2.texto)
            with open(caminho, encoding="utf-8") as f:
                obj = json.loads(f.readline())
            self.assertEqual(obj["aprovacao"]["response"]["response"]["behavior"], "allow")
        finally:
            os.unlink(caminho)

    def test_morre_handshake_claude(self):
        t0 = time.monotonic()
        with self.assertRaises(erros.ErroAutenticacao):
            criar_sessao(params_claude("morre_handshake")).enviar("x", self._sem)
        self.assertLess(time.monotonic() - t0, 2.0)


class PassosHelpersTest(unittest.TestCase):
    def test_caminhos_mudanca(self):
        det = passos.caminhos_mudanca([{"path": "/a"}, {"path": "/b", "kind": "add", "diff": "x"}])
        self.assertNotIn("diff", det)
        self.assertIn("/a", det)