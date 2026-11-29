import unittest

from clippit_ia import base, erros
from clippit_ia.adaptadores.openai import AdaptadorOpenAI

from .servidor_falso import ServidorFalso, erro_resp, json_resp, sse_resp

CHAVE = "sk-teste-SEGREDO1234567890"


def provedor(**kw):
    padrao = dict(
        id="teste",
        nome="Teste",
        protocolo="openai",
        base_url="http://127.0.0.1:1/v1",
        auth={"tipo": "bearer"},
        modelos={"fonte": {"caminho": "/models"}, "formato": "openai"},
    )
    padrao.update(kw)
    return base.Provedor(**padrao)


def adaptador_com(srv, **kw):
    p = provedor(base_url=srv.url + "/v1", **kw)
    return AdaptadorOpenAI(p, CHAVE)


def req(**kw):
    padrao = dict(modelo="gpt-4o-mini", mensagens=[{"role": "user", "content": "oi"}])
    padrao.update(kw)
    return base.Requisicao(**padrao)


class ExecutarSemStreamTest(unittest.TestCase):
    def test_resposta_completa(self):
        corpo = {
            "model": "gpt-4o-mini",
            "choices": [{
                "message": {
                    "content": "Olá",
                    "tool_calls": [{"id": "c1", "type": "function",
                                    "function": {"name": "f", "arguments": '{"a":1}'}}],
                },
                "finish_reason": "stop",
            }],
            "usage": {"prompt_tokens": 3, "completion_tokens": 5},
        }
        with ServidorFalso() as srv:
            srv.rota("POST", "/v1/chat/completions", json_resp(corpo))
            r = adaptador_com(srv).executar(req())
        self.assertEqual(r["content"], "Olá")
        self.assertEqual(len(r["tool_calls"]), 1)
        self.assertEqual(r["usage"]["prompt_tokens"], 3)
        self.assertEqual(r["finish_reason"], "stop")

    def test_content_none_vira_vazio(self):
        corpo = {"choices": [{"message": {"content": None}, "finish_reason": "stop"}]}
        with ServidorFalso() as srv:
            srv.rota("POST", "/v1/chat/completions", json_resp(corpo))
            r = adaptador_com(srv).executar(req())
        self.assertEqual(r["content"], "")

    def test_content_lista_de_partes(self):
        corpo = {"choices": [{"message": {
            "content": [{"type": "text", "text": "Oi"}, {"type": "image", "url": "x"}],
        }, "finish_reason": "stop"}]}
        with ServidorFalso() as srv:
            srv.rota("POST", "/v1/chat/completions", json_resp(corpo))
            r = adaptador_com(srv).executar(req())
        self.assertEqual(r["content"], "Oi")

    def test_refusal_levanta_erro_conteudo(self):
        corpo = {"choices": [{"message": {"content": None, "refusal": "Política de uso"}, "finish_reason": "stop"}]}
        with ServidorFalso() as srv:
            srv.rota("POST", "/v1/chat/completions", json_resp(corpo))
            with self.assertRaises(erros.ErroConteudo) as ctx:
                adaptador_com(srv).executar(req())
        self.assertIn("Política", str(ctx.exception))

    def test_200_com_error_no_corpo(self):
        with ServidorFalso() as srv:
            srv.rota("POST", "/v1/chat/completions",
                     json_resp({"error": {"code": 429, "message": "limite"}}))
            with self.assertRaises(erros.ErroLimite):
                adaptador_com(srv).executar(req())

    def test_200_com_codigo_de_erro_desconhecido_nao_quebra(self):
        with ServidorFalso() as srv:
            srv.rota("POST", "/v1/chat/completions",
                     json_resp({"error": {"code": "algo_novo", "message": "?"}}))
            with self.assertRaises(erros.ErroServidor):
                adaptador_com(srv).executar(req())

    def test_tool_call_sem_id(self):
        corpo = {"choices": [{"message": {
            "content": "",
            "tool_calls": [{"type": "function", "function": {"name": "x", "arguments": "{}"}}],
        }, "finish_reason": "tool_calls"}]}
        with ServidorFalso() as srv:
            srv.rota("POST", "/v1/chat/completions", json_resp(corpo))
            r = adaptador_com(srv).executar(req())
        self.assertTrue(r["tool_calls"][0]["id"].startswith("call_"))


class StreamTest(unittest.TestCase):
    def test_texto_e_ultimo_on_text(self):
        blocos = [
            {"choices": [{"delta": {"content": "A"}, "finish_reason": None}]},
            {"choices": [{"delta": {"content": "B"}, "finish_reason": None}]},
            {"choices": [{"delta": {}, "finish_reason": "stop"}]},
            "[DONE]",
        ]
        chamadas = []
        with ServidorFalso() as srv:
            srv.rota("POST", "/v1/chat/completions", sse_resp(*blocos))
            r = adaptador_com(srv).executar(req(stream=True, on_text=chamadas.append))
        self.assertEqual(r["content"], "AB")
        self.assertTrue(chamadas)
        self.assertEqual(chamadas[-1], "AB")

    def test_tool_calls_por_index(self):
        blocos = [
            {"choices": [{"delta": {"tool_calls": [
                {"index": 0, "id": "id0", "function": {"name": "foo", "arguments": '{"a"'}}]}}]},
            {"choices": [{"delta": {"tool_calls": [
                {"index": 0, "function": {"arguments": ': 1}'}}]}}]},
            {"choices": [{"delta": {"tool_calls": [
                {"index": 1, "id": "id1", "function": {"name": "bar", "arguments": "{}"}}]}}]},
            "[DONE]",
        ]
        with ServidorFalso() as srv:
            srv.rota("POST", "/v1/chat/completions", sse_resp(*blocos))
            r = adaptador_com(srv).executar(req(stream=True, ferramentas=[{"type": "function",
                                                                           "function": {"name": "foo"}}]))
        self.assertEqual(len(r["tool_calls"]), 2)
        self.assertEqual(r["tool_calls"][0]["function"]["name"], "foo")
        self.assertEqual(r["tool_calls"][0]["function"]["arguments"], '{"a": 1}')
        self.assertEqual(r["tool_calls"][1]["id"], "id1")

    def test_usage_no_pedaco_final(self):
        blocos = [
            {"choices": [{"delta": {"content": "x"}, "finish_reason": None}]},
            {"choices": [], "usage": {"prompt_tokens": 10, "completion_tokens": 2}, "model": "m"},
            "[DONE]",
        ]
        with ServidorFalso() as srv:
            srv.rota("POST", "/v1/chat/completions", sse_resp(*blocos))
            r = adaptador_com(srv).executar(req(stream=True))
        self.assertEqual(r["usage"]["prompt_tokens"], 10)
        self.assertEqual(r["modelo"], "m")

    def test_erro_no_meio_do_stream(self):
        with ServidorFalso() as srv:
            srv.rota("POST", "/v1/chat/completions",
                     sse_resp({"error": {"code": 429, "message": "devagar"}}, "[DONE]"))
            with self.assertRaises(erros.ErroLimite):
                adaptador_com(srv).executar(req(stream=True))

    def test_tool_calls_sem_id_ficam_com_ids_diferentes(self):
        blocos = [
            {"choices": [{"delta": {"tool_calls": [
                {"index": 0, "function": {"name": "foo", "arguments": "{}"}},
                {"index": 1, "function": {"name": "bar", "arguments": "{}"}}]}}]},
            "[DONE]",
        ]
        with ServidorFalso() as srv:
            srv.rota("POST", "/v1/chat/completions", sse_resp(*blocos))
            r = adaptador_com(srv).executar(req(stream=True))
        ids = [c["id"] for c in r["tool_calls"]]
        self.assertEqual(len(set(ids)), 2)

    def test_nome_da_ferramenta_repetido_em_todo_pedaco(self):
        blocos = [
            {"choices": [{"delta": {"tool_calls": [
                {"index": 0, "id": "c", "function": {"name": "foo", "arguments": '{"a":'}}]}}]},
            {"choices": [{"delta": {"tool_calls": [
                {"index": 0, "function": {"name": "foo", "arguments": "1}"}}]}}]},
            "[DONE]",
        ]
        with ServidorFalso() as srv:
            srv.rota("POST", "/v1/chat/completions", sse_resp(*blocos))
            r = adaptador_com(srv).executar(req(stream=True))
        self.assertEqual(r["tool_calls"][0]["function"]["name"], "foo")
        self.assertEqual(r["tool_calls"][0]["function"]["arguments"], '{"a":1}')

    def test_erro_com_codigo_em_texto_no_stream(self):
        with ServidorFalso() as srv:
            srv.rota("POST", "/v1/chat/completions",
                     sse_resp({"error": {"code": "invalid_api_key", "message": "chave ruim"}}, "[DONE]"))
            with self.assertRaises(erros.ErroAutenticacao):
                adaptador_com(srv).executar(req(stream=True))

    def test_cancel_check_propaga(self):
        class Parou(BaseException):
            pass

        n = [0]

        def cancelar():
            n[0] += 1
            if n[0] > 1:
                raise Parou()

        with ServidorFalso() as srv:
            srv.rota("POST", "/v1/chat/completions",
                     sse_resp({"choices": [{"delta": {"content": "a"}}]},
                              {"choices": [{"delta": {"content": "b"}}]}))
            with self.assertRaises(Parou):
                adaptador_com(srv).executar(req(stream=True, cancel_check=cancelar))


class CorpoPedidoTest(unittest.TestCase):
    def test_max_completion_tokens_e_temperatura_ignorar(self):
        with ServidorFalso() as srv:
            srv.rota("POST", "/v1/chat/completions",
                     lambda p: json_resp({"choices": [{"message": {"content": ""}, "finish_reason": "stop"}]}))
            p = provedor(
                base_url=srv.url + "/v1",
                compat={"max_tokens_param": "max_completion_tokens",
                        "temperatura_ignorar": "^(o[0-9]|gpt-5)"},
            )
            AdaptadorOpenAI(p, CHAVE).executar(
                req(modelo="o3-mini", temperatura=0.5, max_tokens=100))
            corpo = srv.pedidos[0].json
            self.assertNotIn("temperature", corpo)
            self.assertEqual(corpo["max_completion_tokens"], 100)

    def test_extras_locais_somente_com_compat(self):
        with ServidorFalso() as srv:
            srv.rota("POST", "/v1/chat/completions",
                     lambda p: json_resp({"choices": [{"message": {"content": ""}, "finish_reason": "stop"}]}))
            adaptador_com(srv, compat={"extras_locais": True}).executar(
                req(extras_locais={"id_slot": 2}))
            self.assertEqual(srv.pedidos[0].json.get("id_slot"), 2)
            adaptador_com(srv).executar(req(extras_locais={"id_slot": 2}))
            self.assertNotIn("id_slot", srv.pedidos[1].json)

    def test_models_array_e_stream_usage(self):
        with ServidorFalso() as srv:
            srv.rota("POST", "/v1/chat/completions",
                     lambda p: json_resp({"choices": [{"message": {"content": ""}, "finish_reason": "stop"}]}))
            adaptador_com(srv, compat={"models_array": True, "stream_usage": True}).executar(
                req(alternativos=["b"], stream=True))
            corpo = srv.pedidos[0].json
            self.assertEqual(corpo["models"], ["gpt-4o-mini", "b"])
            self.assertEqual(corpo["stream_options"], {"include_usage": True})

    def test_sem_enviar_modelo(self):
        with ServidorFalso() as srv:
            srv.rota("POST", "/v1/chat/completions",
                     lambda p: json_resp({"choices": [{"message": {"content": ""}, "finish_reason": "stop"}]}))
            adaptador_com(srv, compat={"enviar_modelo": False}).executar(req())
            self.assertNotIn("model", srv.pedidos[0].json)

    def test_cabecalhos_bearer_header_e_provedor(self):
        with ServidorFalso() as srv:
            srv.rota("POST", "/v1/chat/completions",
                     lambda p: json_resp({"choices": [{"message": {"content": ""}, "finish_reason": "stop"}]}))
            adaptador_com(srv, cabecalhos={"X-Custom": "clippit"}).executar(req())
            h = srv.pedidos[0].cabecalhos
            self.assertIn("authorization", h)
            self.assertIn("bearer", h["authorization"].lower())
            self.assertEqual(h.get("x-custom"), "clippit")

        with ServidorFalso() as srv:
            srv.rota("POST", "/v1/chat/completions",
                     lambda p: json_resp({"choices": [{"message": {"content": ""}, "finish_reason": "stop"}]}))
            p = provedor(base_url=srv.url + "/v1", auth={"tipo": "header", "cabecalho": "X-Api-Key"})
            AdaptadorOpenAI(p, CHAVE).executar(req())
            self.assertEqual(srv.pedidos[0].cabecalhos.get("x-api-key"), CHAVE)


class ErrosHttpTest(unittest.TestCase):
    def test_status_http(self):
        for status, tipo in [(401, erros.ErroAutenticacao), (402, erros.ErroCredito),
                               (429, erros.ErroLimite), (500, erros.ErroServidor)]:
            with self.subTest(status=status):
                with ServidorFalso() as srv:
                    srv.rota("POST", "/v1/chat/completions", erro_resp(status, "falhou",
                                                                      {"Retry-After": "3"} if status == 429 else None))
                    with self.assertRaises(tipo):
                        adaptador_com(srv).executar(req())

    def test_chave_nao_aparece_no_erro(self):
        with ServidorFalso() as srv:
            srv.rota("POST", "/v1/chat/completions", erro_resp(401, f"key {CHAVE} invalida"))
            with self.assertRaises(erros.ErroAutenticacao) as ctx:
                adaptador_com(srv).executar(req())
            texto = ctx.exception.mensagem + (ctx.exception.detalhe or "")
            self.assertNotIn(CHAVE, texto)

    def test_falta_chave_antes_da_rede(self):
        with ServidorFalso() as srv:
            srv.rota("POST", "/v1/chat/completions", json_resp({}))
            with self.assertRaises(erros.ErroConfiguracao):
                AdaptadorOpenAI(provedor(base_url=srv.url + "/v1"), None).executar(req())
        self.assertEqual(len(srv.pedidos), 0)


class ListarModelosTest(unittest.TestCase):
    def test_openrouter(self):
        dados = {"data": [{
            "id": "meta/llama:free",
            "name": "Llama",
            "context_length": 8000,
            "pricing": {"prompt": "0", "completion": "0"},
            "supported_parameters": ["tools"],
            "architecture": {"input_modalities": ["text", "image"], "output_modalities": ["text"]},
        }, {
            "id": "só-imagem",
            "architecture": {"output_modalities": ["image"]},
        }]}
        with ServidorFalso() as srv:
            srv.rota("GET", "/v1/models", json_resp(dados))
            lista = adaptador_com(srv, modelos={"fonte": {"caminho": "/models"}, "formato": "openrouter"}).listar_modelos()
        self.assertEqual(len(lista), 1)
        self.assertTrue(lista[0]["gratis"])
        self.assertTrue(lista[0]["tools"])
        self.assertTrue(lista[0]["visao"])

    def test_openrouter_preco_por_milhao_e_roteador_sem_preco(self):
        texto = {"architecture": {"output_modalities": ["text"]}}
        dados = {"data": [
            {"id": "a/pago", "pricing": {"prompt": "0.00000015", "completion": "0.0000006"}, **texto},
            # Roteador: a API manda "-1" porque o preço depende de quem responder.
            {"id": "openrouter/auto", "pricing": {"prompt": "-1", "completion": "-1"}, **texto},
            {"id": "b/sem-preco", **texto},
        ]}
        with ServidorFalso() as srv:
            srv.rota("GET", "/v1/models", json_resp(dados))
            lista = adaptador_com(srv, modelos={"fonte": {"caminho": "/models"}, "formato": "openrouter"}).listar_modelos()
        por_id = {m["id"]: m for m in lista}
        self.assertAlmostEqual(por_id["a/pago"]["preco"]["entrada"], 0.15)
        self.assertAlmostEqual(por_id["a/pago"]["preco"]["saida"], 0.6)
        self.assertFalse(por_id["a/pago"]["gratis"])
        for mid in ("openrouter/auto", "b/sem-preco"):
            self.assertEqual(por_id[mid]["preco"], {"entrada": None, "saida": None}, mid)
            self.assertFalse(por_id[mid]["gratis"], mid)

    def test_openai_e_lista_raiz(self):
        with ServidorFalso() as srv:
            srv.rota("GET", "/v1/models", json_resp({"data": [
                {"id": "gpt-4o"}, {"id": "text-embedding-3-small"}, {"id": "whisper-1"},
            ]}))
            lista = adaptador_com(srv).listar_modelos()
        ids = [m["id"] for m in lista]
        self.assertIn("gpt-4o", ids)
        self.assertNotIn("text-embedding-3-small", ids)
        self.assertTrue(next(m for m in lista if m["id"] == "gpt-4o")["visao"])

        with ServidorFalso() as srv:
            srv.rota("GET", "/v1/models", json_resp([{"id": "llama-chat"}, {"id": "x-embed"}]))
            lista = adaptador_com(srv).listar_modelos()
        self.assertEqual([m["id"] for m in lista], ["llama-chat"])

    def test_lista_publica_nao_exige_chave(self):
        with ServidorFalso() as srv:
            srv.rota("GET", "/v1/models", json_resp({"data": [{"id": "a"}]}))
            p = provedor(base_url=srv.url + "/v1",
                         modelos={"fonte": {"caminho": "/models"}, "formato": "openai", "publico": True})
            lista = AdaptadorOpenAI(p, None).listar_modelos()
        self.assertEqual([m["id"] for m in lista], ["a"])

    def test_lista_privada_exige_chave(self):
        with ServidorFalso() as srv:
            srv.rota("GET", "/v1/models", json_resp({"data": []}))
            with self.assertRaises(erros.ErroConfiguracao):
                AdaptadorOpenAI(provedor(base_url=srv.url + "/v1"), None).listar_modelos()
        self.assertEqual(len(srv.pedidos), 0)

    def test_gemini(self):
        dados = {"data": [
            {"id": "models/gemini-2.5-flash", "name": "Flash"},
            {"id": "models/embedding-001"},
        ]}
        with ServidorFalso() as srv:
            srv.rota("GET", "/v1/models", json_resp(dados))
            lista = adaptador_com(
                srv, modelos={"fonte": {"caminho": "/models"}, "formato": "gemini"}).listar_modelos()
        self.assertEqual(lista[0]["id"], "gemini-2.5-flash")
        self.assertTrue(lista[0]["tools"])


class TestarProvedorTest(unittest.TestCase):
    def test_openrouter_key(self):
        with ServidorFalso() as srv:
            srv.rota("GET", "/v1/key", json_resp({
                "data": {"usage": 0.12, "limit": 5.0, "limit_remaining": 4.88, "is_free_tier": False},
            }))
            r = adaptador_com(
                srv,
                auth={"tipo": "bearer", "teste": {"metodo": "GET", "caminho": "/key", "formato": "openrouter"}},
                modelos={"formato": "openrouter"}).testar()
        self.assertTrue(r["ok"])
        self.assertEqual(r["mensagem"], "Chave válida. Usou US$ 0,12 de US$ 5,00.")
        self.assertEqual(r["detalhes"]["restante"], 4.88)

    def test_models_fallback(self):
        with ServidorFalso() as srv:
            srv.rota("GET", "/v1/models", json_resp({"data": [{"id": "a"}, {"id": "b"}]}))
            r = adaptador_com(srv).testar()
        self.assertTrue(r["ok"])
        self.assertIn("2 modelos", r["mensagem"])

    def test_chave_invalida_nao_levanta(self):
        with ServidorFalso() as srv:
            srv.rota("GET", "/v1/models", erro_resp(401, "invalid"))
            r = adaptador_com(srv).testar()
        self.assertFalse(r["ok"])


if __name__ == "__main__":
    unittest.main()