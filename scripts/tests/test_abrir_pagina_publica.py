"""Validação SSRF de tool_abrir_pagina (sem rede externa)."""

import http.server
import threading
import unittest

from tests.test_correct_status import carregar_correct


class AbrirPaginaPublicaTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.m = carregar_correct()

    def test_ips_literais_recusados(self):
        recusados = (
            "127.0.0.1", "10.0.0.5", "192.168.1.1", "169.254.169.254", "::1", "fe80::1", "0.0.0.0",
        )
        for ip in recusados:
            with self.subTest(ip=ip):
                self.assertFalse(self.m._host_acessivel(ip))
                self.assertFalse(self.m._url_publica_permitida(f"http://{ip}/"))
        self.assertFalse(self.m._url_publica_permitida("http://localhost:18088/"))
        self.assertFalse(self.m._url_publica_permitida("http://[::1]/"))

    def test_ip_publico_aceito_sem_conectar(self):
        self.assertTrue(self.m._host_acessivel("93.184.216.34"))

    def test_servidor_local_recusado(self):
        class H(http.server.BaseHTTPRequestHandler):
            def log_message(self, *_):
                pass

            def do_GET(self):
                self.send_response(200)
                self.end_headers()
                self.wfile.write(b"ok")

        srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), H)
        porta = srv.server_address[1]
        # Os cleanups rodam do último para o primeiro: shutdown para o laço, depois server_close solta a porta.
        self.addCleanup(srv.server_close)
        threading.Thread(target=srv.serve_forever, daemon=True).start()
        self.addCleanup(srv.shutdown)
        url = f"http://127.0.0.1:{porta}/"
        saida = self.m.tool_abrir_pagina({"url": url})
        self.assertEqual(saida, self.m._MSG_URL_LOCAL)


if __name__ == "__main__":
    unittest.main()