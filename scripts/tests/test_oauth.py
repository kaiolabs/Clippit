import json
import os
import socket
import tempfile
import threading
import time
import unittest
import urllib.error
import urllib.parse
import urllib.request
from types import SimpleNamespace
from unittest import mock

from clippit_ia import base, erros, oauth
from .servidor_falso import ServidorFalso, erro_resp, json_resp

_VERIFIER_RFC = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"
_CHALLENGE_RFC = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"


def provedor_openrouter(base_url: str) -> base.Provedor:
    return base.Provedor(
        id="openrouter",
        nome="OpenRouter",
        protocolo="openai",
        base_url=base_url,
        oauth="openrouter",
    )


def provedor_sem_oauth() -> base.Provedor:
    return base.Provedor(id="openai", nome="OpenAI", protocolo="openai", oauth="")


class SegredosFalso:
    def __init__(self, onde="keyring", erro=None):
        self.onde = onde
        self.erro = erro
        self.recebidos = []

    def salvar(self, provedor, chave, permitir_arquivo=False):
        if self.erro:
            raise self.erro
        self.recebidos.append((provedor.id, chave, permitir_arquivo))
        return self.onde


class RegistroFalso:
    def __init__(self, provedor):
        self._p = provedor

    def obter(self, id):
        if self._p and self._p.id == id:
            return self._p
        return None


class OAuthTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.state_dir = os.path.join(self.tmp.name, "state")
        os.makedirs(self.state_dir)
        self.eventos = []

    def tearDown(self):
        self.tmp.cleanup()

    def emitir(self, ev):
        self.eventos.append(ev)

    def cliente(self, provedor, segredos=None):
        return SimpleNamespace(
            registro=RegistroFalso(provedor),
            segredos=segredos or SegredosFalso(),
            state_dir=self.state_dir,
        )

    def texto_eventos(self):
        return json.dumps(self.eventos, ensure_ascii=False)

    def test_desafio_s256_vetor_rfc(self):
        self.assertEqual(oauth.desafio_s256(_VERIFIER_RFC), _CHALLENGE_RFC)

    def test_fluxo_local_completo(self):
        chave_api = "sk-or-v1-teste-1234567890"
        with ServidorFalso() as srv:

            def verificar_troca(pedido):
                corpo = pedido.json
                self.assertEqual(corpo["code_challenge_method"], "S256")
                self.assertTrue(corpo.get("code_verifier"))
                self.assertEqual(corpo["code"], "codigo-teste-abc")
                return json_resp({"key": chave_api})

            srv.rota("POST", "/api/v1/auth/keys", verificar_troca)
            p = provedor_openrouter(f"{srv.url}/api/v1")
            segredos = SegredosFalso()
            c = self.cliente(p, segredos)

            verifier_fixo = "verifier-teste-64chars-xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx"
            challenge = oauth.desafio_s256(verifier_fixo)

            def abrir(_url):
                pass

            def simular_navegador():
                time.sleep(0.05)
                for ev in list(self.eventos):
                    if ev.get("estado") == "navegador":
                        url = ev["url"]
                        partes = urllib.parse.urlsplit(url)
                        qs = urllib.parse.parse_qs(partes.query)
                        cb = (qs.get("callback_url") or [""])[0]
                        urllib.request.urlopen(
                            f"{cb}?code=codigo-teste-abc", timeout=2,
                        ).read()

            with mock.patch.object(oauth, "gerar_verifier", return_value=verifier_fixo):
                t = threading.Thread(target=simular_navegador)
                t.start()
                res = oauth.entrar(
                    c, "openrouter", emitir=self.emitir, abrir_navegador=abrir,
                    porta=0, tempo_limite=5,
                )
                t.join(timeout=10)

            self.assertEqual(res["estado"], "ok")
            self.assertEqual(res["onde"], "keyring")
            self.assertEqual(len(segredos.recebidos), 1)
            self.assertEqual(segredos.recebidos[0][1], chave_api)
            self.assertNotIn(verifier_fixo, self.texto_eventos())
            self.assertNotIn(chave_api, self.texto_eventos())
            nav = next(e for e in self.eventos if e["estado"] == "navegador")
            self.assertIn("callback_url=", nav["url"])
            self.assertIn(challenge, nav["url"])
            self.assertTrue(any(e["estado"] == "aguardando" for e in self.eventos))

    def test_requisicoes_sem_code_ignoradas(self):
        with ServidorFalso() as srv:
            srv.rota("POST", "/api/v1/auth/keys", json_resp({"key": "sk-or-x"}))
            p = provedor_openrouter(f"{srv.url}/api/v1")
            c = self.cliente(p)

            def simular():
                fim = time.monotonic() + 4
                nav = None
                while time.monotonic() < fim and nav is None:
                    nav = next((e for e in self.eventos if e.get("estado") == "navegador"), None)
                    if nav is None:
                        time.sleep(0.02)
                if nav is None:
                    return
                cb = urllib.parse.parse_qs(urllib.parse.urlsplit(nav["url"]).query)["callback_url"][0]
                try:
                    urllib.request.urlopen(f"{cb}/favicon.ico", timeout=2)
                except urllib.error.HTTPError as e:
                    if e.code != 404:
                        raise
                time.sleep(0.05)
                urllib.request.urlopen(f"{cb}?code=ok123", timeout=2).read()

            with mock.patch.object(oauth, "gerar_verifier", return_value="v" * 64):
                t = threading.Thread(target=simular)
                t.start()
                res = oauth.entrar(
                    c, "openrouter", emitir=self.emitir, abrir_navegador=lambda _u: None,
                    porta=0, tempo_limite=5,
                )
                t.join(timeout=10)
            self.assertEqual(res["estado"], "ok")

    def test_tempo_esgotado_colar_codigo(self):
        with ServidorFalso() as srv:
            p = provedor_openrouter(f"{srv.url}/api/v1")
            c = self.cliente(p)
            with mock.patch.object(oauth, "gerar_verifier", return_value="verifier-pendente-x" * 3):
                res = oauth.entrar(
                    c, "openrouter", emitir=self.emitir, abrir_navegador=lambda _u: None,
                    porta=0, tempo_limite=0.15,
                )
            self.assertEqual(res["estado"], "colar_codigo")
            self.assertIn("url", res)
            caminho = os.path.join(self.state_dir, "oauth-openrouter.json")
            self.assertTrue(os.path.isfile(caminho))
            self.assertEqual(os.stat(caminho).st_mode & 0o777, 0o600)

    def test_concluir_codigo_puro_e_url(self):
        chave = "sk-or-v1-apos-colar"
        with ServidorFalso() as srv:
            srv.rota("POST", "/api/v1/auth/keys", json_resp({"key": chave}))
            p = provedor_openrouter(f"{srv.url}/api/v1")
            segredos = SegredosFalso()
            c = self.cliente(p, segredos)

            oauth._gravar_pendente(self.state_dir, "openrouter", {
                "verifier": _VERIFIER_RFC,
                "criado_em": time.time(),
            })

            res = oauth.entrar(c, "openrouter", codigo="  cod123  ", emitir=self.emitir)
            self.assertEqual(res["estado"], "ok")
            self.assertEqual(srv.pedidos[0].json["code_verifier"], _VERIFIER_RFC)
            self.assertEqual(srv.pedidos[0].json["code"], "cod123")

            oauth._gravar_pendente(self.state_dir, "openrouter", {
                "verifier": _VERIFIER_RFC,
                "criado_em": time.time(),
            })
            url_ret = "http://localhost:9/callback?code=do-url&state=x"
            res2 = oauth.entrar(c, "openrouter", codigo=url_ret, emitir=self.emitir)
            self.assertEqual(res2["estado"], "ok")
            self.assertEqual(srv.pedidos[1].json["code"], "do-url")

    def test_pendencia_expirada(self):
        p = provedor_openrouter("http://127.0.0.1:9/api/v1")
        c = self.cliente(p)
        oauth._gravar_pendente(self.state_dir, "openrouter", {
            "verifier": "v",
            "criado_em": time.time() - 601,
        })
        res = oauth.entrar(c, "openrouter", codigo="x", emitir=self.emitir)
        self.assertEqual(res["estado"], "erro")
        self.assertIn("expirou", res["erro"])

    def test_codigo_invalido_api(self):
        with ServidorFalso() as srv:
            srv.rota("POST", "/api/v1/auth/keys", erro_resp(403, "Invalid code or code_verifier"))
            p = provedor_openrouter(f"{srv.url}/api/v1")
            c = self.cliente(p)
            oauth._gravar_pendente(self.state_dir, "openrouter", {
                "verifier": _VERIFIER_RFC,
                "criado_em": time.time(),
            })
            res = oauth.entrar(c, "openrouter", codigo="ruim", emitir=self.emitir)
            self.assertEqual(res["estado"], "erro")

    def test_sem_keyring(self):
        with ServidorFalso() as srv:
            srv.rota("POST", "/api/v1/auth/keys", json_resp({"key": "sk-or-ok"}))
            p = provedor_openrouter(f"{srv.url}/api/v1")
            err = erros.ErroConfiguracao(
                "Não há chaveiro do GNOME disponível.",
                provedor="openrouter",
                detalhe="sem_keyring",
            )
            c = self.cliente(p, SegredosFalso(erro=err))
            oauth._gravar_pendente(self.state_dir, "openrouter", {
                "verifier": _VERIFIER_RFC,
                "criado_em": time.time(),
            })
            res = oauth.entrar(c, "openrouter", codigo="c1", emitir=self.emitir)
            self.assertEqual(res["estado"], "erro")
            self.assertEqual(res["codigo"], "sem_keyring")

    def test_provedor_sem_oauth(self):
        c = self.cliente(provedor_sem_oauth())
        res = oauth.entrar(c, "openai", emitir=self.emitir)
        self.assertEqual(res["estado"], "erro")

    def test_provedor_inexistente(self):
        c = self.cliente(None)
        res = oauth.entrar(c, "nada", emitir=self.emitir)
        self.assertEqual(res["estado"], "erro")

    def test_servidor_so_127_0_0_1(self):
        with ServidorFalso() as srv:
            p = provedor_openrouter(f"{srv.url}/api/v1")
            c = self.cliente(p)
            servidor = oauth._ServidorRetorno(0)
            servidor.iniciar()
            try:
                host, porta = servidor._httpd.server_address
                self.assertEqual(host, "127.0.0.1")
                self.assertIsNotNone(porta)
            finally:
                servidor.encerrar()

    def test_porta_ocupada_colar_codigo(self):
        ocupada = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        ocupada.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        ocupada.bind(("127.0.0.1", 0))
        _, porta = ocupada.getsockname()
        ocupada.listen(1)
        try:
            with ServidorFalso() as srv:
                p = provedor_openrouter(f"{srv.url}/api/v1")
                c = self.cliente(p)
                with mock.patch.object(oauth, "gerar_verifier", return_value="v" * 64):
                    res = oauth.entrar(
                        c, "openrouter", emitir=self.emitir, abrir_navegador=lambda _u: None,
                        porta=porta, tempo_limite=1,
                    )
                self.assertEqual(res["estado"], "colar_codigo")
                nav = next(e for e in self.eventos if e["estado"] == "navegador")
                self.assertNotIn("callback_url", nav["url"])
        finally:
            ocupada.close()

    def test_verifier_nunca_em_eventos(self):
        chave = "sk-or-v1-segredo"
        verifier = "meu-verifier-secreto-" + "a" * 40
        with ServidorFalso() as srv:
            srv.rota("POST", "/api/v1/auth/keys", json_resp({"key": chave}))
            p = provedor_openrouter(f"{srv.url}/api/v1")
            c = self.cliente(p, SegredosFalso())
            oauth._gravar_pendente(self.state_dir, "openrouter", {
                "verifier": verifier,
                "criado_em": time.time(),
            })
            oauth.entrar(c, "openrouter", codigo="c", emitir=self.emitir)
        blob = self.texto_eventos()
        self.assertNotIn(verifier, blob)
        self.assertNotIn(chave, blob)


if __name__ == "__main__":
    unittest.main()