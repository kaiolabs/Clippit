#!/usr/bin/env python3
"""Testes P2: privacidade, busca híbrida, pastas e resiliência do índice."""

import os
import re
import sqlite3
import stat
import tempfile
import threading
import time
import unittest

from clippit_ia import busca_hibrida, documentos, redacao_documentos, vetores_util

SECRET = re.compile(r"/\.ssh/")


class CaminhoIndexavelTest(unittest.TestCase):
    def test_senhas_no_caminho(self):
        self.assertFalse(redacao_documentos.caminho_indexavel("/home/u/Documentos/senhas/lista.txt"))
        self.assertFalse(redacao_documentos.caminho_indexavel("notas/senhas.txt"))
        self.assertFalse(redacao_documentos.caminho_indexavel("notas/passwords.csv"))
        self.assertFalse(redacao_documentos.caminho_indexavel("notas/token-pessoal.txt"))
        self.assertFalse(redacao_documentos.caminho_indexavel("ssh/id_ed25519"))

    def test_chave_no_meio_preserva_receita_no_texto(self):
        sk = "".join(["sk", "-or-", "x" * 24])
        texto = f"Receita de bolo de fuba.\n\nChave: {sk}\n\nMais receita."
        limpo, ign = redacao_documentos.preparar_texto_para_trechos(texto)
        chunks = documentos.dividir_trechos(limpo)
        self.assertGreaterEqual(ign, 1)
        self.assertTrue(any("fuba" in c for c in chunks))
        self.assertFalse(any(sk in c for c in chunks))


class BuscaFtsTest(unittest.TestCase):
    def test_consulta_or_prefixo(self):
        q = busca_hibrida.consulta_fts5("quanto vai custar o marketing no trimestre?")
        self.assertIn("OR", q)
        self.assertIn('"marketing"*', q)


class IndicePrivacidadeBuscaTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.pasta = os.path.join(self.tmp.name, "pasta")
        os.makedirs(self.pasta)
        notas = os.path.join(self.pasta, "notas")
        os.makedirs(notas)
        with open(os.path.join(notas, "senhas.txt"), "w", encoding="utf-8") as f:
            f.write("gmail: minhasenha123")
        with open(os.path.join(self.pasta, "orcamento.md"), "w", encoding="utf-8") as f:
            f.write(
                "O orcamento de marketing do segundo trimestre e de quinze mil reais. "
                "Publicidade aprovada conforme reuniao."
            )
        self.base = os.path.join(self.tmp.name, "dados")

    def _idx(self, embed=None):
        fn = embed if embed is not None else vetores_util.embed_falso
        return documentos.IndiceDocumentos(self.base, [self.pasta], fn, SECRET)

    def test_armadilhas_nao_indexadas(self):
        for rel in (
            "notas/senhas.txt",
            ".env",
            "deploy.pem",
            "ssh/id_ed25519",
        ):
            caminho = os.path.join(self.pasta, rel)
            os.makedirs(os.path.dirname(caminho), exist_ok=True)
            with open(caminho, "w", encoding="utf-8") as f:
                f.write("secreto")
        idx = self._idx()
        idx.indexar(segundo_plano=False)
        with sqlite3.connect(idx.db_path) as con:
            paths = {r[0] for r in con.execute("SELECT path FROM arquivos")}
        self.assertNotIn(os.path.join(self.pasta, "notas/senhas.txt"), paths)
        self.assertTrue(any("orcamento" in p for p in paths))

    def test_busca_linguagem_natural(self):
        idx = self._idx(embed=lambda t: None)
        idx.indexar(segundo_plano=False)
        itens = idx.buscar("quanto vai custar o marketing no trimestre?", 8)
        self.assertTrue(itens)
        self.assertTrue(any("trimestre" in it["trecho"].lower() or "marketing" in it["trecho"].lower() for it in itens))

    def test_busca_publicidade_sem_embed(self):
        idx = self._idx(embed=lambda t: None)
        idx.indexar(segundo_plano=False)
        itens = idx.buscar("qual o valor aprovado para publicidade", 8)
        self.assertTrue(itens)

    def test_pasta_removida_nao_aparece(self):
        extra = os.path.join(self.tmp.name, "extra")
        os.makedirs(extra)
        with open(os.path.join(extra, "x.txt"), "w", encoding="utf-8") as f:
            f.write("texto so na pasta extra")
        idx = self._idx()
        idx.indexar(segundo_plano=False)
        idx2 = documentos.IndiceDocumentos(
            self.base, [self.pasta], vetores_util.embed_falso, SECRET
        )
        itens = idx2.buscar("texto so na pasta extra", 4)
        self.assertEqual(itens, [])

    def test_indice_apagado_recria(self):
        idx = self._idx()
        idx.indexar(segundo_plano=False)
        documentos._INDEX_POR_DIR.clear()
        os.remove(idx.db_path)
        idx2 = documentos.obter_indice(self.base, [self.pasta], vetores_util.embed_falso, SECRET)
        st = idx2.status()
        self.assertEqual(st["trechos"], 0)
        idx2.indexar(segundo_plano=False)
        self.assertGreater(idx2.status()["trechos"], 0)

    def test_status_nao_cria_pasta(self):
        data = os.path.join(self.tmp.name, "sem_docs")
        idx = documentos.IndiceDocumentos(
            os.path.join(data, "docs"), [self.pasta], vetores_util.embed_falso, SECRET
        )
        st = idx.status()
        self.assertEqual(st["trechos"], 0)
        self.assertFalse(os.path.isdir(os.path.join(data, "docs")))

    def test_documentos_status_desligado_sem_disco(self):
        data = os.path.join(self.tmp.name, "cfg_off")
        out = documentos.documentos_status(
            data, {"docs_ativo": "false"}, vetores_util.embed_falso, SECRET
        )
        self.assertFalse(out["ativo"])
        self.assertFalse(os.path.exists(os.path.join(data, "docs")))

    def test_indexar_uma_thread(self):
        idx = self._idx()
        chamadas = []
        liberar = threading.Event()
        orig = idx._indexar_corpo

        def preso():
            chamadas.append(1)
            # Segura a primeira indexação até o segundo pedido chegar (sem depender de sleep).
            liberar.wait(timeout=10)
            orig()

        idx._indexar_corpo = preso
        try:
            idx.indexar(segundo_plano=True)
            idx.indexar(segundo_plano=True)  # ignorado: já existe uma indexação em andamento
        finally:
            liberar.set()
            limite = time.monotonic() + 10
            while idx._indexando and time.monotonic() < limite:
                time.sleep(0.01)
        self.assertEqual(len(chamadas), 1)
        self.assertFalse(idx._indexando, "a indexação deveria ter terminado antes de apagar a pasta temporária")


class VetoresResilienciaTest(unittest.TestCase):
    def test_completar_vetores_apos_reabertura(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        pasta = os.path.join(tmp.name, "p")
        os.makedirs(pasta)
        with open(os.path.join(pasta, "a.txt"), "w", encoding="utf-8") as f:
            f.write("conteudo de teste para vetor")
        base = os.path.join(tmp.name, "d")
        idx = documentos.IndiceDocumentos(base, [pasta], vetores_util.embed_falso, SECRET)
        idx.indexar(segundo_plano=False)
        self.assertTrue(os.path.isfile(idx.vec_path))
        v1 = dict(idx._vetores)
        idx2 = documentos.IndiceDocumentos(base, [pasta], vetores_util.embed_falso, SECRET)
        idx2._vetores = {}
        idx2.indexar(segundo_plano=False)
        self.assertGreaterEqual(len(idx2._vetores), len(v1))


class ConsultaFts5UnitTest(unittest.TestCase):
    def test_termos_remove_stopwords(self):
        ts = busca_hibrida.termos("qual o valor aprovado para publicidade")
        self.assertIn("publicidade", ts)
        self.assertNotIn("para", ts)