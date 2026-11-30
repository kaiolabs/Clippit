#!/usr/bin/env python3
"""Testes do índice de documentos locais."""

import os
import re
import stat
import tempfile
import unittest
import zipfile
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


class DocumentosEmZipTest(unittest.TestCase):
    """docx/odt/epub: lê o texto, mas recusa o que descomprime além do limite (zip bomb)."""

    NS_W = "http://schemas.openxmlformats.org/wordprocessingml/2006/main"

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.pasta = tmp.name

    def _zip(self, nome, partes):
        caminho = os.path.join(self.pasta, nome)
        with zipfile.ZipFile(caminho, "w", zipfile.ZIP_DEFLATED) as z:
            for parte, conteudo in partes.items():
                z.writestr(parte, conteudo)
        return caminho

    def _docx(self, nome, repeticoes):
        corpo = "<w:p><w:r><w:t>palavra</w:t></w:r></w:p>" * repeticoes
        xml = f'<w:document xmlns:w="{self.NS_W}"><w:body>{corpo}</w:body></w:document>'
        return self._zip(nome, {"word/document.xml": xml})

    def test_docx_odt_e_epub_normais_continuam_lendo(self):
        docx = self._docx("a.docx", 3)
        texto, motivo = documentos.extrair_texto_arquivo(docx)
        self.assertIsNone(motivo)
        self.assertEqual(texto.split(), ["palavra"] * 3)

        odt = self._zip(
            "a.odt",
            {"content.xml": "<office:document-content xmlns:office='o'><p>ola mundo</p></office:document-content>"},
        )
        texto, motivo = documentos.extrair_texto_arquivo(odt)
        self.assertIsNone(motivo)
        self.assertIn("ola mundo", texto)

        epub = self._zip("a.epub", {"c1.xhtml": "<html><body><p>capitulo um</p></body></html>"})
        texto, motivo = documentos.extrair_texto_arquivo(epub)
        self.assertIsNone(motivo)
        self.assertIn("capitulo um", texto)

    def test_docx_que_descomprime_alem_do_limite_e_recusado(self):
        docx = self._docx("bomba.docx", 400)  # ~17 KB de XML, poucas centenas de bytes no zip
        self.assertLess(os.path.getsize(docx), 1024)
        with mock.patch.object(documentos, "_MAX_TEXTO_ARQUIVO", 2048):
            texto, motivo = documentos.extrair_texto_arquivo(docx)
        self.assertEqual((texto, motivo), ("", "muito_grande"))

    def test_odt_que_descomprime_alem_do_limite_e_recusado(self):
        xml = "<c xmlns:o='o'>" + "<p>texto repetido</p>" * 400 + "</c>"
        odt = self._zip("bomba.odt", {"content.xml": xml})
        with mock.patch.object(documentos, "_MAX_TEXTO_ARQUIVO", 2048):
            texto, motivo = documentos.extrair_texto_arquivo(odt)
        self.assertEqual((texto, motivo), ("", "muito_grande"))

    def test_epub_respeita_o_limite_de_cada_parte_e_o_total(self):
        parte = "<html><body>" + "<p>linha de livro</p>" * 60 + "</body></html>"  # ~1,2 KB
        epub = self._zip("livro.epub", {f"c{i}.xhtml": parte for i in range(4)})
        # Cada parte cabe, e a soma também.
        with mock.patch.object(documentos, "_MAX_TEXTO_ARQUIVO", 2048), mock.patch.object(
            documentos, "_MAX_TOTAL_ZIP", 8192
        ):
            texto, motivo = documentos.extrair_texto_arquivo(epub)
        self.assertIsNone(motivo)
        self.assertEqual(texto.count("linha de livro"), 240)
        # Cada parte cabe, mas a soma passa do total: o livro inteiro é recusado.
        with mock.patch.object(documentos, "_MAX_TEXTO_ARQUIVO", 2048), mock.patch.object(
            documentos, "_MAX_TOTAL_ZIP", 3000
        ):
            self.assertEqual(documentos.extrair_texto_arquivo(epub), ("", "muito_grande"))
        # Uma única parte maior que o limite por parte.
        with mock.patch.object(documentos, "_MAX_TEXTO_ARQUIVO", 1000):
            self.assertEqual(documentos.extrair_texto_arquivo(epub), ("", "muito_grande"))

    def test_arquivo_que_nao_e_zip_continua_sem_texto_e_sem_erro(self):
        quebrado = os.path.join(self.pasta, "quebrado.docx")
        with open(quebrado, "wb") as f:
            f.write(b"isto nao e um zip")
        self.assertEqual(documentos.extrair_texto_arquivo(quebrado), ("", None))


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