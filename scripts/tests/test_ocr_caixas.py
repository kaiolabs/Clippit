#!/usr/bin/env python3
"""--ocr-caixas: as palavras de um print com a posição de cada uma, na escala da imagem original.

O Tesseract e o ImageMagick são falsos (`ocr_falso`): o que importa aqui é a conta da escala (o OCR lê uma imagem
preparada, maior), o agrupamento em linhas e o que se descarta."""

import json
import os
import subprocess
import unittest
from unittest import mock

from tests.ocr_falso import Programas, tsv
from tests.test_correct_status import SCRIPTS, carregar_correct

CORRETOR = os.path.join(SCRIPTS, "clippit-correct")

# Uma tela de 200 x 100 lida a 2x (400 x 200): "maria@exemplo.com R$" numa linha, "vazio?" em outra e um ruído.
PALAVRAS = [
    (1, 1, 1, 20, 40, 140, 30, 96.5, "maria@exemplo.com"),
    (1, 1, 1, 180, 42, 100, 28, 91.0, "R$"),
    (2, 1, 1, 40, 120, 60, 24, 10.0, "ruido"),
    (2, 1, 1, 120, 120, 60, 24, 88, "vazio?"),
]


class OcrCaixasTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.correct = carregar_correct()

    def ler(self, programas, imagem="/tmp/x.png"):
        with mock.patch.dict(os.environ, programas.ambiente), \
                mock.patch.object(self.correct, "RUN_DIR", programas.pasta), \
                mock.patch.object(self.correct, "CONFIG_DIR", programas.pasta):
            return self.correct.ocr_caixas(imagem)

    def programas(self, **kw):
        kw.setdefault("saida_tsv", tsv(PALAVRAS))
        p = Programas(**kw)
        self.addCleanup(p.limpar)
        return p

    def test_posicoes_voltam_para_a_escala_da_imagem_original(self):
        dados = self.ler(self.programas())
        self.assertEqual((dados["largura"], dados["altura"]), (200, 100))
        primeira, segunda = dados["linhas"]
        maria, valor = primeira["palavras"]
        self.assertEqual((maria["x"], maria["y"], maria["largura"], maria["altura"]), (10, 20, 70, 15))
        self.assertEqual((valor["x"], valor["y"], valor["largura"], valor["altura"]), (90, 21, 50, 14))
        self.assertEqual(maria["texto"], "maria@exemplo.com")
        self.assertEqual(maria["confianca"], 96.5)
        # A linha é a união das palavras, na ordem em que aparecem.
        self.assertEqual(primeira["texto"], "maria@exemplo.com R$")
        self.assertEqual((primeira["x"], primeira["y"], primeira["largura"], primeira["altura"]), (10, 20, 130, 15))
        self.assertEqual(segunda["texto"], "vazio?")
        self.assertEqual((segunda["x"], segunda["y"]), (60, 60))

    def test_ruido_de_baixa_confianca_e_palavra_vazia_ficam_de_fora(self):
        vazia = (3, 1, 1, 10, 10, 30, 10, 99, "   ")
        dados = self.ler(self.programas(saida_tsv=tsv(PALAVRAS + [vazia])))
        textos = [p["texto"] for ln in dados["linhas"] for p in ln["palavras"]]
        self.assertNotIn("ruido", textos)
        self.assertEqual(textos, ["maria@exemplo.com", "R$", "vazio?"])

    def test_linhas_vem_de_cima_para_baixo(self):
        embaixo = (1, 1, 1, 20, 150, 40, 20, 90, "embaixo")
        em_cima = (2, 1, 1, 20, 10, 40, 20, 90, "emcima")
        dados = self.ler(self.programas(saida_tsv=tsv([embaixo, em_cima])))
        self.assertEqual([ln["texto"] for ln in dados["linhas"]], ["emcima", "embaixo"])

    def test_imagem_escura_e_invertida_e_a_clara_nao(self):
        escura = self.programas(info="0.2 200 100")
        self.ler(escura)
        convertendo = [c for c in escura.chamadas("convert") if "info:" not in c]
        self.assertEqual(len(convertendo), 1)
        self.assertIn("-negate", convertendo[0])
        self.assertIn("-resize 200%", convertendo[0])
        clara = self.programas(info="0.9 200 100")
        self.ler(clara)
        convertendo = [c for c in clara.chamadas("convert") if "info:" not in c]
        self.assertNotIn("-negate", convertendo[0])
        self.assertIn("-resize 200%", convertendo[0])

    def test_a_razao_vem_da_imagem_lida_e_nao_de_um_2_fixo(self):
        # O ImageMagick que arredonda: 101 px de largura viram 202, mas a conta usa o que o Tesseract leu de fato.
        palavras = [(1, 1, 1, 150, 60, 60, 30, 90, "tres")]
        dados = self.ler(self.programas(info="0.9 100 50", saida_tsv=tsv(palavras, pagina=(300, 150))))
        palavra = dados["linhas"][0]["palavras"][0]
        self.assertEqual((palavra["x"], palavra["y"], palavra["largura"], palavra["altura"]), (50, 20, 20, 10),
                         "razão 3, não 2")

    def test_sem_imageMagick_le_a_imagem_como_esta(self):
        sem = self.programas(com_convert=False, saida_tsv=tsv(PALAVRAS, pagina=(200, 100)))
        dados = self.ler(sem)
        self.assertEqual((dados["largura"], dados["altura"]), (200, 100))
        maria = dados["linhas"][0]["palavras"][0]
        self.assertEqual((maria["x"], maria["y"], maria["largura"], maria["altura"]), (20, 40, 140, 30))
        # E o Tesseract recebeu a imagem original, não uma preparada.
        self.assertIn("/tmp/x.png", sem.chamadas("tesseract")[0])

    def test_caixa_que_passa_da_borda_e_cortada_na_imagem(self):
        fora = [(1, 1, 1, 380, 190, 100, 40, 90, "borda")]
        dados = self.ler(self.programas(saida_tsv=tsv(fora)))
        p = dados["linhas"][0]["palavras"][0]
        self.assertEqual((p["x"], p["y"], p["largura"], p["altura"]), (190, 95, 10, 5))

    def test_usa_o_modo_de_texto_espalhado_e_os_idiomas_da_configuracao(self):
        programas = self.programas()
        with open(os.path.join(programas.pasta, "config.toml"), "w", encoding="utf-8") as f:
            f.write('[ocr]\nlanguages = "deu+eng"\n')
        self.ler(programas)
        (chamada,) = programas.chamadas("tesseract")
        self.assertIn("--psm 11", chamada)
        self.assertIn("-l deu+eng", chamada)
        self.assertTrue(chamada.endswith("tsv"))

    def test_nao_deixa_a_imagem_preparada_para_tras(self):
        programas = self.programas()
        self.ler(programas)
        self.assertEqual([n for n in os.listdir(programas.pasta) if n.startswith("ocr-caixas-")], [])

    def test_tesseract_que_falha_explica_o_que_fazer(self):
        sem_idioma = self.programas(erro="Error opening data file por.traineddata\nCould not find language")
        with self.assertRaisesRegex(RuntimeError, "pacotes de idioma"):
            self.ler(sem_idioma)
        self.assertEqual([n for n in os.listdir(sem_idioma.pasta) if n.startswith("ocr-caixas-")], [])

    def test_sem_tesseract_diz_para_instalar(self):
        sem = self.programas(com_tesseract=False)
        with self.assertRaisesRegex(RuntimeError, "Tesseract não está instalado"):
            self.ler(sem)

    def test_pagina_vazia_nao_tem_linhas(self):
        dados = self.ler(self.programas(saida_tsv=tsv([])))
        self.assertEqual(dados["linhas"], [])


class OcrCaixasCliTest(unittest.TestCase):
    def executar(self, programas, *args):
        env = dict(programas.ambiente, HOME=programas.pasta, XDG_CONFIG_HOME=os.path.join(programas.pasta, "c"),
                   XDG_DATA_HOME=os.path.join(programas.pasta, "d"), XDG_RUNTIME_DIR=os.path.join(programas.pasta, "r"))
        os.makedirs(env["XDG_RUNTIME_DIR"], mode=0o700, exist_ok=True)
        return subprocess.run([os.path.realpath(os.sys.executable), "-I", CORRETOR, *args],
                              capture_output=True, text=True, env=env, timeout=30, check=False)

    def test_imprime_json_com_as_caixas(self):
        programas = Programas(saida_tsv=tsv(PALAVRAS))
        self.addCleanup(programas.limpar)
        r = self.executar(programas, "--ocr-caixas", os.path.join(programas.pasta, "x.png"))
        self.assertEqual(r.returncode, 0, r.stderr)
        dados = json.loads(r.stdout)
        self.assertEqual(dados["linhas"][0]["palavras"][0]["texto"], "maria@exemplo.com")
        self.assertEqual(dados["linhas"][0]["palavras"][0]["x"], 10)

    def test_o_caminho_com_hifen_na_frente_nao_vira_opcao(self):
        programas = Programas(saida_tsv=tsv(PALAVRAS))
        self.addCleanup(programas.limpar)
        r = self.executar(programas, "--ocr-caixas", "-estranho.png")
        self.assertEqual(r.returncode, 0, r.stderr)
        # O caminho vai por inteiro, sem hífen na frente, para o ImageMagick e para o Tesseract.
        for chamada in programas.chamadas("tesseract") + programas.chamadas("convert"):
            self.assertNotRegex(chamada, r"^-estranho")

    def test_sem_tesseract_sai_com_2_e_explica(self):
        programas = Programas(com_tesseract=False)
        self.addCleanup(programas.limpar)
        r = self.executar(programas, "--ocr-caixas", os.path.join(programas.pasta, "x.png"))
        self.assertEqual(r.returncode, 2, r.stderr)
        self.assertIn("Tesseract", r.stderr)
        self.assertEqual(r.stdout, "")


if __name__ == "__main__":
    unittest.main()
