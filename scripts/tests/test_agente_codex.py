import json
import os
import sys
import tempfile
import threading
import time
import unittest

from clippit_ia import erros
from clippit_ia.agente import NivelIndisponivel, ProtocoloIndisponivel, criar_sessao
from clippit_ia.agente.codex import SessaoCodex
from tests.test_agente_util import FAKE_CODEX, apagar_saida_fake, params_codex, params_codex_cenario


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
            apagar_saida_fake(caminho)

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
                    apagar_saida_fake(caminho)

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
            apagar_saida_fake(caminho)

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


PNG = b"\x89PNG\r\n\x1a\n"


def evento(metodo: str, item: dict) -> dict:
    return {"method": metodo, "params": {"item": item}}


class CodexImagemTest(unittest.TestCase):
    """Os itens que não são comando nem texto: antes o chat ficava parado, sem mostrar nada."""

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.pasta = os.path.realpath(tmp.name)

    def png(self, nome: str = "praia.png") -> str:
        caminho = os.path.join(self.pasta, nome)
        with open(caminho, "wb") as f:
            f.write(PNG)
        return caminho

    def sessao(self) -> SessaoCodex:
        s = SessaoCodex(params_codex("simple", cwd=self.pasta))
        s._reset_turno()
        return s

    def texto_final(self, s: SessaoCodex, texto: str) -> None:
        item = {"id": "msg-final", "type": "agentMessage", "phase": "final_answer"}
        s._processar_evento(evento("item/started", item))
        s._processar_evento(evento("item/completed", {**item, "text": texto}))

    def test_turno_de_imagem_de_ponta_a_ponta(self):
        # Um processo de verdade: o PNG em base64 vem numa linha de 5 MiB e o texto final traz o markdown quebrado.
        imagem = self.png()
        env = {**os.environ, "CLIPPIT_FAKE_CENARIO": "imagem", "CLIPPIT_FAKE_IMAGEM": imagem,
               "CLIPPIT_FAKE_RESPOSTA": "![Praia ao entardecer](https://)"}
        vistos = []
        s = criar_sessao(params_codex("imagem", ambiente=env, cwd=self.pasta, timeout_total=20.0))
        r = s.enviar("Me gere uma praia", lambda passos, pensando, texto: vistos.append([p["estado"] for p in passos]))
        self.assertEqual(r.fim, "completo")
        passo = next(p for p in r.passos if p["ferramenta"] == "imagem")
        self.assertEqual((passo["titulo"], passo["estado"]), ("Gerando imagem", "feito"))
        self.assertEqual(passo["detalhe"], "Uma praia ao entardecer")
        self.assertEqual([(a["caminho"], a["tipo"], a["acao"]) for a in passo["arquivos"]], [(imagem, "imagem", "gerado")])
        self.assertEqual(r.texto, "Praia ao entardecer")
        self.assertIn(["rodando"], vistos)  # a tela viu o passo rodando antes de ele terminar

    def test_imagem_do_started_ao_completed(self):
        imagem = self.png()
        s = self.sessao()
        s._processar_evento(evento("item/started", {
            "id": "exec-1", "type": "imageGeneration", "status": "in_progress", "revisedPrompt": None, "result": ""}))
        passo = s._passos.obter("exec-1")
        self.assertEqual((passo["ferramenta"], passo["titulo"], passo["estado"]), ("imagem", "Gerando imagem", "rodando"))
        self.assertNotIn("arquivos", passo)

        efeito = s._processar_evento(evento("item/completed", {
            "id": "exec-1", "type": "imageGeneration", "status": "completed", "result": "A" * (5 * 1024 * 1024),
            "revisedPrompt": "Praia simples", "savedPath": imagem, "failure": None}))
        self.assertTrue(efeito.ferramenta_concluiu)
        self.assertEqual((passo["estado"], passo["detalhe"]), ("feito", "Praia simples"))
        self.assertEqual([a["caminho"] for a in passo["arquivos"]], [imagem])
        self.assertEqual(len(s._passos.passos), 1)
        # Os megabytes do PNG não ficam presos na sessão.
        self.assertNotIn("result", s._itens["exec-1"])

    def test_so_o_completed_ja_cria_o_passo_pronto(self):
        imagem = self.png()
        s = self.sessao()
        s._processar_evento(evento("item/completed", {
            "id": "exec-2", "type": "imageGeneration", "status": "completed", "savedPath": imagem}))
        passo = s._passos.obter("exec-2")
        self.assertEqual((passo["titulo"], passo["estado"]), ("Gerando imagem", "feito"))
        self.assertEqual([a["caminho"] for a in passo["arquivos"]], [imagem])

    def test_editar_imagem(self):
        s = self.sessao()
        s._processar_evento(evento("item/started", {
            "id": "exec-3", "type": "imageGeneration", "status": "in_progress", "inputImages": ["/tmp/a.png"]}))
        self.assertEqual(s._passos.obter("exec-3")["titulo"], "Editando imagem")

    def test_sem_cota_de_imagens_mostra_o_erro(self):
        s = self.sessao()
        s._processar_evento(evento("item/completed", {
            "id": "exec-4", "type": "imageGeneration", "status": "failed", "savedPath": self.png(),
            "failure": {"type": "usageLimitExceeded", "limitId": "images", "resetsAt": None}}))
        passo = s._passos.obter("exec-4")
        self.assertEqual((passo["estado"], passo["resumo"]), ("erro", "limite de imagens atingido"))
        self.assertNotIn("arquivos", passo)

    def test_tipo_em_snake_case_tambem_vale(self):
        s = self.sessao()
        s._processar_evento(evento("item/started", {"id": "x", "type": "image_generation", "status": "in_progress"}))
        self.assertEqual(s._passos.obter("x")["ferramenta"], "imagem")

    def test_itens_novos_aparecem_como_passo(self):
        casos = [
            ({"type": "imageView", "path": "/tmp/fotos/gato.png"}, ("imagem", "Olhando imagem", "gato.png")),
            ({"type": "sleep", "durationMs": 2000}, ("espera", "Aguardando", "2.0 s")),
            ({"type": "contextCompaction"}, ("info", "Compactando a conversa", "")),
            ({"type": "collabAgentToolCall", "tool": "spawnAgent", "prompt": "Procure o bug", "status": "completed"},
             ("agente", "Subagente", "spawnAgent: Procure o bug")),
            ({"type": "widgetDoFuturo"}, ("ferramenta", "Usando widgetDoFuturo", "")),
        ]
        for i, (item, (ferramenta, titulo, detalhe)) in enumerate(casos):
            item = {"id": f"novo-{i}", **item}
            with self.subTest(tipo=item["type"]):
                s = self.sessao()
                s._processar_evento(evento("item/started", item))
                passo = s._passos.obter(item["id"])
                self.assertEqual((passo["ferramenta"], passo["titulo"], passo["detalhe"], passo["estado"]),
                                 (ferramenta, titulo, detalhe, "rodando"))
                s._processar_evento(evento("item/completed", item))
                self.assertEqual((passo["estado"], len(s._passos.passos)), ("feito", 1))

    def test_item_novo_que_so_chega_completo(self):
        s = self.sessao()
        s._processar_evento(evento("item/completed", {"id": "z", "type": "sleep", "durationMs": 500}))
        passo = s._passos.obter("z")
        self.assertEqual((passo["titulo"], passo["detalhe"], passo["estado"]), ("Aguardando", "0.5 s", "feito"))

    def test_item_novo_que_falhou(self):
        s = self.sessao()
        s._processar_evento(evento("item/completed", {"id": "w", "type": "widgetDoFuturo", "status": "failed"}))
        self.assertEqual(s._passos.obter("w")["estado"], "erro")

    def test_bastidores_nao_viram_passo(self):
        s = self.sessao()
        for tipo in ("userMessage", "reasoning", "hookPrompt", "functionCallOutput", "plan", "subAgentActivity",
                     "enteredReviewMode", "exitedReviewMode"):
            with self.subTest(tipo=tipo):
                item = {"id": f"b-{tipo}", "type": tipo}
                s._processar_evento(evento("item/started", item))
                s._processar_evento(evento("item/completed", item))
        self.assertEqual(s._passos.passos, [])

    def test_arquivos_que_o_codex_criou_e_editou(self):
        novo, velho = self.png("novo.png"), self.png("velho.png")
        s = self.sessao()
        item = {"id": "fc", "type": "fileChange", "status": "completed", "changes": [
            {"path": "novo.png", "kind": {"type": "add"}},
            {"path": velho, "kind": {"type": "update"}},
            {"path": "apagado.png", "kind": {"type": "delete"}}]}
        s._processar_evento(evento("item/started", {**item, "status": "inProgress"}))
        s._processar_evento(evento("item/completed", item))
        passo = s._passos.obter("fc")
        self.assertEqual([(a["caminho"], a["acao"]) for a in passo["arquivos"]], [(novo, "criado"), (velho, "editado")])

    def test_edicao_negada_nao_mostra_arquivo(self):
        s = self.sessao()
        s._processar_evento(evento("item/completed", {
            "id": "fc", "type": "fileChange", "status": "declined",
            "changes": [{"path": self.png(), "kind": {"type": "add"}}]}))
        passo = s._passos.obter("fc")
        self.assertEqual(passo["estado"], "erro")
        self.assertNotIn("arquivos", passo)


class CodexTextoFinalTest(unittest.TestCase):
    """O texto final do agente e as imagens que ele cita."""

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.pasta = os.path.realpath(tmp.name)
        self.s = SessaoCodex(params_codex("simple", cwd=self.pasta))
        self.s._reset_turno()

    def png(self, nome: str = "praia.png") -> str:
        caminho = os.path.join(self.pasta, nome)
        with open(caminho, "wb") as f:
            f.write(PNG)
        return caminho

    def responder(self, texto: str):
        item = {"id": "msg", "type": "agentMessage", "phase": "final_answer"}
        self.s._processar_evento(evento("item/started", item))
        self.s._processar_evento(evento("item/completed", {**item, "text": texto}))
        return self.s._resultado_completo()

    def test_markdown_de_imagem_quebrado_vira_texto(self):
        r = self.responder("Pronta! ![Praia ao entardecer](https://)")
        self.assertEqual(r.texto, "Pronta! Praia ao entardecer")
        self.assertEqual(r.passos, [])

    def test_imagem_citada_que_nenhum_passo_mostrou_ganha_um_passo(self):
        imagem = self.png()
        r = self.responder(f"Salvei a imagem em {imagem}.")
        passo = r.passos[-1]
        self.assertEqual((passo["ferramenta"], passo["titulo"], passo["estado"]), ("imagem", "Imagem salva", "feito"))
        self.assertEqual([a["caminho"] for a in passo["arquivos"]], [imagem])

    def test_imagem_que_um_passo_ja_mostra_nao_ganha_outro(self):
        imagem = self.png()
        self.s._processar_evento(evento("item/completed", {
            "id": "exec", "type": "imageGeneration", "status": "completed", "savedPath": imagem}))
        r = self.responder(f"Salvei em {imagem}.")
        self.assertEqual([p["titulo"] for p in r.passos], ["Gerando imagem"])

    def test_so_a_imagem_sem_texto_responde_pronto(self):
        self.s._processar_evento(evento("item/completed", {
            "id": "exec", "type": "imageGeneration", "status": "completed", "savedPath": self.png()}))
        self.assertEqual(self.s._resultado_completo().texto, "Pronto.")

    def test_sem_texto_e_sem_arquivo_continua_vazio(self):
        self.assertEqual(self.s._resultado_completo().texto, "")
