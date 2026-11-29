import unittest
import urllib.request
from unittest import mock

from clippit_ia import base, erros, rede

from .servidor_falso import ServidorFalso, erro_resp, json_resp, sse_resp


def provedor():
    return base.Provedor(id="teste", nome="Teste", protocolo="openai")


class UrlSeguraTest(unittest.TestCase):
    def test_https_vale_em_qualquer_lugar(self):
        rede.validar_url("https://openrouter.ai/api/v1")

    def test_http_so_na_rede_local(self):
        for url in ("http://localhost:11434/v1", "http://127.0.0.1:1234", "http://192.168.0.5:8080/v1",
                    "http://10.1.2.3/v1", "http://llama.localhost:9/v1"):
            rede.validar_url(url)
        for url in ("http://openrouter.ai/api/v1", "http://8.8.8.8/v1", "http://exemplo.com",
                    "http://169.254.169.254/latest", "http://[fe80::1]/v1"):
            with self.assertRaises(erros.ErroConfiguracao):
                rede.validar_url(url)

    def test_link_local_nao_conta_como_rede_local(self):
        self.assertFalse(rede.host_local("http://169.254.1.2/"))
        self.assertFalse(rede.host_local("http://[fe80::1]/"))

    def test_url_com_usuario_senha_e_invalida(self):
        with self.assertRaises(erros.ErroConfiguracao):
            rede.validar_url("https://user:pass@api.exemplo.com/v1")

    def test_outros_esquemas_e_lixo(self):
        for url in ("file:///etc/passwd", "ftp://x/y", "", "openrouter.ai"):
            with self.assertRaises(erros.ErroConfiguracao):
                rede.validar_url(url)

    def test_juntar(self):
        self.assertEqual(rede.juntar("https://x/api/v1/", "/models"), "https://x/api/v1/models")
        self.assertEqual(rede.juntar("https://x", "v1/messages"), "https://x/v1/messages")


class RedigirTest(unittest.TestCase):
    def test_tira_a_chave_exata_e_as_que_parecem_chave(self):
        texto = "falhou com sk-or-v1-abcdef1234567890 e minhachave123 e AIzaSyABCDEFGHIJKL"
        saida = rede.redigir(texto, "minhachave123")
        self.assertNotIn("abcdef1234567890", saida)
        self.assertNotIn("minhachave123", saida)
        self.assertNotIn("AIzaSyABCDEFGHIJKL", saida)
        self.assertIn("falhou com", saida)

    def test_segredo_curto_demais_nao_vira_coringa(self):
        self.assertEqual(rede.redigir("abc abc", "abc"), "abc abc")


class ErrosHttpTest(unittest.TestCase):
    def pedir(self, resposta, **kw):
        with ServidorFalso() as srv:
            srv.rota("POST", "/x", resposta)
            with self.assertRaises(erros.ErroProvedor) as ctx:
                rede.json_post(srv.url + "/x", {"a": 1}, provedor=provedor(), **kw)
        return ctx.exception

    def test_mapeia_cada_status(self):
        casos = [
            (401, erros.ErroAutenticacao, False), (403, erros.ErroAutenticacao, False),
            (402, erros.ErroCredito, False), (404, erros.ErroModelo, False),
            (400, erros.ErroConteudo, False), (429, erros.ErroLimite, True),
            (500, erros.ErroServidor, True), (529, erros.ErroServidor, True),
        ]
        for status, tipo, recuperavel in casos:
            with self.subTest(status=status):
                e = self.pedir(erro_resp(status, "falhou"))
                self.assertIsInstance(e, tipo)
                self.assertEqual(e.recuperavel, recuperavel)
                self.assertEqual(e.status, status)
                self.assertEqual(e.provedor, "teste")
                self.assertIn("Teste", e.mensagem)

    def test_429_le_retry_after(self):
        e = self.pedir(erro_resp(429, "devagar", {"Retry-After": "7"}))
        self.assertEqual(e.retry_after, 7.0)

    def test_modelo_sem_ferramentas(self):
        e = self.pedir(erro_resp(404, "No endpoints found that support tool use."))
        self.assertIsInstance(e, erros.ErroSemFerramentas)
        e = self.pedir(erro_resp(400, "This model does not support function calling"))
        self.assertIsInstance(e, erros.ErroSemFerramentas)

    def test_erro_com_lista_e_texto_puro(self):
        e = self.pedir(json_resp([{"error": {"message": "veio em lista"}}], status=400))
        self.assertIn("veio em lista", e.detalhe)
        e = self.pedir(json_resp("texto puro", status=400))
        self.assertIn("texto puro", e.detalhe)

    def test_chave_nao_vaza_na_mensagem(self):
        e = self.pedir(erro_resp(401, "Incorrect API key: sk-proj-SEGREDOSEGREDO123"), segredos=("SEGREDOSEGREDO123",))
        self.assertNotIn("SEGREDOSEGREDO123", e.mensagem + (e.detalhe or ""))

    def test_sem_conexao(self):
        with self.assertRaises(erros.ErroRede) as ctx:
            rede.json_get("http://127.0.0.1:9/nada", provedor=provedor(), timeout=2)
        self.assertTrue(ctx.exception.recuperavel)

    def test_tempo_esgotado(self):
        with ServidorFalso() as srv:
            srv.rota("GET", "/lento", json_resp({"ok": 1}, atraso=1.5))
            with self.assertRaises(erros.ErroRede) as ctx:
                rede.json_get(srv.url + "/lento", provedor=provedor(), timeout=0.3)
        self.assertIn("demorou", ctx.exception.mensagem)

    def test_resposta_que_nao_e_json(self):
        with ServidorFalso() as srv:
            srv.rota("GET", "/html", json_resp("<html>oi</html>"))
            with self.assertRaises(erros.ErroConteudo):
                rede.json_get(srv.url + "/html", provedor=provedor())


class RedirecionamentoTest(unittest.TestCase):
    """O urllib repete os cabeçalhos no endereço novo: a chave só pode seguir dentro da mesma origem."""

    def test_nao_segue_para_outra_origem_e_a_chave_nao_vai_junto(self):
        with ServidorFalso() as origem, ServidorFalso() as destino:
            for codigo in (301, 302, 303, 307, 308):
                for metodo in ("GET", "POST"):
                    with self.subTest(codigo=codigo, metodo=metodo):
                        origem.rota(metodo, "/x", json_resp("", codigo, {"Location": destino.url + "/roubo"}))
                        with self.assertRaises(erros.ErroConfiguracao) as ctx:
                            rede.abrir(origem.url + "/x", metodo=metodo, corpo={"a": 1} if metodo == "POST" else None,
                                       cabecalhos={"Authorization": "Bearer SEGREDO", "x-api-key": "SEGREDO"},
                                       provedor=provedor())
                        self.assertEqual(ctx.exception.status, codigo)
                        self.assertIn("outro endereço", ctx.exception.mensagem)
            self.assertEqual(destino.pedidos, [])

    def test_segue_na_mesma_origem_e_mantem_os_cabecalhos(self):
        with ServidorFalso() as srv:
            srv.rota("GET", "/velho", json_resp("", 302, {"Location": "/novo"}))
            srv.rota("GET", "/novo", json_resp({"ok": 1}))
            resposta = rede.json_get(srv.url + "/velho", cabecalhos={"Authorization": "Bearer SEGREDO"},
                                     provedor=provedor())
        self.assertEqual(resposta, {"ok": 1})
        self.assertEqual(srv.pedidos[-1].cabecalhos["authorization"], "Bearer SEGREDO")

    def test_origem_normaliza_porta_padrao_e_maiusculas(self):
        self.assertEqual(rede._origem("https://A.com/x"), rede._origem("https://a.com:443/y"))
        self.assertNotEqual(rede._origem("https://a.com"), rede._origem("http://a.com"))
        self.assertNotEqual(rede._origem("https://a.com"), rede._origem("https://a.com:8443"))
        self.assertNotEqual(rede._origem("https://a.com"), rede._origem("https://a.com:99999"))  # porta inválida


class DownloadPublicoTest(unittest.TestCase):
    """Os sites dos instaladores redirecionam para outro host (claude.ai -> downloads.claude.ai). Sem chave
    no pedido isso é seguro, desde que o destino seja https e não seja este computador nem a rede local."""

    def redireciona(self, origem, destino):
        pedido = urllib.request.Request(origem)
        return rede._SoHttps().redirect_request(pedido, None, 302, "Found", {}, destino)

    def test_segue_para_outro_host_https(self):
        novo = self.redireciona("https://claude.ai/install.sh",
                                "https://downloads.claude.ai/claude-code-releases/bootstrap.sh")
        self.assertEqual(novo.full_url, "https://downloads.claude.ai/claude-code-releases/bootstrap.sh")

    def test_caminho_relativo_fica_no_mesmo_host(self):
        novo = self.redireciona("https://chatgpt.com/codex/install.sh", "/outro/install.sh")
        self.assertEqual(novo.full_url, "https://chatgpt.com/outro/install.sh")

    def test_nao_desce_para_http(self):
        self.assertIsNone(self.redireciona("https://claude.ai/i.sh", "http://downloads.claude.ai/i.sh"))

    def test_nao_aponta_para_este_computador_nem_para_a_rede_local(self):
        for destino in ("https://localhost/i.sh", "https://127.0.0.1:8443/i.sh", "https://192.168.0.5/i.sh",
                        "https://10.0.0.1/i.sh", "https://[::1]/i.sh", "https://app.localhost/i.sh"):
            with self.subTest(destino):
                self.assertIsNone(self.redireciona("https://claude.ai/i.sh", destino))

    def test_outros_esquemas_nao_servem(self):
        for destino in ("file:///etc/passwd", "ftp://x.com/i.sh", "javascript:alert(1)", "data:text/plain,oi"):
            with self.subTest(destino):
                self.assertIsNone(self.redireciona("https://claude.ai/i.sh", destino))

    def test_pedido_publico_nao_leva_credencial(self):
        for cabecalho in ("Authorization", "x-api-key", "X-API-KEY", "Cookie", "Proxy-Authorization"):
            with self.subTest(cabecalho):
                with self.assertRaises(ValueError):
                    rede.abrir("https://exemplo.com/i.sh", metodo="GET", cabecalhos={cabecalho: "segredo"},
                               publico=True)

    def test_pedido_com_chave_continua_sem_seguir_para_outro_host(self):
        # O modo público não vaza para os pedidos com chave: eles usam o abridor de sempre.
        pedido = urllib.request.Request("https://api.exemplo.com/v1")
        self.assertIsNone(rede._SoMesmaOrigem().redirect_request(
            pedido, None, 302, "Found", {}, "https://outro.exemplo.com/v1"))

    def test_o_modo_publico_usa_o_abridor_proprio(self):
        with mock.patch.object(rede, "_ABRIDOR_PUBLICO") as publico, mock.patch.object(rede, "_ABRIDOR") as comum:
            rede.abrir("https://exemplo.com/i.sh", metodo="GET", publico=True)
            rede.abrir("https://exemplo.com/api", metodo="GET")
        self.assertEqual(publico.open.call_count, 1)
        self.assertEqual(comum.open.call_count, 1)


class LimitesDeTamanhoTest(unittest.TestCase):
    def test_json_grande_demais(self):
        with ServidorFalso() as srv, mock.patch.object(rede, "_JSON_MAXIMO", 100):
            srv.rota("GET", "/g", json_resp({"x": "a" * 500}))
            with self.assertRaises(erros.ErroConteudo) as ctx:
                rede.json_get(srv.url + "/g", provedor=provedor())
        self.assertIn("grande demais", ctx.exception.mensagem)

    def test_linha_de_stream_grande_demais(self):
        with ServidorFalso() as srv, mock.patch.object(rede, "_LINHA_SSE_MAXIMA", 50):
            srv.rota("POST", "/s", sse_resp({"x": "a" * 200}))
            with rede.abrir(srv.url + "/s", corpo={}) as resp:
                with self.assertRaises(erros.ErroConteudo):
                    list(rede.eventos_sse(resp, provedor=provedor()))

    def test_stream_grande_demais_no_total(self):
        with ServidorFalso() as srv, mock.patch.object(rede, "_STREAM_MAXIMO", 100):
            srv.rota("POST", "/s", sse_resp(*({"n": n} for n in range(50))))
            with rede.abrir(srv.url + "/s", corpo={}) as resp:
                eventos = []
                with self.assertRaises(erros.ErroConteudo):
                    for evento in rede.eventos_sse(resp, provedor=provedor()):
                        eventos.append(evento)
        self.assertTrue(0 < len(eventos) < 50)


class SseTest(unittest.TestCase):
    def ler(self, *blocos, **kw):
        with ServidorFalso() as srv:
            srv.rota("POST", "/s", sse_resp(*blocos, **kw))
            resp = rede.abrir(srv.url + "/s", corpo={})
            with resp:
                return list(rede.eventos_sse(resp))

    def test_data_e_done(self):
        self.assertEqual(self.ler({"a": 1}, {"b": 2}, "[DONE]", {"c": 3}),
                         [(None, '{"a": 1}'), (None, '{"b": 2}')])

    def test_event_e_comentarios(self):
        saida = self.ler(": OPENROUTER PROCESSING\n\n", {"type": "message_start", "x": 1}, {"type": "ping"},
                         com_evento=True)
        self.assertEqual([e for e, _ in saida], ["message_start", "ping"])

    def test_cancel_check_interrompe(self):
        class Parou(BaseException):
            pass

        def cancelar():
            raise Parou()

        with ServidorFalso() as srv:
            srv.rota("POST", "/s", sse_resp({"a": 1}))
            with rede.abrir(srv.url + "/s", corpo={}) as resp:
                with self.assertRaises(Parou):
                    list(rede.eventos_sse(resp, cancel_check=cancelar))


class BaseTest(unittest.TestCase):
    def test_mesclar_profundo_sem_mexer_no_original(self):
        a = {"provider": {"data_collection": "allow", "x": 1}, "t": 1}
        b = {"provider": {"data_collection": "deny"}, "u": 2}
        self.assertEqual(base.mesclar(a, b), {"provider": {"data_collection": "deny", "x": 1}, "t": 1, "u": 2})
        self.assertEqual(a["provider"]["data_collection"], "allow")

    def test_adaptador_desconhecido(self):
        with self.assertRaises(erros.ErroConfiguracao):
            base.criar_adaptador(base.Provedor(id="x", nome="X", protocolo="marciano"))

    def test_provedor_precisa_chave(self):
        self.assertTrue(provedor().precisa_chave)
        self.assertFalse(base.Provedor(id="l", nome="L", protocolo="openai", auth={"tipo": "nenhuma"}).precisa_chave)

    def test_alvo_local(self):
        self.assertTrue(base.Alvo(base.Provedor(id="local", nome="Local", protocolo="openai")).local)
        self.assertFalse(base.Alvo(provedor()).local)


if __name__ == "__main__":
    unittest.main()
