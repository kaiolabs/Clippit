#!/usr/bin/env python3
"""Documentos: o filtro de nome vale só abaixo da pasta escolhida; resultados e contagens seguem as pastas atuais."""

import os
import sqlite3
import tempfile
import unittest

from clippit_ia import documentos, vetores_util


def _indexar(base, pastas):
    idx = documentos.IndiceDocumentos(os.path.join(base, "idx"), pastas, lambda _t: None, None)
    idx.indexar(segundo_plano=False)
    return idx


def _caminhos(idx):
    con = sqlite3.connect(idx.db_path)
    try:
        return sorted(r[0] for r in con.execute("SELECT path FROM arquivos WHERE status='ok'"))
    finally:
        con.close()


class RaizEscolhidaTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.base = self.tmp.name

    def _escrever(self, rel, texto):
        caminho = os.path.join(self.base, rel)
        os.makedirs(os.path.dirname(caminho), exist_ok=True)
        with open(caminho, "w", encoding="utf-8") as f:
            f.write(texto)
        return caminho

    def test_pasta_pai_com_nome_sensivel_nao_bloqueia_a_raiz_escolhida(self):
        # O usuário escolheu ".../privado/token/docs": os nomes ACIMA da pasta escolhida não contam.
        raiz = os.path.join(self.base, "privado", "token", "docs")
        ok = self._escrever("privado/token/docs/viagem.md", "Roteiro da viagem de ferias para a praia em janeiro.\n")
        self._escrever("privado/token/docs/senhas.txt", "gmail: abc\n")
        idx = _indexar(self.base, [raiz])
        self.assertEqual(_caminhos(idx), [ok])

    def test_subpasta_sensivel_dentro_da_raiz_continua_bloqueada(self):
        raiz = os.path.join(self.base, "docs")
        ok = self._escrever("docs/ata.md", "Ata da reuniao de planejamento do trimestre.\n")
        self._escrever("docs/senhas/lista.md", "Lista de acessos internos do time.\n")
        self._escrever("docs/chaves-ssh/leia.md", "Notas sobre as chaves do servidor.\n")
        idx = _indexar(self.base, [raiz])
        self.assertEqual(_caminhos(idx), [ok])

    def test_link_com_nome_inocente_para_arquivo_de_senhas_nao_passa(self):
        raiz = os.path.join(self.base, "docs")
        ok = self._escrever("docs/ata.md", "Ata da reuniao de planejamento do trimestre.\n")
        alvo = self._escrever("docs/segredos/senhas.txt", "gmail: abc\n")
        os.symlink(alvo, os.path.join(raiz, "resumo.md"))
        idx = _indexar(self.base, [raiz])
        self.assertEqual(_caminhos(idx), [ok])

    def test_link_para_fora_das_pastas_nao_passa(self):
        raiz = os.path.join(self.base, "docs")
        ok = self._escrever("docs/ata.md", "Ata da reuniao de planejamento do trimestre.\n")
        fora = self._escrever("fora/outro.md", "Conteudo de fora das pastas escolhidas.\n")
        os.symlink(fora, os.path.join(raiz, "atalho.md"))
        idx = _indexar(self.base, [raiz])
        self.assertEqual(_caminhos(idx), [ok])


class PastasAtuaisTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.base = self.tmp.name
        self.a = os.path.join(self.base, "a")
        self.b = os.path.join(self.base, "b")
        for pasta, texto in ((self.a, "O orcamento de marketing do trimestre foi aprovado.\n"),
                             (self.b, "O orcamento de logistica do trimestre foi reduzido.\n")):
            os.makedirs(pasta)
            with open(os.path.join(pasta, "nota.md"), "w", encoding="utf-8") as f:
                f.write(texto)
        self.idx = _indexar(self.base, [self.a, self.b])

    def _nova_visao(self, pastas):
        return documentos.IndiceDocumentos(os.path.join(self.base, "idx"), pastas, lambda _t: None, None)

    def test_pasta_removida_some_da_busca_e_da_contagem(self):
        visao = self._nova_visao([self.a])
        achados = visao.buscar("orcamento do trimestre", 10)
        self.assertTrue(achados)
        self.assertTrue(all(x["arquivo"].startswith(self.a + os.sep) for x in achados))
        st = visao.status()
        self.assertEqual(st["arquivos"], 1)
        self.assertEqual(st["trechos"], 1)

    def test_prefixo_parecido_nao_conta_como_dentro(self):
        # "/…/a" não pode casar com "/…/ab/…".
        parecida = os.path.join(self.base, "ab")
        os.makedirs(parecida)
        with open(os.path.join(parecida, "x.md"), "w", encoding="utf-8") as f:
            f.write("Texto de uma pasta de nome parecido que nao foi escolhida.\n")
        idx = _indexar(self.base, [self.a, parecida, self.b])
        visao = self._nova_visao([self.a])
        self.assertTrue(all(not x["arquivo"].startswith(parecida) for x in visao.buscar("pasta nome parecido", 10)))
        self.assertGreaterEqual(idx.status()["arquivos"], 3)

    def test_contagem_agrega_por_arquivo(self):
        visao = self._nova_visao([self.a, self.b])
        self.assertEqual(visao.status()["arquivos"], 2)


class VetoresNoFiltroTest(unittest.TestCase):
    def test_busca_por_vetor_respeita_as_pastas(self):
        with tempfile.TemporaryDirectory() as base:
            a, b = os.path.join(base, "a"), os.path.join(base, "b")
            for pasta, texto in ((a, "alpha beta gama delta"), (b, "alpha beta gama delta epsilon")):
                os.makedirs(pasta)
                with open(os.path.join(pasta, "n.md"), "w", encoding="utf-8") as f:
                    f.write(texto + "\n")
            idx = documentos.IndiceDocumentos(os.path.join(base, "idx"), [a, b], vetores_util.embed_falso, None)
            idx.indexar(segundo_plano=False)
            so_a = documentos.IndiceDocumentos(os.path.join(base, "idx"), [a], vetores_util.embed_falso, None)
            achados = so_a.buscar("alpha beta gama delta", 10)
            self.assertTrue(achados)
            self.assertTrue(all(x["arquivo"].startswith(a + os.sep) for x in achados))


if __name__ == "__main__":
    unittest.main()
