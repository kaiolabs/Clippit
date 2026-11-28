"""Testes unitários de `clippit_ia.agente.conversa` (sem servidor)."""

from __future__ import annotations

import json
import os
import unittest
from types import SimpleNamespace
from unittest import mock

from clippit_ia.agente import GerenteSessoes, criar_sessao
from clippit_ia.agente.conversa import (
    RastreadorTrecho,
    instrucoes,
    json_de_resultado,
    json_resposta_curta,
    montar_texto,
    parametros_sessao,
    passos_strings,
)
from clippit_ia.agente.sessao import Aprovacao, Resultado, nova_aprovacao
from tests.test_agente_util import params_codex


class MontarTextoTest(unittest.TestCase):
    def test_historico_cortado_e_roles(self):
        hist = [{"role": "system", "content": "x" * 5000}]
        hist += [{"role": "user", "content": f"u{i}"} for i in range(10)]
        hist += [{"role": "assistant", "content": f"a{i}"} for i in range(10)]
        hist.append({"role": "user", "content": "oi"})
        texto = montar_texto("pergunta?", hist)
        self.assertIn("Usuário: oi", texto)
        self.assertNotIn("system", texto)
        self.assertLessEqual(texto.count("Usuário:") + texto.count("Assistente:"), 12)

    def test_anexos(self):
        texto = montar_texto(
            "q",
            [],
            [
                {"tipo": "app", "nome": "Firefox"},
                {"tipo": "arquivo", "nome": "doc", "caminho": "/tmp/x"},
                {"tipo": "texto", "texto": "trecho"},
                {"tipo": "imagem", "caminho": "/tmp/f.png"},
            ],
        )
        self.assertIn("@Firefox", texto)
        self.assertIn("/tmp/x", texto)
        self.assertIn("[Texto selecionado]", texto)
        self.assertIn("/tmp/f.png", texto)


class InstrucoesTest(unittest.TestCase):
    def test_sem_so_conversa(self):
        com = instrucoes("Kaio", "hoje 10h")
        sem = instrucoes("", "hoje 10h")
        for t in (com, sem):
            self.assertNotIn("só conversa", t.lower())
            self.assertNotIn("aqui você só conversa", t.lower())
        self.assertIn("de Kaio", com)
        self.assertNotIn("de Kaio", sem)


class ParametrosSessaoTest(unittest.TestCase):
    def _alvo(self, ambiente):
        return SimpleNamespace(
            provedor=SimpleNamespace(id="cli-codex"), nome="Codex", formato="codex-app-server",
            programa=["/x/codex"], modelo="gpt-6-luna", esforco="low", acesso="perguntar",
            ambiente=ambiente, dica_login="codex login",
        )

    def test_o_ambiente_do_agente_nao_ganha_de_volta_o_que_foi_tirado(self):
        # `ambiente_cli` tirou a chave de API de propósito (a assinatura é que paga): ela não pode voltar
        # só porque o processo do Clippit também a tem.
        with mock.patch.dict(os.environ, {"OPENAI_API_KEY": "sk-teste", "ANTHROPIC_API_KEY": "sk-ant"}):
            params = parametros_sessao(self._alvo({"PATH": "/bin", "HOME": "/h"}), "instrucoes")
        self.assertEqual(params.ambiente, {"PATH": "/bin", "HOME": "/h"})

    def test_ambiente_do_agente_e_uma_copia(self):
        original = {"PATH": "/bin"}
        params = parametros_sessao(self._alvo(original), "instrucoes")
        params.ambiente["X"] = "1"
        self.assertEqual(original, {"PATH": "/bin"})

    def test_sem_ambiente_o_programa_herda_o_do_processo(self):
        self.assertIsNone(parametros_sessao(self._alvo(None), "instrucoes").ambiente)
        self.assertIsNone(parametros_sessao(self._alvo({}), "instrucoes").ambiente)


class ResultadoJsonTest(unittest.TestCase):
    def test_aprovar_e_passos(self):
        ap = nova_aprovacao("comando", "Rodar", "rm x")
        res = Resultado(
            fim="aprovacao",
            texto="Espere",
            aprovacao=ap,
            passos=[{"titulo": "Comando", "detalhe": "rm x", "estado": "espera"}],
        )
        trecho = RastreadorTrecho()
        saida = json.loads(json_de_resultado(res, trecho))
        self.assertIsNotNone(saida["aprovar"])
        self.assertEqual(saida["aprovar"]["id"], ap.id)
        self.assertEqual(saida["passos"], ["Comando: rm x"])

    def test_resposta_vazia(self):
        res = Resultado(fim="completo", texto="", aprovacao=None, passos=[])
        trecho = RastreadorTrecho()
        saida = json.loads(json_de_resultado(res, trecho))
        self.assertIn("terminou sem escrever", saida["resposta"])


class TrechoTest(unittest.TestCase):
    def test_retomada_apos_aprovacao(self):
        passos = [
            {"titulo": "A", "detalhe": "1", "estado": "feito"},
            {"titulo": "B", "detalhe": "2", "estado": "espera"},
        ]
        t = RastreadorTrecho()
        self.assertEqual(passos_strings(t.trecho(passos)), ["A: 1", "B: 2"])
        t.marcar_fim(passos)
        t.preparar_retomada(passos)
        passos[1]["estado"] = "feito"
        passos.append({"titulo": "C", "detalhe": "3", "estado": "feito"})
        self.assertEqual(passos_strings(t.trecho(passos)), ["B: 2", "C: 3"])


class SessaoFechaTest(unittest.TestCase):
    def test_cancelamento_fecha_sessao(self):
        g = GerenteSessoes()
        pedir_parada = [False]

        def cancel_check():
            if pedir_parada[0]:
                raise RuntimeError("parar")

        s = criar_sessao(params_codex("simple", cancel_check=cancel_check))
        g.registrar_viva(s)

        def ao(_p, _t, _x):
            pedir_parada[0] = True

        with self.assertRaises(RuntimeError):
            s.enviar("x", ao)
        self.assertFalse(s.aberta)
        g.remover_viva(s)


class GerenteVivasTest(unittest.TestCase):
    def test_fechar_todas_sem_duplicar(self):
        g = GerenteSessoes(validade=600, maximo=2)
        s = criar_sessao(params_codex("aprovacao_comando"))
        g.registrar_viva(s)
        r = s.enviar("x", lambda *a: None)
        g.guardar(s, r.aprovacao)
        n = g.fechar_todas()
        self.assertGreaterEqual(n, 1)
        self.assertFalse(s.aberta)
        self.assertEqual(g.pendentes(), 0)


if __name__ == "__main__":
    unittest.main()