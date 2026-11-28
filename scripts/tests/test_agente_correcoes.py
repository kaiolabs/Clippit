"""Testes que cobrem as correções da revisão OMNI (texto final, erros rápidos, pensando, etc.)."""

from __future__ import annotations

import json
import os
import signal
import subprocess
import sys
import tempfile
import threading
import time
import unittest
import uuid

from clippit_ia import erros
from clippit_ia.agente import ProtocoloIndisponivel, criar_sessao
from clippit_ia.agente import mensagens, passos
from clippit_ia.agente.pensando import ControlePensando
from tests.test_agente_util import FAKE_CODEX, _env, params_claude, params_codex, params_codex_cenario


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


class AprovacoesEmSequenciaTest(unittest.TestCase):
    """O programa pede aprovação, a pessoa permite e ele pede outra (um comando atrás do outro, o normal de um
    agente): a sessão tem de seguir viva e esperando a segunda, não ser encerrada junto com a primeira."""

    def _sem(self, *a):
        pass

    def _conferir(self, params):
        s = criar_sessao(params)
        try:
            r1 = s.enviar("x", self._sem)
            self.assertEqual(r1.fim, "aprovacao")
            r2 = s.responder(r1.aprovacao.id, "permitir", self._sem)
            self.assertEqual(r2.fim, "aprovacao", "a segunda aprovação foi perdida")
            self.assertNotEqual(r2.aprovacao.id, r1.aprovacao.id)
            self.assertTrue(s.aberta, "o programa foi encerrado com uma aprovação ainda pendente")
            r3 = s.responder(r2.aprovacao.id, "permitir", self._sem)
            self.assertEqual(r3.fim, "completo")
            self.assertFalse(s.aberta)
        finally:
            s.fechar()

    def test_codex(self):
        self._conferir(params_codex("duas_aprovacoes"))

    def test_claude(self):
        self._conferir(params_claude("duas_aprovacoes"))

    def test_negar_a_segunda_termina_o_turno(self):
        s = criar_sessao(params_codex("duas_aprovacoes"))
        try:
            r1 = s.enviar("x", self._sem)
            r2 = s.responder(r1.aprovacao.id, "permitir", self._sem)
            r3 = s.responder(r2.aprovacao.id, "negar", self._sem)
            self.assertEqual(r3.fim, "completo")
        finally:
            s.fechar()


class _Parado(BaseException):
    """Como o `Cancelled` do servidor: não é `Exception`, para as ferramentas não engolirem."""


class FecharComOProgramaOcupadoTest(unittest.TestCase):
    """Parar e o limite de tempo têm de acabar com o programa na hora, mesmo no meio de um turno: fechar o cano de
    leitura com o programa ocupado esperava o turno acabar sozinho (e o Parar não parava nada)."""

    def _sem(self, *a):
        pass

    def _params_lento(self, marca, **kw):
        ambiente = _env("lento")
        ambiente["CLIPPIT_FAKE_LENTO_SEC"] = "30"  # o turno só acabaria daqui a 30 s
        return params_codex(
            "lento", programa=[sys.executable, FAKE_CODEX, marca], ambiente=ambiente,
            timeout_inatividade=60.0, timeout_total=120.0, **kw,
        )

    def _processos(self, marca):
        r = subprocess.run(["pgrep", "-f", marca], capture_output=True, text=True)
        return r.stdout.split()

    def test_parar_encerra_o_programa_na_hora(self):
        marca = f"--marca-{uuid.uuid4().hex}"
        inicio = time.monotonic()

        def cancelar():
            if time.monotonic() - inicio > 0.5:
                raise _Parado()

        sessao = criar_sessao(self._params_lento(marca, cancel_check=cancelar))
        with self.assertRaises(_Parado):
            sessao.enviar("x", self._sem)
        self.assertLess(time.monotonic() - inicio, 8.0, "o Parar esperou o turno acabar")
        self.assertEqual(self._processos(marca), [], "o programa continuou rodando")

    def test_limite_de_inatividade_encerra_o_programa_na_hora(self):
        marca = f"--marca-{uuid.uuid4().hex}"
        inicio = time.monotonic()
        sessao = criar_sessao(self._params_lento(marca))
        sessao.params.timeout_inatividade = 0.5
        with self.assertRaises(erros.ErroRede):
            sessao.enviar("x", self._sem)
        self.assertLess(time.monotonic() - inicio, 8.0, "o limite de tempo esperou o turno acabar")
        self.assertEqual(self._processos(marca), [], "o programa continuou rodando")

    def test_fechar_de_novo_nao_faz_nada(self):
        marca = f"--marca-{uuid.uuid4().hex}"
        sessao = criar_sessao(params_codex(
            "simple", programa=[sys.executable, FAKE_CODEX, marca], timeout_inatividade=5.0, timeout_total=10.0))
        sessao.enviar("x", self._sem)
        sessao.fechar()
        sessao.fechar()
        self.assertEqual(self._processos(marca), [])


class PassosHelpersTest(unittest.TestCase):
    def test_caminhos_mudanca(self):
        det = passos.caminhos_mudanca([{"path": "/a"}, {"path": "/b", "kind": "add", "diff": "x"}])
        self.assertNotIn("diff", det)
        self.assertIn("/a", det)