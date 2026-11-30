import os
import tempfile
import time
import unittest
from unittest import mock

from clippit_ia.agente import arquivos

PNG = b"\x89PNG\r\n\x1a\n"


class ComPasta(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.pasta = os.path.realpath(tmp.name)

    def criar(self, nome: str, conteudo: bytes = PNG, *, mtime: float = None) -> str:
        caminho = os.path.join(self.pasta, nome)
        os.makedirs(os.path.dirname(caminho), exist_ok=True)
        with open(caminho, "wb") as f:
            f.write(conteudo)
        if mtime is not None:
            os.utime(caminho, (mtime, mtime))
        return caminho


class ArquivoTest(ComPasta):
    def test_imagem_existente(self):
        caminho = self.criar("praia.PNG")
        self.assertEqual(
            arquivos.arquivo(caminho, "gerado"),
            {"caminho": caminho, "nome": "praia.PNG", "tipo": "imagem", "acao": "gerado"},
        )

    def test_outros_arquivos_sao_atalho(self):
        self.assertEqual(arquivos.arquivo(self.criar("notas.txt", b"oi"), "criado")["tipo"], "arquivo")

    def test_caminho_normalizado_e_relativo_a_base(self):
        caminho = self.criar("sub/a.png")
        self.assertEqual(arquivos.arquivo("sub/../sub/./a.png", base=self.pasta)["caminho"], caminho)

    def test_til_vira_a_casa(self):
        caminho = self.criar("a.png")
        with mock.patch.dict(os.environ, {"HOME": self.pasta}):
            self.assertEqual(arquivos.arquivo("~/a.png")["caminho"], caminho)

    def test_o_que_nao_e_arquivo_comum_fica_de_fora(self):
        self.assertIsNone(arquivos.arquivo(os.path.join(self.pasta, "nao-existe.png")))
        self.assertIsNone(arquivos.arquivo(self.pasta))
        self.assertIsNone(arquivos.arquivo(""))
        self.assertIsNone(arquivos.arquivo("   "))

    def test_imagem_enorme_vira_atalho(self):
        caminho = self.criar("gigante.png", PNG * 4)
        with mock.patch.object(arquivos, "MAX_IMAGEM_BYTES", len(PNG)):
            self.assertEqual(arquivos.arquivo(caminho)["tipo"], "arquivo")


class DeMudancasTest(ComPasta):
    def test_criado_e_editado_entram_e_apagado_nao(self):
        novo, velho = self.criar("novo.txt", b"a"), self.criar("velho.txt", b"b")
        achados = arquivos.de_mudancas(
            [
                {"path": novo, "kind": {"type": "add"}},
                {"path": velho, "kind": {"type": "update"}},
                {"path": os.path.join(self.pasta, "apagado.txt"), "kind": {"type": "delete"}},
            ]
        )
        self.assertEqual([(a["caminho"], a["acao"]) for a in achados], [(novo, "criado"), (velho, "editado")])

    def test_renomeado_conta_pelo_destino(self):
        destino = self.criar("depois.txt", b"x")
        achados = arquivos.de_mudancas(
            [{"path": os.path.join(self.pasta, "antes.txt"), "kind": {"type": "update", "move_path": destino}}]
        )
        self.assertEqual([a["caminho"] for a in achados], [destino])

    def test_relativo_a_base_e_forma_antiga_do_kind(self):
        caminho = self.criar("a.txt", b"x")
        achados = arquivos.de_mudancas([{"path": "a.txt", "kind": "add"}], base=self.pasta)
        self.assertEqual([(a["caminho"], a["acao"]) for a in achados], [(caminho, "criado")])

    def test_ignora_lixo_e_arquivo_que_nao_existe(self):
        self.assertEqual(arquivos.de_mudancas(None), [])
        self.assertEqual(arquivos.de_mudancas(["a.txt", None, {"kind": {"type": "add"}}]), [])
        self.assertEqual(arquivos.de_mudancas([{"path": "/nao/existe.txt", "kind": {"type": "add"}}]), [])


class DoTextoTest(ComPasta):
    def do_texto(self, texto: str):
        return arquivos.do_texto(texto, desde=time.time() - 1, base=self.pasta)

    def test_imagem_markdown_sem_alvo_vira_so_o_alt(self):
        # O que o Codex mandou de verdade depois de gerar uma imagem.
        self.assertEqual(self.do_texto("![Círculo vermelho](https://)"), ("Círculo vermelho", []))
        self.assertEqual(self.do_texto("a ![](https://) b"), ("a  b", []))

    def test_imagem_da_web_fica_como_esta(self):
        md = "![logo](https://exemplo.com/logo.png)"
        self.assertEqual(self.do_texto(md), (md, []))

    def test_imagem_local_nova_vira_arquivo_e_o_texto_perde_o_markdown(self):
        caminho = self.criar("praia.png")
        texto, achados = self.do_texto(f"Veja: ![praia]({caminho})")
        self.assertEqual(texto, "Veja: praia")
        self.assertEqual([(a["caminho"], a["tipo"], a["acao"]) for a in achados], [(caminho, "imagem", "gerado")])

    def test_alvo_file_url_com_percent_encoding(self):
        caminho = self.criar("minha praia.png")
        texto, achados = self.do_texto(f"![x](file://{caminho.replace(' ', '%20')})")
        self.assertEqual(texto, "x")
        self.assertEqual([a["caminho"] for a in achados], [caminho])

    def test_caminho_citado_no_texto_entra_sem_mexer_no_texto(self):
        solta, com_espaco = self.criar("a.png"), self.criar("uma pasta/b.webp")
        texto = f"Salvei em {solta}, e também em `{com_espaco}`."
        self.assertEqual(self.do_texto(texto), (texto, [mock.ANY, mock.ANY]))
        self.assertEqual({a["caminho"] for a in self.do_texto(texto)[1]}, {solta, com_espaco})

    def test_pontuacao_da_frase_nao_entra_no_caminho(self):
        caminho = self.criar("praia.png")
        for texto in (f"Salvei em {caminho}.", f"(veja {caminho})", f"Arquivo: {caminho}!", f"{caminho}?", f'"{caminho}"'):
            with self.subTest(texto=texto):
                self.assertEqual([a["caminho"] for a in self.do_texto(texto)[1]], [caminho])

    def test_so_imagens_escritas_neste_turno(self):
        antiga = self.criar("antiga.png", mtime=1)
        nao_imagem = self.criar("notas.txt", b"x")
        self.assertEqual(self.do_texto(f"{antiga} {nao_imagem} /nao/existe.png"), (mock.ANY, []))

    def test_mesma_imagem_citada_duas_vezes_entra_uma_vez(self):
        caminho = self.criar("a.png")
        _, achados = self.do_texto(f"![a]({caminho}) {caminho}")
        self.assertEqual(len(achados), 1)

    def test_limite_de_imagens_do_texto(self):
        caminhos = [self.criar(f"{i}.png") for i in range(arquivos._MAX_DO_TEXTO + 2)]
        _, achados = self.do_texto(" ".join(caminhos))
        self.assertEqual([a["caminho"] for a in achados], caminhos[: arquivos._MAX_DO_TEXTO])

    def test_texto_vazio(self):
        self.assertEqual(arquivos.do_texto("", desde=0), ("", []))
        self.assertEqual(arquivos.do_texto(None, desde=0), ("", []))


class PassoImagensTest(unittest.TestCase):
    def test_uma_imagem(self):
        img = {"caminho": "/tmp/a.png", "nome": "a.png", "tipo": "imagem", "acao": "gerado"}
        passo = arquivos.passo_imagens([img])
        self.assertEqual((passo["ferramenta"], passo["titulo"], passo["detalhe"]), ("imagem", "Imagem salva", "a.png"))
        self.assertEqual((passo["estado"], passo["arquivos"]), ("feito", [img]))

    def test_varias_imagens(self):
        imgs = [{"caminho": f"/tmp/{n}.png", "nome": f"{n}.png", "tipo": "imagem", "acao": "gerado"} for n in "ab"]
        passo = arquivos.passo_imagens(imgs)
        self.assertEqual((passo["titulo"], passo["detalhe"]), ("Imagens salvas", "a.png, b.png"))


if __name__ == "__main__":
    unittest.main()
