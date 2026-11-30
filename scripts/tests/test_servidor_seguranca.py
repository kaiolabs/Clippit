"""Guardas do servidor HTTP local (Origin, Host, Content-Length) e erros internos."""

from __future__ import annotations

import json
import os
import unittest
import urllib.error
import urllib.request
from unittest import mock

from tests.test_agente_servidor import AgenteServidorBase
from tests.test_clippit_correct import ClippitCorrectNuvemTest, completa
from tests.test_correct_status import carregar_correct


def _porta_do_script(caminho, env=None):
    if env and env.get("CLIPPIT_PORT"):
        return int(env["CLIPPIT_PORT"])
    with open(caminho, encoding="utf-8") as f:
        for linha in f:
            if linha.startswith("PIPE_PORT = "):
                parte = linha.split("=", 1)[1].strip()
                if parte.isdigit():
                    return int(parte)
    raise AssertionError("PIPE_PORT não encontrado")


class _PedidoHttp:
    def __init__(self, porta, caminho, dados=b"", headers=None, metodo="POST"):
        self.porta = porta
        self.caminho = caminho
        self.dados = dados
        self.headers = dict(headers or {})
        self.metodo = metodo

    def enviar(self, timeout=30):
        url = f"http://127.0.0.1:{self.porta}{self.caminho}"
        cab = {**self.headers, "Content-Type": self.headers.get("Content-Type", "text/plain; charset=utf-8")}
        req = urllib.request.Request(url, self.dados, cab, method=self.metodo)
        try:
            with urllib.request.urlopen(req, timeout=timeout) as r:
                return r.status, r.read()
        except urllib.error.HTTPError as e:
            return e.code, e.read()


class ServidorSegurancaNuvemTest(ClippitCorrectNuvemTest):
    def setUp(self):
        super().setUp()
        self.nuvem.rota("POST", "/v1/chat/completions", completa('{"resposta":"oi"}'))
        self.porta = _porta_do_script(self.script, self.env)
        self.executar("--warm")

    def test_ask_com_origin_bloqueia_e_nao_chama_nuvem(self):
        pedidos = len(self.nuvem.pedidos)
        cod, corpo = _PedidoHttp(
            self.porta,
            "/ask",
            json.dumps({"pergunta": "oi", "historico": []}).encode(),
            {"Origin": "http://evil.example"},
        ).enviar()
        self.assertEqual(cod, 403)
        self.assertIn(b"Origem", corpo)
        self.assertEqual(len(self.nuvem.pedidos), pedidos)

    def test_host_invalido_retorna_403(self):
        cod, _ = _PedidoHttp(
            self.porta,
            "/ask",
            b"oi",
            {"Host": f"evil.example:{self.porta}"},
        ).enviar()
        self.assertEqual(cod, 403)

    def test_rotas_do_historico_e_dos_documentos_bloqueiam_origin_e_host_de_fora(self):
        # Essas rotas devolvem trechos do histórico da área de transferência e dos documentos do usuário.
        # Uma página qualquer no navegador consegue mandar um POST "simples" (text/plain, sem preflight)
        # para 127.0.0.1; só a checagem de Origin/Host impede que ela leia a resposta.
        rotas = (
            "/semantica/historico",
            "/documentos/status",
            "/documentos/indexar",
            "/documentos/buscar",
            "/documentos/perguntar",
        )
        for rota in rotas:
            with self.subTest(rota=rota, cabecalho="Origin"):
                cod, corpo = _PedidoHttp(
                    self.porta, rota, b'{"consulta": "senha"}', {"Origin": "http://evil.example"}
                ).enviar()
                self.assertEqual(cod, 403)
                self.assertIn(b"Origem", corpo)
            with self.subTest(rota=rota, cabecalho="Host"):
                cod, _ = _PedidoHttp(
                    self.porta, rota, b'{"consulta": "senha"}', {"Host": f"evil.example:{self.porta}"}
                ).enviar()
                self.assertEqual(cod, 403)

    def test_host_localhost_sem_origin_ok(self):
        cod, _ = _PedidoHttp(
            self.porta,
            "/correct",
            b"oi voce",
            {"Host": f"localhost:{self.porta}"},
        ).enviar()
        self.assertEqual(cod, 200)

    def test_content_length_negativo_retorna_400(self):
        cod, _ = _PedidoHttp(
            self.porta,
            "/correct",
            b"x",
            {"Content-Length": "-5"},
        ).enviar()
        self.assertEqual(cod, 400)

    def test_health_com_origin_403_e_sem_origin_200(self):
        cod, _ = _PedidoHttp(self.porta, "/health", headers={"Origin": "http://evil.example"}, metodo="GET").enviar()
        self.assertEqual(cod, 403)
        cod2, _ = _PedidoHttp(self.porta, "/health", metodo="GET").enviar()
        self.assertEqual(cod2, 200)


class CorpoPostTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.m = carregar_correct()

    def test_content_length_invalido(self):
        _, err, cod = self.m._tamanho_corpo_post({"Content-Length": "x"})
        self.assertEqual(cod, 400)
        self.assertIsNotNone(err)

    def test_corpo_acima_do_teto(self):
        with mock.patch.dict(os.environ, {"CLIPPIT_MAX_CORPO_POST": "64"}, clear=False):
            _, err, cod = self.m._tamanho_corpo_post({"Content-Length": "100"})
        self.assertEqual(cod, 413)
        self.assertIsNotNone(err)


class ServidorSegurancaMcpTest(AgenteServidorBase):
    def _token(self):
        caminho = os.path.join(self.env["XDG_RUNTIME_DIR"], "clippit-correct", "mcp-token")
        with open(caminho, encoding="utf-8") as f:
            return f.read().strip()

    def test_tool_recusa_origin_com_token(self):
        cod, corpo = _PedidoHttp(
            self.pipe_port,
            "/tool",
            json.dumps({"ferramenta": "data_hora", "args": {}}).encode(),
            {"Origin": "http://evil.example", "X-Clippit-Token": self._token(), "Content-Type": "application/json"},
        ).enviar()
        self.assertEqual(cod, 403)
        self.assertIn(b"Origem", corpo)

    def test_tool_token_valido_sem_origin_nao_e_403(self):
        cod, _ = _PedidoHttp(
            self.pipe_port,
            "/tool",
            json.dumps({"ferramenta": "data_hora", "args": {}}).encode(),
            {"X-Clippit-Token": self._token(), "Content-Type": "application/json",
             "Host": f"127.0.0.1:{self.pipe_port}"},
        ).enviar()
        self.assertNotEqual(cod, 403)


class ErroInternoTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.m = carregar_correct()

    def test_mensagem_nao_vaza_caminho(self):
        try:
            raise FileNotFoundError("/home/kaio/segredo.txt")
        except Exception as e:
            msg = self.m._mensagem_erro_interno(e)
        self.assertNotIn("/home", msg)
        self.assertIn("FileNotFoundError", msg)


if __name__ == "__main__":
    unittest.main()