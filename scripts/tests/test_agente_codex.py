import json
import os
import sys
import tempfile
import threading
import time
import unittest

from clippit_ia import erros
from clippit_ia.agente import NivelIndisponivel, ProtocoloIndisponivel, criar_sessao
from tests.test_agente_util import FAKE_CODEX, params_codex, params_codex_cenario


class Cancelado(Exception):
    pass


class CodexAgenteTest(unittest.TestCase):
    def _sem_mudar(self, passos, pensando, texto):
        pass

    def test_completo_simples(self):
        s = criar_sessao(params_codex("simple"))
        r = s.enviar("oi", self._sem_mudar)
        self.assertEqual(r.fim, "completo")
        self.assertIn("Olá", r.texto)
        self.assertTrue(any(p["ferramenta"] == "comando" for p in r.passos))
        self.assertFalse(s.aberta)

    def test_thread_start_argv_por_acesso(self):
        for nivel, ap, sb in (
            ("perguntar", "on-request", "read-only"),
            ("leitura", "never", "read-only"),
            ("automatico", "on-request", "workspace-write"),
            ("total", "never", "danger-full-access"),
            ("edicoes", "on-request", "read-only"),
        ):
            os.environ["CLIPPIT_FAKE_CENARIO"] = "simple"
            s = criar_sessao(params_codex("simple", acesso=nivel))
            r = s.enviar("x", self._sem_mudar)
            self.assertEqual(r.fim, "completo", nivel)

    def test_aprovacao_depois_de_turn_completed(self):
        s = criar_sessao(params_codex("aprovacao_apos_completo"))
        r = s.enviar("faça", self._sem_mudar)
        self.assertEqual(r.fim, "aprovacao")
        self.assertIsNotNone(r.aprovacao)

    def test_aprovacao_suspensa(self):
        s = criar_sessao(params_codex("aprovacao_comando"))
        r1 = s.enviar("faça", self._sem_mudar)
        self.assertEqual(r1.fim, "aprovacao")
        self.assertTrue(s.aberta)
        self.assertEqual(r1.aprovacao.tipo, "comando")
        self.assertEqual(r1.aprovacao.titulo, "O Codex quer rodar um comando")
        # O cartão mostra o comando que vai rodar, não o `zsh -lc '…'` que o Codex põe em volta.
        self.assertEqual(r1.aprovacao.detalhe.splitlines(), ["rm arquivo.txt", "(pasta: /home/ana)", "limpar"])
        r2 = s.responder(r1.aprovacao.id, "negar", self._sem_mudar)
        self.assertEqual(r2.fim, "completo")
        self.assertFalse(s.aberta)

    def test_aprovacao_id_invalido(self):
        s = criar_sessao(params_codex("aprovacao_comando"))
        r1 = s.enviar("x", self._sem_mudar)
        with self.assertRaises(ValueError):
            s.responder("id-inexistente", "permitir", self._sem_mudar)
        with self.assertRaises(ValueError):
            s.responder(r1.aprovacao.id, "inventado", self._sem_mudar)

    def test_politica_mentirosa(self):
        s = criar_sessao(params_codex("politica_mentirosa"))
        with self.assertRaises(ProtocoloIndisponivel):
            s.enviar("x", self._sem_mudar)
        self.assertFalse(s.aberta)

    def test_automatico_sem_revisao_automatica_e_nivel_indisponivel(self):
        """O Codex fala o protocolo mas não aceitou o revisor automático: falta o nível, não o protocolo."""
        s = criar_sessao(params_codex("auto_indisponivel", acesso="automatico"))
        with self.assertRaises(NivelIndisponivel) as ctx:
            s.enviar("x", self._sem_mudar)
        self.assertIn("automático", str(ctx.exception))
        self.assertFalse(s.aberta)
        # E vale como "protocolo indisponível" para quem só conhece esse (o aviso de programa antigo).
        self.assertIsInstance(ctx.exception, ProtocoloIndisponivel)

    def test_nivel_que_nao_depende_do_revisor_segue_normal_no_mesmo_codex(self):
        s = criar_sessao(params_codex("auto_indisponivel", acesso="perguntar"))
        self.assertEqual(s.enviar("x", self._sem_mudar).fim, "completo")

    def test_politica_diferente_do_pedido_continua_sendo_protocolo_indisponivel(self):
        s = criar_sessao(params_codex("politica_mentirosa", acesso="automatico"))
        with self.assertRaises(ProtocoloIndisponivel) as ctx:
            s.enviar("x", self._sem_mudar)
        self.assertNotIsInstance(ctx.exception, NivelIndisponivel)

    def test_request_user_input(self):
        s = criar_sessao(params_codex("request_user_input"))
        r = s.enviar("onde", self._sem_mudar)
        self.assertEqual(r.fim, "completo")
        self.assertIn("Qual pasta", r.texto)

    def test_request_user_input_responde_json_rpc(self):
        with tempfile.NamedTemporaryFile("w+", delete=False) as tmp:
            caminho = tmp.name
        try:
            s = criar_sessao(params_codex_cenario("request_user_input", out_path=caminho))
            s.enviar("onde", self._sem_mudar)
            with open(caminho, encoding="utf-8") as f:
                linhas = [json.loads(ln) for ln in f if ln.strip()]
            ui = next(x["user_input"] for x in linhas if "user_input" in x)
            self.assertIn("answers", ui)
            self.assertIn("q1", ui["answers"])
            self.assertEqual(ui["answers"]["q1"], {"answers": []})
        finally:
            os.unlink(caminho)

    def test_permissoes_aprovacao_formato(self):
        decisoes = (
            ("permitir", {"permissions": {"network": {"enabled": True}}, "scope": "turn"}),
            ("sessao", {"permissions": {"network": {"enabled": True}}, "scope": "session"}),
            ("negar", {"permissions": {}, "scope": "turn"}),
        )
        for decisao, esperado in decisoes:
            with self.subTest(decisao=decisao):
                with tempfile.NamedTemporaryFile("w+", delete=False) as tmp:
                    caminho = tmp.name
                try:
                    s = criar_sessao(params_codex_cenario("permissoes_aprovacao", out_path=caminho))
                    r1 = s.enviar("x", self._sem_mudar)
                    self.assertEqual(r1.fim, "aprovacao")
                    self.assertEqual(r1.aprovacao.tipo, "permissao")
                    self.assertIn("rede", r1.aprovacao.detalhe.lower())
                    s.responder(r1.aprovacao.id, decisao, self._sem_mudar)
                    with open(caminho, encoding="utf-8") as f:
                        apr = next(json.loads(ln)["aprovacao"] for ln in f if "aprovacao" in ln)
                    self.assertEqual(apr, esperado)
                finally:
                    os.unlink(caminho)

    def test_tool_call_resposta_no_esquema(self):
        with tempfile.NamedTemporaryFile("w+", delete=False) as tmp:
            caminho = tmp.name
        try:
            r = criar_sessao(params_codex_cenario("tool_call", out_path=caminho)).enviar("x", self._sem_mudar)
            self.assertEqual(r.fim, "completo")
            with open(caminho, encoding="utf-8") as f:
                tc = next(json.loads(ln)["tool_call"] for ln in f if "tool_call" in ln)
            self.assertEqual(tc, {"contentItems": [], "success": False})
        finally:
            os.unlink(caminho)

    def test_saida_comando_redigida(self):
        r = criar_sessao(params_codex("saida_segredo")).enviar("x", self._sem_mudar)
        p = next(x for x in r.passos if x["ferramenta"] == "comando")
        self.assertNotIn("sk-", p.get("resumo") or "")
        self.assertIn("***", p.get("resumo") or "")

    def test_auth(self):
        s = criar_sessao(params_codex("auth"))
        with self.assertRaises(erros.ErroAutenticacao):
            s.enviar("x", self._sem_mudar)

    def test_processo_morre(self):
        s = criar_sessao(params_codex("morte"))
        with self.assertRaises(erros.ErroServidor):
            s.enviar("x", self._sem_mudar)
        self.assertFalse(s.aberta)

    def test_sem_app_server(self):
        p = params_codex("sem_app")
        s = criar_sessao(p)
        with self.assertRaises(ProtocoloIndisponivel):
            s.enviar("x", self._sem_mudar)

    def test_programa_sem_subcomando(self):
        p = params_codex("simple", programa=[sys.executable, FAKE_CODEX])
        criar_sessao(p)
        # argv errado: sem app-server no fake quando CENARIO=sem_app
        p2 = params_codex("simple")
        p2 = ParametrosSessao(**{**p2.__dict__, "programa": [sys.executable, "-c", "import sys; sys.stderr.write('nope'); sys.exit(0)"]})
        s2 = criar_sessao(p2)
        with self.assertRaises((ProtocoloIndisponivel, erros.ErroServidor)):
            s2.enviar("x", self._sem_mudar)

    def test_cancel_check(self):
        n = {"i": 0}

        def cancel():
            n["i"] += 1
            if n["i"] > 3:
                raise Cancelado()

        p = params_codex("streaming", cancel_check=cancel)
        s = criar_sessao(p)
        with self.assertRaises(Cancelado):
            s.enviar("demora", self._sem_mudar)
        self.assertFalse(s.aberta)

    def test_interromper_outra_thread(self):
        s = criar_sessao(params_codex("streaming"))
        out = {}

        def rodar():
            try:
                out["r"] = s.enviar("x", self._sem_mudar)
            except erros.ErroProvedor as e:
                out["e"] = e

        t = threading.Thread(target=rodar)
        t.start()
        time.sleep(0.05)
        s.interromper()
        t.join(timeout=3)
        self.assertFalse(s.aberta)

    def test_fechar_nao_deixa_zumbi(self):
        s = criar_sessao(params_codex("aprovacao_comando"))
        s.enviar("x", self._sem_mudar)
        self.assertTrue(s.aberta)
        pid = s._proc.pid  # type: ignore
        s.fechar()
        with self.assertRaises(ProcessLookupError):
            os.kill(pid, 0)

    def test_uso_tokens(self):
        s = criar_sessao(params_codex("simple"))
        r = s.enviar("x", self._sem_mudar)
        self.assertEqual(r.uso, {"tokens_entrada": 10, "tokens_saida": 5})


from clippit_ia.agente import ParametrosSessao