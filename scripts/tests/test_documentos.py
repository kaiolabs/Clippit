#!/usr/bin/env python3
"""Testes do índice de documentos locais."""

import os
import re
import stat
import tempfile
import unittest
from unittest import mock

from clippit_ia import documentos, redacao_documentos, vetores_util

SECRET = re.compile(r"/\.ssh/")


class ExtracaoTest(unittest.TestCase):
    def test_txt_e_chunk(self):
        t, m = documentos.extrair_texto_arquivo(__file__)
        self.assertTrue(len(t) > 10)
        self.assertIsNone(m)
        chunks = documentos.dividir_trechos("A" * 50 + "\n\n" + "B" * 900)
        self.assertGreater(len(chunks), 1)

    def test_html_simples(self):
        html = b"<html><body><p>Ola <b>mundo</b></p></body></html>"
        self.assertIn("Ola", documentos.extrair_html(html))

    def test_json_md(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        pasta = tmp.name
        p = os.path.join(pasta, "n.md")
        with open(p, "w", encoding="utf-8") as f:
            f.write("# Titulo\n\nParagrafo sobre financas.")
        texto, _ = documentos.extrair_texto_arquivo(p)
        self.assertIn("financas", texto)


class RedacaoTest(unittest.TestCase):
    def test_trecho_aws_runtime(self):
        chave = "".join(["AK", "IA", "0123456789ABCDEX"])
        self.assertTrue(redacao_documentos.trecho_tem_segredo(f"export AWS={chave}"))

    def test_arquivo_env_ignorado(self):
        self.assertFalse(redacao_documentos.arquivo_indexavel(".env"))
        self.assertFalse(redacao_documentos.arquivo_indexavel(".env.local"))


class IndiceDocumentosTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.pasta = os.path.join(self.tmp.name, "docs")
        os.makedirs(self.pasta)
        with open(os.path.join(self.pasta, "a.txt"), "w", encoding="utf-8") as f:
            f.write("A receita secreta de bolo de fuba tem ingredientes especiais.")
        with open(os.path.join(self.pasta, "b.txt"), "w", encoding="utf-8") as f:
            f.write("Documentacao do projeto Clippit em Python.")
        self.base = os.path.join(self.tmp.name, "indice")
        self.cfg = {"docs_ativo": "true", "docs_pastas": self.pasta}

    def test_indexar_buscar_secret(self):
        ssh = os.path.join(self.pasta, ".ssh", "x.txt")
        os.makedirs(os.path.dirname(ssh))
        with open(ssh, "w", encoding="utf-8") as f:
            f.write("nao indexar")
        idx = documentos.IndiceDocumentos(self.base, [self.pasta], vetores_util.embed_falso, SECRET)
        idx.indexar(segundo_plano=False)
        st = idx.status()
        self.assertGreaterEqual(st["trechos"], 2)
        itens = idx.buscar("fuba bolo", 4)
        self.assertTrue(any("fuba" in it["trecho"] for it in itens))

    def test_trecho_com_chave_nao_indexa(self):
        chave = "".join(["AK", "IA", "9876543210ZYXWVU"])
        with open(os.path.join(self.pasta, "c.txt"), "w", encoding="utf-8") as f:
            f.write(f"Chave: {chave}\n\nReceita publica de bolo.")
        idx = documentos.IndiceDocumentos(self.base, [self.pasta], vetores_util.embed_falso, SECRET)
        idx.indexar(segundo_plano=False)
        st = idx.status()
        self.assertGreaterEqual(st.get("trechos_ignorados", 0), 1)
        with open(os.path.join(self.base, "vetores-trechos.json")) as f:
            self.assertNotIn(chave, f.read())

    def test_indice_modo_600(self):
        idx = documentos.IndiceDocumentos(self.base, [self.pasta], vetores_util.embed_falso, SECRET)
        idx.indexar(segundo_plano=False)
        self.assertEqual(stat.S_IMODE(os.stat(idx.db_path).st_mode), 0o600)
        self.assertEqual(stat.S_IMODE(os.stat(idx.vec_path).st_mode), 0o600)

    def test_fora_das_pastas(self):
        fora = os.path.join(self.tmp.name, "fora.txt")
        with open(fora, "w", encoding="utf-8") as f:
            f.write("isolado")
        self.assertFalse(documentos._dentro_pastas(fora, [self.pasta]))

    def test_prompt_obriga_trechos(self):
        idx = documentos.IndiceDocumentos(self.base, [self.pasta], vetores_util.embed_falso, SECRET)
        msgs = idx.montar_prompt("Qual bolo?", [{"arquivo": "/a", "trecho": "bolo fuba"}])
        self.assertIn("SOMENTE", msgs[0]["content"])
        self.assertIn("Não encontrei", msgs[0]["content"])

    def test_perguntar_sem_ia(self):
        out = documentos.documentos_perguntar(
            self.tmp.name, self.cfg, "oi", vetores_util.embed_falso, SECRET,
            ia_ligada=False, completar_chat=lambda m: "x",
            meta_chat=lambda: ("IA local", False),
        )
        self.assertIn("desligada", out["resposta"])
        self.assertIn("modelo", out)

    def test_perguntar_mock_chat(self):
        documentos.obter_indice(self.tmp.name, [self.pasta], vetores_util.embed_falso, SECRET).indexar(segundo_plano=False)
        out = documentos.documentos_perguntar(
            self.tmp.name, self.cfg, "bolo fuba",
            vetores_util.embed_falso, SECRET,
            ia_ligada=True,
            completar_chat=lambda m: "Resposta [1]",
            meta_chat=lambda: ("IA local", False),
        )
        self.assertTrue(out["fontes"])
        self.assertIn("Resposta", out["resposta"])
        self.assertEqual(out["modelo"], "IA local")
        self.assertFalse(out["nuvem"])


class RotaHandlerTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        from tests.test_correct_status import carregar_correct

        cls.correct = carregar_correct()

    def test_status_desligado(self):
        out = self.correct.rota_documentos_status({}, {"docs_ativo": "false"})
        self.assertFalse(out["ativo"])