"""O arquivo de status que a tela lê a cada 250 ms (`agente-status`) e o contador de pedidos do servidor."""

import importlib.machinery
import importlib.util
import json
import os
import tempfile
import threading
import unittest
from unittest import mock

SCRIPTS = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def carregar_correct():
    """O script não tem `.py`: carrega como módulo (o `__main__` não roda) sem registrá-lo em `sys.modules`."""
    caminho = os.path.join(SCRIPTS, "clippit-correct")
    carregador = importlib.machinery.SourceFileLoader("clippit_correct_teste", caminho)
    spec = importlib.util.spec_from_loader("clippit_correct_teste", carregador)
    modulo = importlib.util.module_from_spec(spec)
    carregador.exec_module(modulo)
    return modulo


class StatusAtomicoTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.correct = carregar_correct()

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.alvo = os.path.join(self.tmp.name, "agente-status")
        patcher = mock.patch.object(self.correct, "AGENT_STATUS", self.alvo)
        patcher.start()
        self.addCleanup(patcher.stop)

    def test_grava_o_conteudo_e_nao_deixa_arquivo_temporario(self):
        self.correct._status('{"passos": [], "pensando": true, "texto": "oi"}')
        with open(self.alvo, encoding="utf-8") as f:
            self.assertEqual(json.load(f)["texto"], "oi")
        self.assertEqual(os.listdir(self.tmp.name), ["agente-status"])

    def test_troca_o_arquivo_inteiro_de_uma_vez(self):
        trocas = []
        troca_de_verdade = os.replace

        def espiar(origem, destino):
            with open(origem, encoding="utf-8") as f:
                trocas.append((origem, destino, f.read()))
            return troca_de_verdade(origem, destino)

        with mock.patch.object(self.correct.os, "replace", espiar):
            self.correct._status("conteúdo inteiro")
        self.assertEqual(len(trocas), 1)
        origem, destino, conteudo = trocas[0]
        self.assertEqual(destino, self.alvo)
        self.assertNotEqual(origem, self.alvo, "gravou direto no arquivo que a tela está lendo")
        self.assertEqual(conteudo, "conteúdo inteiro", "trocou antes de terminar de escrever")

    def test_quem_le_nunca_pega_o_arquivo_pela_metade(self):
        corpo = json.dumps({"passos": [], "pensando": True, "texto": "x" * 600_000}, ensure_ascii=False)
        self.correct._status(corpo)
        acabou = threading.Event()

        def escrever():
            try:
                for _ in range(120):
                    self.correct._status(corpo)
            finally:
                acabou.set()

        th = threading.Thread(target=escrever)
        th.start()
        leituras = 0
        while not acabou.is_set():
            with open(self.alvo, encoding="utf-8") as f:
                bruto = f.read()
            leituras += 1
            self.assertEqual(bruto, corpo, f"leitura {leituras} veio incompleta ({len(bruto)} de {len(corpo)})")
        th.join()
        self.assertGreater(leituras, 1)

    def test_sem_a_pasta_nao_levanta_nem_deixa_lixo(self):
        with mock.patch.object(self.correct, "AGENT_STATUS", os.path.join(self.tmp.name, "nao-existe", "agente-status")):
            self.correct._status("x")
        self.assertEqual(os.listdir(self.tmp.name), [])

    def test_falha_na_troca_limpa_o_temporario(self):
        with mock.patch.object(self.correct.os, "replace", side_effect=OSError("disco cheio")):
            self.correct._status("x")
        self.assertEqual(os.listdir(self.tmp.name), [])


if __name__ == "__main__":
    unittest.main()
