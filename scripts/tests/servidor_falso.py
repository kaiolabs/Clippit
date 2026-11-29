"""Servidor HTTP falso (numa thread) para os testes dos provedores.

    with ServidorFalso() as srv:
        srv.rota("POST", "/v1/chat/completions", json_resp({"choices": [...]}))
        srv.rota("POST", "/v1/messages", sse_resp({"type": "message_start"}, "[DONE]"))
        ...usa srv.url como base_url...
        srv.pedidos[0].json   # o que o cliente mandou

`resposta` de uma rota pode ser uma Resposta, uma função(Pedido) -> Resposta ou uma lista de
Respostas (cada pedido pega a próxima; a última se repete).
"""

import json
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import urlsplit


class Pedido:
    def __init__(self, metodo, caminho, cabecalhos, corpo):
        self.metodo = metodo
        self.caminho = urlsplit(caminho).path
        self.consulta = urlsplit(caminho).query
        self.cabecalhos = {k.lower(): v for k, v in cabecalhos.items()}
        self.corpo = corpo

    @property
    def json(self):
        return json.loads(self.corpo or b"null")


class Resposta:
    def __init__(self, status=200, corpo=None, cabecalhos=None, sse=None, atraso=0.0):
        self.status = status
        self.corpo = corpo
        self.cabecalhos = cabecalhos or {}
        self.sse = sse  # lista de blocos já em texto SSE
        self.atraso = atraso


def json_resp(corpo, status=200, cabecalhos=None, atraso=0.0):
    return Resposta(status, corpo, cabecalhos, atraso=atraso)


def erro_resp(status, mensagem, cabecalhos=None):
    return Resposta(status, {"error": {"message": mensagem}}, cabecalhos)


def sse_resp(*blocos, status=200, cabecalhos=None, com_evento=False):
    """Cada bloco: dict (vira `data: <json>`), str "[DONE]" ou texto SSE cru (termina com linha em branco).
    `com_evento=True`: antes de cada dict vai `event: <type do dict>` (o formato da Anthropic)."""
    saida = []
    for b in blocos:
        if isinstance(b, dict):
            evento = f"event: {b['type']}\n" if com_evento and "type" in b else ""
            saida.append(f"{evento}data: {json.dumps(b)}\n\n")
        elif b == "[DONE]":
            saida.append("data: [DONE]\n\n")
        else:
            saida.append(b)
    return Resposta(status, None, cabecalhos, sse=saida)


class ServidorFalso:
    def __init__(self):
        self.rotas = {}
        self.pedidos = []
        self._trava = threading.Lock()
        servidor = self

        class Handler(BaseHTTPRequestHandler):
            def log_message(self, *_):
                pass

            def _tratar(self):
                tamanho = int(self.headers.get("Content-Length") or 0)
                pedido = Pedido(self.command, self.path, dict(self.headers), self.rfile.read(tamanho) if tamanho else b"")
                with servidor._trava:
                    servidor.pedidos.append(pedido)
                resp = servidor._resposta_para(pedido)
                if resp.atraso:
                    time.sleep(resp.atraso)
                self.send_response(resp.status)
                for k, v in resp.cabecalhos.items():
                    self.send_header(k, v)
                if resp.sse is not None:
                    self.send_header("Content-Type", "text/event-stream")
                    self.end_headers()
                    for bloco in resp.sse:
                        try:
                            self.wfile.write(bloco.encode())
                            self.wfile.flush()
                        except (BrokenPipeError, ConnectionResetError):
                            return
                    return
                corpo = resp.corpo
                dados = corpo if isinstance(corpo, bytes) else (
                    corpo.encode() if isinstance(corpo, str) else json.dumps(corpo).encode())
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(dados)))
                self.end_headers()
                try:
                    self.wfile.write(dados)
                except (BrokenPipeError, ConnectionResetError):  # o cliente desistiu (teste de timeout)
                    pass

            do_GET = do_POST = do_DELETE = _tratar

        self._httpd = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        # poll_interval curto: o shutdown() espera uma volta do laço (0,5 s por padrão, por teste).
        self._thread = threading.Thread(target=lambda: self._httpd.serve_forever(poll_interval=0.02), daemon=True)

    def rota(self, metodo, caminho, resposta):
        self.rotas[(metodo.upper(), caminho)] = resposta

    def _resposta_para(self, pedido):
        resposta = self.rotas.get((pedido.metodo, pedido.caminho))
        if resposta is None:
            return erro_resp(404, f"sem resposta falsa para {pedido.metodo} {pedido.caminho}")
        if isinstance(resposta, list):
            with self._trava:
                chamadas = sum(1 for p in self.pedidos if (p.metodo, p.caminho) == (pedido.metodo, pedido.caminho))
            return resposta[min(chamadas, len(resposta)) - 1]
        return resposta(pedido) if callable(resposta) else resposta

    @property
    def url(self):
        return f"http://127.0.0.1:{self._httpd.server_address[1]}"

    def __enter__(self):
        self._thread.start()
        return self

    def __exit__(self, *_):
        self._httpd.shutdown()
        self._httpd.server_close()
