import json
import unittest

from clippit_ia import base, erros
from clippit_ia.adaptadores.anthropic import AdaptadorAnthropic

from .servidor_falso import ServidorFalso, erro_resp, json_resp, sse_resp

CHAVE = "sk-ant-teste-SEGREDO1234567890"


def provedor(**kw):
    padrao = dict(
        id="anthropic",
        nome="Anthropic",
        protocolo="anthropic",
        base_url="http://127.0.0.1:1",
        auth={"tipo": "header", "cabecalho": "x-api-key"},
        modelos={"fonte": {"caminho": "/v1/models"}, "formato": "anthropic"},
    )
    padrao.update(kw)
    return base.Provedor(**padrao)


def adaptador_com(srv, **kw):
    return AdaptadorAnthropic(provedor(base_url=srv.url, **kw), CHAVE)


def req(**kw):
    padrao = dict(modelo="claude-sonnet-4-5", mensagens=[{"role": "user", "content": "oi"}])
    padrao.update(kw)
    return base.Requisicao(**padrao)


class TraducaoMensagensTest(unittest.TestCase):
    def test_corpo_com_system_imagem_tools(self):
        mensagens = [
            {"role": "system", "content": "Regra 1"},
            {"role": "system", "content": "Regra 2"},
            {"role": "user", "content": [
                {"type": "text", "text": "veja"},
                {"type": "image_url", "image_url": {"url": "data:image/png;base64,QUJD"}},
            ]},
            {"role": "assistant", "content": "", "tool_calls": [{
                "id": "tu1", "type": "function",
                "function": {"name": "buscar", "arguments": '{"q":"x"}'},
            }]},
            {"role": "tool", "tool_call_id": "tu1", "content": "resultado"},
            {"role": "tool", "tool_call_id": "tu2", "content": "outro"},
        ]
        with ServidorFalso() as srv:
            srv.rota("POST", "/v1/messages",
                     lambda p: json_resp(_resposta_vazia()))
            adaptador_com(srv).executar(req(mensagens=mensagens, ferramentas=[
                {"type": "function", "function": {"name": "buscar", "parameters": {"type": "object"}}}]))
            corpo = srv.pedidos[0].json
        self.assertEqual(corpo["system"], "Regra 1\n\nRegra 2")
        self.assertEqual(corpo["max_tokens"], 1024)
        user0 = corpo["messages"][0]
        self.assertEqual(user0["role"], "user")
        tipos = [b["type"] for b in user0["content"]]
        self.assertIn("image", tipos)
        # dois tool_result na mesma mensagem user
        tool_users = [m for m in corpo["messages"] if m["role"] == "user" and
                      any(b.get("type") == "tool_result" for b in m.get("content", []))]
        self.assertEqual(len(tool_users), 1)
        self.assertEqual(len(tool_users[0]["content"]), 2)

    def test_primeiro_assistant_ganha_user(self):
        with ServidorFalso() as srv:
            srv.rota("POST", "/v1/messages", lambda p: json_resp(_resposta_vazia()))
            adaptador_com(srv).executar(req(mensagens=[
                {"role": "assistant", "content": "ola"},
            ]))
            self.assertEqual(srv.pedidos[0].json["messages"][0]["content"][0]["text"],
                             "(inicio da conversa)")

    def test_texto_vazio_descartado(self):
        with ServidorFalso() as srv:
            srv.rota("POST", "/v1/messages", lambda p: json_resp(_resposta_vazia()))
            adaptador_com(srv).executar(req(mensagens=[
                {"role": "user", "content": ""},
                {"role": "user", "content": "ok"},
            ]))
            users = [m for m in srv.pedidos[0].json["messages"] if m["role"] == "user"]
            self.assertEqual(len(users), 1)

    def test_temperatura_limitada_e_sem_extras_locais(self):
        with ServidorFalso() as srv:
            srv.rota("POST", "/v1/messages", lambda p: json_resp(_resposta_vazia()))
            adaptador_com(srv).executar(req(temperatura=1.5, extras_locais={"id_slot": 1}))
            corpo = srv.pedidos[0].json
            self.assertEqual(corpo["temperature"], 1.0)
            self.assertNotIn("id_slot", corpo)


def _resposta_vazia():
    return {
        "model": "claude-sonnet-4-5",
        "content": [{"type": "text", "text": ""}],
        "stop_reason": "end_turn",
        "usage": {"input_tokens": 1, "output_tokens": 0},
    }


class ExecutarAnthropicTest(unittest.TestCase):
    def test_sem_stream(self):
        corpo = {
            "model": "claude-sonnet-4-5",
            "content": [
                {"type": "text", "text": "Resposta"},
                {"type": "tool_use", "id": "tu1", "name": "f", "input": {"x": 1}},
            ],
            "stop_reason": "tool_use",
            "usage": {"input_tokens": 4, "output_tokens": 6},
        }
        with ServidorFalso() as srv:
            srv.rota("POST", "/v1/messages", json_resp(corpo))
            r = adaptador_com(srv).executar(req())
        self.assertEqual(r["content"], "Resposta")
        self.assertEqual(r["finish_reason"], "tool_calls")
        self.assertEqual(json.loads(r["tool_calls"][0]["function"]["arguments"]), {"x": 1})

    def test_stream_texto(self):
        blocos = [
            {"type": "message_start", "message": {"model": "m", "usage": {"input_tokens": 3}}},
            {"type": "content_block_start", "index": 0,
             "content_block": {"type": "text", "text": ""}},
            {"type": "content_block_delta", "index": 0,
             "delta": {"type": "text_delta", "text": "Oi"}},
            {"type": "content_block_stop", "index": 0},
            {"type": "message_delta", "delta": {"stop_reason": "end_turn"},
             "usage": {"output_tokens": 2}},
            {"type": "message_stop"},
        ]
        chamadas = []
        with ServidorFalso() as srv:
            srv.rota("POST", "/v1/messages", sse_resp(*blocos, com_evento=True))
            r = adaptador_com(srv).executar(req(stream=True, on_text=chamadas.append))
        self.assertEqual(r["content"], "Oi")
        self.assertEqual(r["finish_reason"], "stop")
        self.assertEqual(chamadas[-1], "Oi")

    def test_stream_tool_use(self):
        blocos = [
            {"type": "message_start", "message": {"model": "m", "usage": {"input_tokens": 1}}},
            {"type": "content_block_start", "index": 0,
             "content_block": {"type": "tool_use", "id": "tu9", "name": "calc"}},
            {"type": "content_block_delta", "index": 0,
             "delta": {"type": "input_json_delta", "partial_json": '{"n":'}},
            {"type": "content_block_delta", "index": 0,
             "delta": {"type": "input_json_delta", "partial_json": '3}'}},
            {"type": "content_block_stop", "index": 0},
            {"type": "message_delta", "delta": {"stop_reason": "tool_use"},
             "usage": {"output_tokens": 5}},
            {"type": "message_stop"},
        ]
        with ServidorFalso() as srv:
            srv.rota("POST", "/v1/messages", sse_resp(*blocos, com_evento=True))
            r = adaptador_com(srv).executar(req(stream=True))
        self.assertEqual(r["tool_calls"][0]["function"]["name"], "calc")
        self.assertEqual(r["tool_calls"][0]["function"]["arguments"], '{"n":3}')
        self.assertEqual(r["finish_reason"], "tool_calls")

    def test_evento_error(self):
        with ServidorFalso() as srv:
            srv.rota("POST", "/v1/messages", sse_resp(
                {"type": "error", "error": {"type": "rate_limit_error", "message": "lento"}},
                com_evento=True))
            with self.assertRaises(erros.ErroLimite):
                adaptador_com(srv).executar(req(stream=True))

    def test_headers(self):
        with ServidorFalso() as srv:
            srv.rota("POST", "/v1/messages", lambda p: json_resp(_resposta_vazia()))
            adaptador_com(srv).executar(req())
            h = srv.pedidos[0].cabecalhos
            self.assertEqual(h.get("x-api-key"), CHAVE)
            self.assertEqual(h.get("anthropic-version"), "2023-06-01")

    def test_falta_chave(self):
        with ServidorFalso() as srv:
            srv.rota("POST", "/v1/messages", json_resp({}))
            with self.assertRaises(erros.ErroConfiguracao):
                AdaptadorAnthropic(provedor(base_url=srv.url), None).executar(req())
        self.assertEqual(len(srv.pedidos), 0)

    def test_max_tokens_custom(self):
        with ServidorFalso() as srv:
            srv.rota("POST", "/v1/messages", lambda p: json_resp(_resposta_vazia()))
            adaptador_com(srv).executar(req(max_tokens=512))
            self.assertEqual(srv.pedidos[0].json["max_tokens"], 512)


class ListarTestarAnthropicTest(unittest.TestCase):
    def test_listar_modelos(self):
        with ServidorFalso() as srv:
            srv.rota("GET", "/v1/models", json_resp({"data": [
                {"id": "claude-sonnet-4-5", "display_name": "Sonnet 4.5"},
            ]}))
            lista = adaptador_com(srv).listar_modelos()
        self.assertEqual(lista[0]["nome"], "Sonnet 4.5")
        self.assertTrue(lista[0]["tools"])

    def test_testar_ok_e_falha(self):
        with ServidorFalso() as srv:
            srv.rota("GET", "/v1/models", json_resp({"data": [{"id": "x"}]}))
            r = adaptador_com(srv).testar()
        self.assertTrue(r["ok"])
        self.assertEqual(r["mensagem"], "Conectado.")

        with ServidorFalso() as srv:
            srv.rota("GET", "/v1/models", erro_resp(401, "nope"))
            r = adaptador_com(srv).testar()
        self.assertFalse(r["ok"])


if __name__ == "__main__":
    unittest.main()