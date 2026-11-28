"""Testes unitários de `clippit_ia.agente.conversa` (sem servidor)."""

from __future__ import annotations

import json
import os
import unittest
from types import SimpleNamespace
from unittest import mock

from clippit_ia import erros
from clippit_ia.agente import GerenteSessoes, ProtocoloIndisponivel, criar_sessao
from clippit_ia.agente.conversa import (
    RastreadorTrecho,
    instrucoes,
    json_de_resultado,
    json_resposta_curta,
    montar_texto,
    montar_texto_continuacao,
    parametros_sessao,
    passos_strings,
    pedido_nao_saiu,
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

    def test_continuacao_sem_historico(self):
        texto = montar_texto_continuacao("só isso", [{"tipo": "app", "nome": "Firefox"}])
        self.assertNotIn("Conversa até aqui", texto)
        self.assertIn("só isso", texto)
        self.assertIn("@Firefox", texto)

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

    def test_aviso_sandbox_e_mapa_sem_executar_comando(self):
        t = instrucoes("Ana", "2026-01-01", acesso="perguntar")
        self.assertIn("sandbox", t.lower())
        self.assertIn("mcp", t.lower())
        self.assertIn("apps_mais_usados", t)
        self.assertNotIn("executar_comando", t)
        self.assertNotIn("traduzir", t)
        self.assertLessEqual(len(t), 1700)

    def test_processos_e_memoria_apontam_para_as_ferramentas_do_clippit(self):
        """Pelo shell do sandbox só se vê os processos do próprio sandbox: "o que usa mais memória?" tem de ir para o MCP."""
        t = instrucoes("Ana", "2026-01-01", acesso="perguntar")
        self.assertIn("processos, memória e CPU em uso → processos", t)
        self.assertIn("info_sistema", t)

    def test_a_parte_fixa_nao_perde_o_fim_com_nome_e_data_compridos(self):
        t = instrucoes("Maria Aparecida de Albuquerque Souza", "sexta-feira, 27 de novembro de 2026, 23:40", acesso="leitura")
        self.assertIn("Nível só leitura", t)
        self.assertTrue(t.endswith("23:40."), t[-80:])

    def test_nivel_so_ler(self):
        t = instrucoes(acesso="leitura")
        self.assertIn("só leitura", t.lower())

    def test_instrucoes_do_projeto_chegam_inteiras_depois_da_parte_fixa(self):
        regra = "Neste projeto use pnpm e escreva os commits em inglês. " * 30  # ~1.700 caracteres
        sem = instrucoes("Ana", "hoje 10h", acesso="leitura")
        com = instrucoes("Ana", "hoje 10h", acesso="leitura", instrucoes_projeto=regra)
        self.assertTrue(com.startswith(sem), "a parte fixa não pode mudar por causa do projeto")
        self.assertIn("só leitura", com.lower())  # a regra de segurança não pode ser empurrada para fora
        self.assertIn("Agora: hoje 10h.", com)
        self.assertTrue(com.endswith(regra.strip()), "as instruções do projeto foram cortadas")

    def test_instrucoes_do_projeto_tem_teto_proprio(self):
        com = instrucoes("", "hoje", instrucoes_projeto="x" * 5000)
        base = instrucoes("", "hoje")
        self.assertEqual(len(com) - len(base), len(" Instruções deste projeto: ") + 2000)


class PedidoNaoSaiuTest(unittest.TestCase):
    """Quando o pedido volta para o limite do dia: só se ele não chegou a ser atendido, como nos outros provedores."""

    def test_devolve_quando_nao_saiu(self):
        for erro in (erros.ErroRede("sem rede"), erros.ErroConfiguracao("não está instalado"),
                     ProtocoloIndisponivel("antigo demais")):
            with self.subTest(erro=type(erro).__name__):
                self.assertTrue(pedido_nao_saiu(erro))

    def test_nao_devolve_quando_a_pergunta_ja_saiu(self):
        class Parado(BaseException):  # como o `Cancelled` do servidor
            pass

        for erro in (erros.ErroAutenticacao("entre"), erros.ErroServidor("quebrou"), RuntimeError("x"), Parado()):
            with self.subTest(erro=type(erro).__name__):
                self.assertFalse(pedido_nao_saiu(erro))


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

    def test_agente_completo_desliga_enxuto(self):
        p = parametros_sessao(self._alvo({}), "i", cfg={"agente_completo": "true"})
        self.assertFalse(p.enxuto)
        p2 = parametros_sessao(self._alvo({}), "i", cfg={"agente_completo": "false"})
        self.assertTrue(p2.enxuto)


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
    def _passos(self):
        return [
            {"titulo": "A", "detalhe": "1", "estado": "feito"},
            {"titulo": "B", "detalhe": "2", "estado": "espera"},
        ]

    def test_pergunta_nova_mostra_tudo(self):
        t = RastreadorTrecho()
        self.assertEqual(passos_strings(t.trecho(self._passos())), ["A: 1", "B: 2"])

    def test_retomada_comeca_no_passo_que_esperava_e_segue_com_o_que_vem_depois(self):
        passos = self._passos()
        t = RastreadorTrecho(retomada=True)
        # A primeira lista que chega depois da resposta: o passo já saiu da espera e é o último.
        passos[1]["estado"] = "rodando"
        self.assertEqual(passos_strings(t.trecho(passos)), ["B: 2"])
        passos[1]["estado"] = "feito"
        passos.append({"titulo": "C", "detalhe": "3", "estado": "feito"})
        self.assertEqual(passos_strings(t.trecho(passos)), ["B: 2", "C: 3"])

    def test_retomada_com_o_primeiro_passo_esperando_nao_anda_depois(self):
        # O passo em espera é o de índice 0: o início fica em 0 e não pode "andar" a cada nova lista.
        passos = [{"titulo": "A", "detalhe": "1", "estado": "rodando"}]
        t = RastreadorTrecho(retomada=True)
        self.assertEqual(passos_strings(t.trecho(passos)), ["A: 1"])
        passos[0]["estado"] = "feito"
        passos += [{"titulo": "B", "detalhe": "2", "estado": "feito"}, {"titulo": "C", "detalhe": "3", "estado": "feito"}]
        self.assertEqual(passos_strings(t.trecho(passos)), ["A: 1", "B: 2", "C: 3"])

    def test_retomada_com_o_passo_ainda_em_espera(self):
        passos = [{"titulo": "A", "detalhe": "1", "estado": "feito"}] + self._passos()
        self.assertEqual(passos_strings(RastreadorTrecho(retomada=True).trecho(passos)), ["B: 2"])

    def test_retomada_com_lista_vazia_espera_a_primeira_lista(self):
        t = RastreadorTrecho(retomada=True)
        self.assertEqual(t.trecho([]), [])
        self.assertEqual(passos_strings(t.trecho(self._passos())), ["B: 2"])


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