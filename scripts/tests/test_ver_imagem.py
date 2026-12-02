#!/usr/bin/env python3
"""--ver-imagem e --ver-imagem-destino: perguntar à IA sobre uma captura de tela.

Três camadas: as funções com um cliente de IA falso (o que vai na pergunta e quando se recusa), o cliente de linha
de comando com o servidor falso (o que ele confere antes de enviar) e, de ponta a ponta, o servidor de verdade
(outro processo) falando com uma nuvem falsa e um Tesseract falso."""

import base64
import io
import json
import os
import tempfile
import unittest
import urllib.error
import urllib.request
from types import SimpleNamespace
from unittest import mock

from tests import test_clippit_correct as base
from tests.ocr_falso import Programas
from tests.servidor_falso import erro_resp
from tests.test_correct_status import carregar_correct

PNG = b"\x89PNG\r\n\x1a\n" + bytes(range(32))
JPEG = b"\xff\xd8\xff\xe0" + bytes(range(32))
WEBP = b"RIFF\x24\x00\x00\x00WEBP" + bytes(range(32))


class IAFalsa:
    """O que `ver_imagem` e `destino_ver_imagem` usam do cliente de IA, sem provedor nenhum por trás."""

    def __init__(self, correct, local=True, visao=False, nuvem_ligada=True, resposta="É uma tabela de clientes.",
                 valido=True, modelo="modelo-a"):
        self.local, self.visao, self.resposta, self.valido = local, visao, resposta, valido
        self.preparadas, self.pedidos = [], []
        capacidades = {"visao": visao}
        self.provedor = SimpleNamespace(id="nuvem", nome="Nuvem Falsa", nuvem=not local,
                                        capacidade=lambda nome, padrao=False: capacidades.get(nome, padrao))
        self.modelo = modelo
        erros = correct.ia_erros
        ligada = nuvem_ligada

        class Guarda:
            def exigir_nuvem(self, provedor):
                if provedor.nuvem and not ligada:
                    raise erros.ErroNuvemDesligada("A nuvem está desligada: nada sai do seu computador.",
                                                   provedor=provedor.id)

        self.guarda = Guarda()

    def alvo(self, tarefa):
        return SimpleNamespace(local=self.local, provedor=self.provedor, modelo=self.modelo)

    def eh_local(self, tarefa):
        return self.local

    def tem_visao(self, tarefa):
        return self.visao

    def preparar(self, tarefa):
        self.preparadas.append(tarefa)

    def rotulo(self, tarefa):
        if not self.valido:
            return {"valido": False, "local": False, "nuvem": True, "provedor": "", "modelo": "xpto:abc",
                    "curto": "xpto:abc"}
        if self.local:
            return {"valido": True, "local": True, "nuvem": False, "provedor": "IA local", "modelo": self.modelo,
                    "curto": "IA local"}
        return {"valido": True, "local": False, "nuvem": True, "provedor": self.provedor.nome, "modelo": self.modelo,
                "curto": f"{self.provedor.nome} · {self.modelo}"}

    def completar(self, tarefa, corpo, **argumentos):
        self.pedidos.append((tarefa, corpo, argumentos))
        return {"content": self.resposta}


class Ambiente(unittest.TestCase):
    """Um servidor sem estado: configuração, pasta de execução e imagens numa pasta temporária."""

    @classmethod
    def setUpClass(cls):
        cls.correct = carregar_correct()

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.pasta = self.tmp.name
        self.conf = os.path.join(self.pasta, "conf")
        self.run = os.path.join(self.pasta, "run")
        os.makedirs(self.conf)
        self.trocar(self.correct, "CONFIG_DIR", self.conf)
        self.trocar(self.correct, "RUN_DIR", self.run)
        self.imagem = self.escrever("captura.png", PNG)

    def trocar(self, alvo, nome, valor):
        patcher = mock.patch.object(alvo, nome, valor)
        patcher.start()
        self.addCleanup(patcher.stop)
        return valor

    def escrever(self, nome, dados):
        caminho = os.path.join(self.pasta, nome)
        with open(caminho, "wb") as f:
            f.write(dados)
        return caminho

    def configurar(self, **chaves):
        with open(os.path.join(self.conf, "corretor.conf"), "w", encoding="utf-8") as f:
            f.write("".join(f"{k} = {v}\n" for k, v in chaves.items()))

    def ia(self, **kw):
        ia = IAFalsa(self.correct, **kw)
        self.trocar(self.correct, "IA", ia)
        return ia


class ImagemValidaTest(Ambiente):
    def test_aceita_png_jpeg_e_webp_e_devolve_o_caminho_real(self):
        for nome, dados in (("a.png", PNG), ("b.jpg", JPEG), ("c.webp", WEBP)):
            caminho = self.escrever(nome, dados)
            self.assertEqual(self.correct.imagem_valida(caminho), os.path.realpath(caminho))

    def test_segue_o_link_e_entrega_o_arquivo_de_verdade(self):
        link = os.path.join(self.pasta, "link.png")
        os.symlink(self.imagem, link)
        self.assertEqual(self.correct.imagem_valida(link), os.path.realpath(self.imagem))

    def test_expande_o_til(self):
        with mock.patch.dict(os.environ, {"HOME": self.pasta}):
            self.assertEqual(self.correct.imagem_valida("~/captura.png"), os.path.realpath(self.imagem))

    def test_o_que_nao_e_imagem_nao_e_lido(self):
        for nome, dados in (("senha.txt", b"usuario=maria\nsenha=1234\n" * 3), ("falso.png", b"isso nao e um PNG")):
            with self.assertRaisesRegex(self.correct.PedidoRecusado, "não é uma imagem"):
                self.correct.imagem_valida(self.escrever(nome, dados))

    def test_nao_achar_a_imagem_diz_isso(self):
        vazio = self.escrever("vazio.png", b"")
        for caminho in (vazio, os.path.join(self.pasta, "sumiu.png"), self.pasta, "", None):
            with self.assertRaisesRegex(self.correct.PedidoRecusado, "Não achei a imagem"):
                self.correct.imagem_valida(caminho)

    def test_imagem_grande_demais_e_recusada(self):
        self.trocar(self.correct, "VER_IMAGEM_MAX_BYTES", 16)
        with self.assertRaisesRegex(self.correct.PedidoRecusado, "grande demais"):
            self.correct.imagem_valida(self.imagem)


class ImagemEmBase64Test(Ambiente):
    def com_programas(self, **kw):
        programas = Programas(**kw)
        self.addCleanup(programas.limpar)
        patcher = mock.patch.dict(os.environ, programas.ambiente)
        patcher.start()
        self.addCleanup(patcher.stop)
        return programas

    def test_reduz_com_o_imagemagick_ate_o_lado_pedido(self):
        programas = self.com_programas(saida_convert="PNG-REDUZIDO")
        self.assertEqual(base64.b64decode(self.correct._imagem_em_base64(self.imagem, 1280)), b"PNG-REDUZIDO")
        (chamada,) = programas.chamadas("convert")
        self.assertIn("-resize 1280x1280>", chamada)
        self.assertTrue(chamada.startswith(self.imagem))

    def test_nao_deixa_a_imagem_reduzida_para_tras(self):
        self.com_programas(saida_convert="PNG-REDUZIDO")
        self.correct._imagem_em_base64(self.imagem, 1600)
        self.assertEqual(os.listdir(self.run), [])

    def test_sem_imagemagick_vai_a_original_se_for_pequena(self):
        self.com_programas(com_convert=False)
        self.assertEqual(base64.b64decode(self.correct._imagem_em_base64(self.imagem, 1280)), PNG)

    def test_imagemagick_que_falha_tambem_cai_na_original(self):
        self.com_programas(convert_falha=True)
        self.assertEqual(base64.b64decode(self.correct._imagem_em_base64(self.imagem, 1280)), PNG)
        self.assertEqual(os.listdir(self.run), [])

    def test_sem_imagemagick_a_imagem_grande_nao_vai(self):
        self.com_programas(com_convert=False)
        grande = self.escrever("grande.png", PNG + b"\x00" * (3 * 1024 * 1024))
        with self.assertRaisesRegex(self.correct.PedidoRecusado, "ImageMagick"):
            self.correct._imagem_em_base64(grande, 1280)


class VisaoLocalPossivelTest(Ambiente):
    def cfg(self, **extras):
        return {"model": "", "model_gpu": "/modelos/Qwen-4B.gguf", **extras}

    def possivel(self, cfg, nvidia, mmproj):
        self.trocar(self.correct, "nvidia_state", lambda: nvidia)
        self.trocar(self.correct, "mmproj_for", lambda modelo: mmproj)
        self.trocar(self.correct, "model_for", lambda tarefa: None)
        return self.correct.visao_local_possivel(cfg)

    def test_precisa_de_placa_nvidia_e_do_arquivo_de_visao(self):
        mmproj = self.escrever("mmproj.gguf", b"x")
        self.assertTrue(self.possivel(self.cfg(), nvidia=(0, 8000), mmproj=mmproj))
        self.assertFalse(self.possivel(self.cfg(), nvidia=None, mmproj=mmproj))
        self.assertFalse(self.possivel(self.cfg(), nvidia=(0, 8000), mmproj=os.path.join(self.pasta, "nao-tem.gguf")))

    def test_a_chave_visao_desliga(self):
        mmproj = self.escrever("mmproj.gguf", b"x")
        self.assertFalse(self.possivel(self.cfg(visao="false"), nvidia=(0, 8000), mmproj=mmproj))
        self.assertTrue(self.possivel(self.cfg(visao="true"), nvidia=(0, 8000), mmproj=mmproj))


class DestinoTest(Ambiente):
    def destino(self):
        return self.correct.destino_ver_imagem()

    def test_ia_desligada_nao_envia(self):
        self.ia()
        for chaves in ({"ia": "false"}, {"ia_chat": "false"}):
            self.configurar(**chaves)
            destino = self.destino()
            self.assertFalse(destino["pode_enviar"])
            self.assertEqual(destino["aviso"], self.correct.AI_OFF_MSG)
            self.assertEqual(destino["provedor"], "")

    def test_modelo_que_nao_existe_diz_qual_e(self):
        self.ia(valido=False)
        destino = self.destino()
        self.assertFalse(destino["pode_enviar"])
        self.assertIn("xpto:abc", destino["aviso"])
        self.assertIn("não existe", destino["aviso"])

    def test_modelo_local_responde_neste_computador(self):
        self.ia(local=True)
        for visao in (True, False):
            self.trocar(self.correct, "visao_local_possivel", lambda cfg, v=visao: v)
            destino = self.destino()
            self.assertTrue(destino["pode_enviar"])
            self.assertEqual((destino["local"], destino["nuvem"], destino["provedor"]), (True, False, "IA local"))
            self.assertEqual(destino["visao"], visao)
            self.assertEqual(destino["aviso"], "")

    def test_nuvem_ligada_diz_para_onde_vai_e_se_ela_enxerga(self):
        for visao in (True, False):
            self.ia(local=False, visao=visao, nuvem_ligada=True)
            destino = self.destino()
            self.assertTrue(destino["pode_enviar"])
            self.assertEqual((destino["local"], destino["nuvem"]), (False, True))
            self.assertEqual((destino["provedor"], destino["modelo"]), ("Nuvem Falsa", "modelo-a"))
            self.assertEqual(destino["visao"], visao)

    def test_nuvem_desligada_nao_envia_e_explica(self):
        self.ia(local=False, visao=True, nuvem_ligada=False)
        destino = self.destino()
        self.assertFalse(destino["pode_enviar"])
        self.assertIn("nuvem está desligada", destino["aviso"])
        self.assertEqual((destino["nuvem"], destino["provedor"]), (True, "Nuvem Falsa"))

    def test_diz_se_ha_tesseract_para_ler_o_texto(self):
        self.ia()
        self.trocar(self.correct, "visao_local_possivel", lambda cfg: False)
        with mock.patch("shutil.which", return_value="/usr/bin/tesseract"):
            self.assertTrue(self.destino()["ocr"])
        with mock.patch("shutil.which", return_value=None):
            self.assertFalse(self.destino()["ocr"])


class VerImagemTest(Ambiente):
    def setUp(self):
        super().setUp()
        self.ocr = mock.Mock(return_value="Fatura 1234\nVencimento 10/12")
        self.trocar(self.correct, "ocr_texto_plano", self.ocr)
        self.reduzir = mock.Mock(return_value="QUJD")
        self.trocar(self.correct, "_imagem_em_base64", self.reduzir)
        self.trocar(self.correct, "visao_local_possivel", lambda cfg: True)

    def ver(self, ia, pergunta="O que é isso?", imagem=None):
        saida = self.correct.ver_imagem({"pergunta": pergunta, "imagem": imagem or self.imagem})
        return json.loads(saida)

    def corpo(self, ia):
        (tarefa, corpo, argumentos), = ia.pedidos
        self.assertEqual(tarefa, "chat", "a pergunta vai pelo modelo escolhido para o chat")
        self.assertIs(argumentos.get("stream"), False)
        self.assertNotIn("tools", corpo, "perguntar sobre uma imagem não mexe no computador")
        return corpo

    def test_nuvem_que_enxerga_recebe_a_imagem_e_nao_gasta_ocr(self):
        ia = self.ia(local=False, visao=True)
        dados = self.ver(ia)
        self.assertEqual((dados["resposta"], dados["modo"]), ("É uma tabela de clientes.", "visao"))
        self.assertEqual(dados["destino"]["provedor"], "Nuvem Falsa")
        self.ocr.assert_not_called()
        self.reduzir.assert_called_once_with(os.path.realpath(self.imagem), 1600)
        mensagens = self.corpo(ia)["messages"]
        self.assertEqual(mensagens[0], {"role": "system", "content": self.correct.VER_IMAGEM_SYSTEM})
        texto, imagem = mensagens[1]["content"]
        self.assertEqual(texto, {"type": "text", "text": "O que é isso?"})
        self.assertEqual(imagem, {"type": "image_url", "image_url": {"url": "data:image/png;base64,QUJD"}})
        self.assertEqual(ia.preparadas, ["chat"])

    def test_modelo_local_recebe_a_imagem_e_tambem_o_texto_lido(self):
        ia = self.ia(local=True, visao=True)
        dados = self.ver(ia)
        self.assertEqual(dados["modo"], "visao")
        self.ocr.assert_called_once_with(os.path.realpath(self.imagem))
        self.reduzir.assert_called_once_with(os.path.realpath(self.imagem), 1280)
        texto, imagem = self.corpo(ia)["messages"][1]["content"]
        self.assertIn("O que é isso?", texto["text"])
        self.assertIn("[Texto lido da imagem (OCR, pode ter erros)]\nFatura 1234", texto["text"])
        self.assertEqual(imagem["type"], "image_url")

    def test_modelo_local_ainda_responde_se_o_ocr_falhar(self):
        ia = self.ia(local=True, visao=True)
        self.ocr.side_effect = RuntimeError("O Tesseract não está instalado")
        dados = self.ver(ia)
        self.assertEqual(dados["modo"], "visao")
        texto, _ = self.corpo(ia)["messages"][1]["content"]
        self.assertEqual(texto["text"], "O que é isso?")

    def test_sem_visao_responde_so_pelo_texto_lido(self):
        ia = self.ia(local=False, visao=False)
        dados = self.ver(ia)
        self.assertEqual(dados["modo"], "texto")
        self.reduzir.assert_not_called()
        conteudo = self.corpo(ia)["messages"][1]["content"]
        self.assertIsInstance(conteudo, str, "sem visão não vai imagem nenhuma")
        self.assertIn("Fatura 1234", conteudo)
        self.assertIn("só pelo texto lido", conteudo)

    def test_o_texto_lido_e_a_pergunta_tem_limite(self):
        ia = self.ia(local=False, visao=False)
        self.ocr.return_value = "§" * 9000
        self.ver(ia, pergunta="¶" * 5000)
        conteudo = self.corpo(ia)["messages"][1]["content"]
        self.assertEqual(conteudo.count("§"), 6000)
        self.assertEqual(conteudo.count("¶"), 4000)

    def test_sem_visao_e_sem_texto_nao_ha_o_que_responder(self):
        ia = self.ia(local=False, visao=False)
        self.ocr.return_value = ""
        with self.assertRaisesRegex(self.correct.PedidoRecusado, "não enxerga imagens"):
            self.ver(ia)
        self.assertEqual(ia.pedidos, [])

    def test_sem_visao_e_sem_tesseract_diz_o_que_instalar(self):
        ia = self.ia(local=False, visao=False)
        self.ocr.side_effect = RuntimeError("O Tesseract não está instalado: sudo apt install tesseract-ocr")
        with self.assertRaisesRegex(self.correct.PedidoRecusado, "tesseract-ocr"):
            self.ver(ia)
        self.assertEqual(ia.pedidos, [])

    def test_recusa_antes_de_chamar_qualquer_modelo(self):
        ia = self.ia(local=False, visao=True)
        with self.assertRaisesRegex(self.correct.PedidoRecusado, "Escreva uma pergunta"):
            self.ver(ia, pergunta="   ")
        with self.assertRaisesRegex(self.correct.PedidoRecusado, "Não achei a imagem"):
            self.ver(ia, imagem=os.path.join(self.pasta, "sumiu.png"))
        with self.assertRaisesRegex(self.correct.PedidoRecusado, "não é uma imagem"):
            self.ver(ia, imagem=self.escrever("nota.txt", b"texto"))
        self.configurar(ia_chat="false")
        with self.assertRaisesRegex(self.correct.PedidoRecusado, "IA está desligada"):
            self.ver(ia)
        self.assertEqual((ia.pedidos, ia.preparadas), ([], []))
        self.reduzir.assert_not_called()

    def test_resposta_vazia_vira_pedido_para_tentar_de_novo(self):
        ia = self.ia(local=False, visao=True, resposta="  \n ")
        with self.assertRaisesRegex(self.correct.PedidoRecusado, "não devolveu resposta"):
            self.ver(ia)

    def test_erro_do_provedor_sobe_para_virar_502(self):
        ia = self.ia(local=False, visao=True)
        erro = self.correct.ia_erros.ErroNuvemDesligada("A nuvem está desligada.", provedor="nuvem")
        ia.completar = mock.Mock(side_effect=erro)
        with self.assertRaises(self.correct.ia_erros.ErroProvedor):
            self.ver(ia)


class ClienteTest(Ambiente):
    def setUp(self):
        super().setUp()
        self.correct_http = mock.Mock(return_value='{"resposta": "ok"}')
        self.trocar(self.correct, "correct", self.correct_http)
        self.cfg = {"chave": "valor"}

    def pode(self, pode_enviar=True, aviso=""):
        self.trocar(self.correct, "destino_ver_imagem", lambda: {"pode_enviar": pode_enviar, "aviso": aviso})

    def test_entrega_a_pergunta_e_o_caminho_real_ao_servidor(self):
        self.pode()
        saida = self.correct.ver_imagem_cliente(self.imagem, "  O que é isso?\n", self.cfg)
        self.assertEqual(saida, '{"resposta": "ok"}')
        texto, cfg, rota = self.correct_http.call_args.args
        self.assertEqual(json.loads(texto), {"pergunta": "O que é isso?", "imagem": os.path.realpath(self.imagem)})
        self.assertEqual((cfg, rota), (self.cfg, "/ver-imagem"))

    def test_a_pergunta_tambem_pode_vir_em_json(self):
        self.pode()
        self.correct.ver_imagem_cliente(self.imagem, json.dumps({"pergunta": "Resuma", "extra": 1}), self.cfg)
        self.assertEqual(json.loads(self.correct_http.call_args.args[0])["pergunta"], "Resuma")

    def test_json_quebrado_vira_a_propria_pergunta(self):
        self.pode()
        self.correct.ver_imagem_cliente(self.imagem, "{o que significa essa chave?", self.cfg)
        self.assertEqual(json.loads(self.correct_http.call_args.args[0])["pergunta"], "{o que significa essa chave?")

    def test_sem_pergunta_ou_sem_imagem_nem_chama_o_servidor(self):
        self.pode()
        for caminho, entrada, motivo in ((self.imagem, "  ", "Escreva uma pergunta"),
                                         (self.imagem, '{"pergunta": ""}', "Escreva uma pergunta"),
                                         ("", "oi", "qual imagem")):
            with self.assertRaisesRegex(RuntimeError, motivo):
                self.correct.ver_imagem_cliente(caminho, entrada, self.cfg)
        with self.assertRaises(self.correct.PedidoRecusado):
            self.correct.ver_imagem_cliente(self.escrever("nota.txt", b"texto"), "oi", self.cfg)
        self.correct_http.assert_not_called()

    def test_destino_que_nao_pode_receber_nao_envia_nada(self):
        self.pode(pode_enviar=False, aviso="A nuvem está desligada: nada sai do seu computador.")
        with self.assertRaisesRegex(RuntimeError, "nada sai do seu computador"):
            self.correct.ver_imagem_cliente(self.imagem, "oi", self.cfg)
        self.pode(pode_enviar=False, aviso="")
        with self.assertRaisesRegex(RuntimeError, "não pode ser enviada"):
            self.correct.ver_imagem_cliente(self.imagem, "oi", self.cfg)
        self.correct_http.assert_not_called()

    def test_recusa_do_servidor_vira_a_mensagem_da_pessoa(self):
        self.pode()
        corpo = "O modelo escolhido não enxerga imagens e o Tesseract não achou texto nesta captura.".encode()
        erro = urllib.error.HTTPError("http://x/ver-imagem", 400, "Bad Request", {}, io.BytesIO(corpo))
        self.addCleanup(erro.close)
        self.correct_http.side_effect = erro
        with self.assertRaisesRegex(RuntimeError, "não enxerga imagens"):
            self.correct.ver_imagem_cliente(self.imagem, "oi", self.cfg)

    def test_erro_da_ia_passa_como_veio(self):
        self.pode()
        self.correct_http.side_effect = RuntimeError("[IA] a chave foi recusada")
        with self.assertRaisesRegex(RuntimeError, r"^\[IA\] a chave foi recusada$"):
            self.correct.ver_imagem_cliente(self.imagem, "oi", self.cfg)


class DeVerdadeTest(base.ClippitCorrectNuvemTest):
    """O servidor do Clippit de verdade, a nuvem falsa e um Tesseract falso: o que a nuvem recebe e o que a pessoa lê."""

    @classmethod
    def setUpClass(cls):
        super().setUpClass()
        cls.programas = Programas(texto="Fatura 1234\nVencimento 10/12", com_convert=False)
        cls.env["PATH"] = cls.programas.bin
        cls.env["FAKE_DIR"] = cls.programas.pasta
        cls.imagem = os.path.join(cls.tmp.name, "captura.png")
        with open(cls.imagem, "wb") as f:
            f.write(PNG)

    @classmethod
    def tearDownClass(cls):
        super().tearDownClass()
        cls.programas.limpar()

    def setUp(self):
        super().setUp()
        self.nuvem_enxerga(False)

    def nuvem_enxerga(self, visao):
        caminho = os.path.join(self.pasta_conf, "provedores.d", "nuvem.json")
        with open(caminho, encoding="utf-8") as f:
            provedor = json.load(f)
        provedor["capacidades"] = {"visao": visao}
        with open(caminho, "w", encoding="utf-8") as f:
            json.dump(provedor, f)

    def perguntar(self, pergunta="O que é isso?"):
        return self.executar("--ver-imagem", self.imagem, entrada=pergunta)

    def test_nuvem_que_enxerga_recebe_a_imagem(self):
        self.nuvem_enxerga(True)
        self.nuvem.rota("POST", "/v1/chat/completions", base.completa("É uma fatura de R$ 99."))
        r = self.perguntar()
        self.assertEqual(r.returncode, 0, r.stderr)
        dados = json.loads(r.stdout)
        self.assertEqual((dados["resposta"], dados["modo"]), ("É uma fatura de R$ 99.", "visao"))
        self.assertEqual((dados["destino"]["nuvem"], dados["destino"]["provedor"]), (True, "Nuvem Falsa"))
        corpo = self.pedido_unico().json
        texto, imagem = corpo["messages"][-1]["content"]
        self.assertEqual(texto["text"], "O que é isso?", "uma nuvem que enxerga lê sozinha: sem OCR junto")
        self.assertEqual(base64.b64decode(imagem["image_url"]["url"].split(",", 1)[1]), PNG)
        self.assertTrue(imagem["image_url"]["url"].startswith("data:image/png;base64,"))
        for so_do_llama in ("tools", "id_slot", "chat_template_kwargs"):
            self.assertNotIn(so_do_llama, corpo)

    def test_nuvem_sem_visao_recebe_so_o_texto_lido(self):
        self.nuvem.rota("POST", "/v1/chat/completions", base.completa("O vencimento é 10/12."))
        r = self.perguntar("Quando vence?")
        self.assertEqual(r.returncode, 0, r.stderr)
        dados = json.loads(r.stdout)
        self.assertEqual((dados["resposta"], dados["modo"]), ("O vencimento é 10/12.", "texto"))
        conteudo = self.pedido_unico().json["messages"][-1]["content"]
        self.assertIsInstance(conteudo, str, "a imagem não vai para uma nuvem que não enxerga")
        self.assertIn("Quando vence?", conteudo)
        self.assertIn("Vencimento 10/12", conteudo)
        self.assertNotIn("base64", json.dumps(self.pedido_unico().json))

    def test_o_destino_aparece_antes_de_enviar(self):
        self.nuvem_enxerga(True)
        r = self.executar("--ver-imagem-destino")
        self.assertEqual(r.returncode, 0, r.stderr)
        destino = json.loads(r.stdout)
        self.assertTrue(destino["pode_enviar"])
        self.assertEqual((destino["local"], destino["nuvem"], destino["visao"]), (False, True, True))
        self.assertEqual((destino["provedor"], destino["modelo"]), ("Nuvem Falsa", "modelo-a"))
        self.assertTrue(destino["ocr"])
        self.assertEqual(self.nuvem.pedidos, [], "só olha a configuração: nada vai para a nuvem")

    def test_nuvem_desligada_nada_sai_do_computador(self):
        self.configurar(nuvem="false")
        destino = json.loads(self.executar("--ver-imagem-destino").stdout)
        self.assertFalse(destino["pode_enviar"])
        self.assertIn("nuvem está desligada", destino["aviso"])
        r = self.perguntar()
        self.assertEqual(r.returncode, 2)
        self.assertIn("nuvem está desligada", r.stderr)
        self.assertEqual(self.nuvem.pedidos, [])

    def test_ia_desligada_nao_pergunta_nada(self):
        self.configurar(ia="false")
        r = self.perguntar()
        self.assertEqual(r.returncode, 2)
        self.assertIn("IA está desligada", r.stderr)
        self.assertEqual(self.nuvem.pedidos, [])

    def test_erro_da_nuvem_chega_para_a_pessoa_sem_a_chave(self):
        self.nuvem.rota("POST", "/v1/chat/completions", erro_resp(401, "chave errada"))
        r = self.perguntar()
        self.assertEqual(r.returncode, 2)
        self.assertIn("[IA]", r.stderr)
        self.assertNotIn(base.CHAVE, r.stderr)

    def test_arquivo_que_nao_e_imagem_nao_sai_do_computador(self):
        nota = os.path.join(self.tmp.name, "senhas.txt")
        with open(nota, "w", encoding="utf-8") as f:
            f.write("banco: 123456\n")
        r = self.executar("--ver-imagem", nota, entrada="o que diz?")
        self.assertEqual(r.returncode, 2)
        self.assertIn("não é uma imagem", r.stderr)
        self.assertEqual(self.nuvem.pedidos, [])

    def test_o_servidor_tambem_confere_o_caminho(self):
        # Quem fala direto com o servidor (sem passar pelo cliente) não consegue mandar um arquivo qualquer.
        self.executar("--warm")
        nota = os.path.join(self.tmp.name, "chaves.txt")
        with open(nota, "w", encoding="utf-8") as f:
            f.write("sk-segredo\n")
        pedido = urllib.request.Request(f"http://127.0.0.1:{self.pipe_port}/ver-imagem",
                                        json.dumps({"pergunta": "oi", "imagem": nota}).encode(),
                                        {"Content-Type": "text/plain; charset=utf-8"})
        with self.assertRaises(urllib.error.HTTPError) as contexto:
            urllib.request.urlopen(pedido, timeout=30).close()
        recusa = contexto.exception
        self.addCleanup(recusa.close)
        self.assertEqual(recusa.code, 400)
        self.assertIn("não é uma imagem", recusa.read().decode())
        self.assertEqual(self.nuvem.pedidos, [])


if __name__ == "__main__":
    unittest.main()
