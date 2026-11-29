"""Os modelos e os níveis de esforço que o Claude Code e o Codex oferecem: perguntados ao próprio programa.

Os programas aqui são falsos (scripts que respondem como os de verdade respondem): nenhum teste usa a conta
de ninguém nem a internet.
"""

import json
import os
import sys
import tempfile
import time
import unittest

from clippit_ia import erros
from clippit_ia.adaptadores import cli_modelos
from clippit_ia.adaptadores.cli import AdaptadorCli

from .test_adaptador_cli import _escrever_fake, _provedor_claude, _provedor_codex

NIVEIS = ["low", "medium", "high", "xhigh", "max"]


def claude(valor, nome, descricao="", niveis=None):
    """Um item de `models` na resposta do `initialize` do Claude Code."""
    item = {"value": valor, "displayName": nome, "description": descricao, "supportsEffort": bool(niveis)}
    if niveis:
        item["supportedEffortLevels"] = niveis
    return item


MODELOS_CLAUDE = [
    claude("default", "Default (recommended)", "Opus 5.5 · Best for everyday, complex tasks", NIVEIS),
    claude("opus", "Opus 5.5", "For complex work and everyday tasks", NIVEIS),
    claude("fable", "Fable 5.2", "For your toughest challenges", NIVEIS),
    claude("claude-opus-4-7", "Opus 4.7", "Best for everyday, complex tasks", NIVEIS),
    claude("claude-opus-4-6", "Opus 4.6", "Best for everyday, complex tasks", ["low", "medium", "high", "max"]),
    claude("claude-haiku-4-5-20251001", "Haiku 4.5", "Fastest for quick answers"),
]

CODEX_CATALOGO = {"models": [
    {"slug": "gpt-reserve", "display_name": "GPT-Reserve", "visibility": "hide", "priority": 1,
     "default_reasoning_level": "medium", "supported_reasoning_levels": [{"effort": e} for e in NIVEIS]},
    {"slug": "gpt-5.6-terra", "display_name": "GPT-5.6-Terra", "description": "Balanced model", "visibility": "list",
     "priority": 3, "default_reasoning_level": "medium",
     "supported_reasoning_levels": [{"effort": e, "description": "x"} for e in NIVEIS + ["ultra"]]},
    {"slug": "gpt-6-luna", "display_name": "GPT-6-Luna", "description": "Fast model", "visibility": "list",
     "priority": 2, "default_reasoning_level": "high",
     "supported_reasoning_levels": [{"effort": e} for e in NIVEIS]},
    {"slug": "--perigoso", "display_name": "Parece opção", "visibility": "list", "priority": 0},
    "isto não é um modelo",
]}


class ModelosClaudeTest(unittest.TestCase):
    def setUp(self):
        self.modelos = {m["id"]: m for m in cli_modelos.modelos_claude(MODELOS_CLAUDE)}

    def test_padrao_alias_e_versao_com_nome_legivel(self):
        self.assertEqual(list(self.modelos), ["padrao", "opus", "fable", "claude-opus-4-7", "claude-opus-4-6",
                                              "claude-haiku-4-5-20251001"])
        self.assertEqual(self.modelos["padrao"]["nome"], "Padrão da assinatura")
        self.assertEqual(self.modelos["padrao"]["descricao"], "Opus 5.5 · Best for everyday, complex tasks")
        # O apelido acompanha a versão mais nova da família; a versão fixa é só aquela.
        self.assertEqual(self.modelos["opus"]["nome"], "Opus 5.5 (mais recente)")
        self.assertEqual(self.modelos["fable"]["nome"], "Fable 5.2 (mais recente)")
        self.assertEqual(self.modelos["claude-opus-4-7"]["nome"], "Opus 4.7")

    def test_cada_modelo_tem_os_niveis_que_aceita(self):
        self.assertEqual(self.modelos["opus"]["esforcos"], NIVEIS)
        self.assertEqual(self.modelos["claude-opus-4-6"]["esforcos"], ["low", "medium", "high", "max"])
        # Haiku 4.5 não tem a escolha: o painel não mostra o seletor.
        self.assertEqual(self.modelos["claude-haiku-4-5-20251001"]["esforcos"], [])
        # O Claude Code não diz qual é o nível dele quando nada é pedido.
        self.assertIsNone(self.modelos["opus"]["esforco_padrao"])

    def test_o_que_parece_opcao_de_linha_de_comando_fica_de_fora(self):
        lixo = [claude("--dangerous", "x"), claude("", "vazio"), claude("com espaço", "y"), "texto", None,
                claude("opus[1m]", "Opus 5.5 (1M)", niveis=NIVEIS)]
        ids = [m["id"] for m in cli_modelos.modelos_claude(lixo)]
        self.assertEqual(ids, ["opus[1m]"])  # colchetes são do Claude Code (contexto de 1M)

    def test_nivel_que_nao_e_palavra_simples_some(self):
        sujo = [claude("opus", "Opus", niveis=["low", "--flag", "high high", "HIGH", "high", ""])]
        self.assertEqual(cli_modelos.modelos_claude(sujo)[0]["esforcos"], ["low", "high"])

    def test_resposta_sem_lista(self):
        self.assertEqual(cli_modelos.modelos_claude(None), [])
        self.assertEqual(cli_modelos.modelos_claude([]), [])


class ModelosCodexTest(unittest.TestCase):
    def setUp(self):
        self.lista = cli_modelos.modelos_codex(CODEX_CATALOGO["models"])
        self.modelos = {m["id"]: m for m in self.lista}

    def test_so_o_que_o_menu_do_codex_mostra_do_mais_importante_ao_menos(self):
        # `gpt-reserve` é escondido (hide); `--perigoso` parece opção; "padrao" abre a lista.
        self.assertEqual([m["id"] for m in self.lista], ["padrao", "gpt-6-luna", "gpt-5.6-terra"])
        self.assertEqual(self.modelos["gpt-6-luna"]["nome"], "GPT-6-Luna")
        self.assertEqual(self.modelos["gpt-6-luna"]["descricao"], "Fast model")

    def test_niveis_e_o_padrao_de_cada_modelo(self):
        self.assertEqual(self.modelos["gpt-6-luna"]["esforcos"], NIVEIS)
        self.assertEqual(self.modelos["gpt-6-luna"]["esforco_padrao"], "high")
        self.assertEqual(self.modelos["gpt-5.6-terra"]["esforcos"], NIVEIS + ["ultra"])
        self.assertEqual(self.modelos["gpt-5.6-terra"]["esforco_padrao"], "medium")

    def test_padrao_da_assinatura_so_oferece_o_nivel_que_todos_aceitam(self):
        padrao = self.modelos["padrao"]
        self.assertEqual(padrao["nome"], "Padrão da assinatura")
        self.assertEqual(padrao["esforcos"], NIVEIS)  # `ultra` só o Terra tem
        self.assertIsNone(padrao["esforco_padrao"])

    def test_sem_campo_de_visibilidade_conta_como_visivel(self):
        so_slug = cli_modelos.modelos_codex([{"slug": "gpt-x"}])
        self.assertEqual([m["id"] for m in so_slug], ["padrao", "gpt-x"])
        self.assertEqual(so_slug[1]["nome"], "gpt-x")
        self.assertEqual(so_slug[1]["esforcos"], [])

    def test_catalogo_vazio_ainda_tem_o_padrao(self):
        self.assertEqual([m["id"] for m in cli_modelos.modelos_codex([])], ["padrao"])


class FakeProgramaMixin(unittest.TestCase):
    """Um programa falso numa pasta temporária e variáveis de ambiente que dizem o que ele faz."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.log = os.path.join(self.tmp.name, "chamadas.jsonl")
        self.pid = os.path.join(self.tmp.name, "pid")
        self._env = {}
        self.addCleanup(self._limpar_env)

    def _limpar_env(self):
        for chave in self._env:
            os.environ.pop(chave, None)

    def ambiente(self, **valores):
        for chave, valor in valores.items():
            os.environ[chave] = valor
            self._env[chave] = valor

    def programa(self, corpo: str) -> str:
        caminho = os.path.join(self.tmp.name, "programa-falso")
        cabeca = f'''#!/usr/bin/env {sys.executable}
import json, os, sys, time
modo = os.environ.get("FAKE_MODO", "")
pid = os.environ.get("FAKE_PID", "")
if pid:
    with open(pid, "w") as f:
        f.write(str(os.getpid()))

def anotar(**dados):
    with open(os.environ["FAKE_LOG"], "a") as f:
        f.write(json.dumps({{"argv": sys.argv[1:], "cwd": os.getcwd(),
                             "api_key": os.environ.get("ANTHROPIC_API_KEY"), **dados}}) + "\\n")
'''
        _escrever_fake(caminho, cabeca + corpo)
        self.ambiente(FAKE_LOG=self.log, FAKE_PID=self.pid)
        return caminho

    def chamadas(self):
        with open(self.log, encoding="utf-8") as f:
            return [json.loads(linha) for linha in f if linha.strip()]

    def processo_morreu(self, espera=3.0):
        with open(self.pid, encoding="utf-8") as f:
            pid = int(f.read())
        fim = time.monotonic() + espera
        while time.monotonic() < fim:
            try:
                os.kill(pid, 0)
            except ProcessLookupError:
                return True
            except PermissionError:
                return False
            time.sleep(0.05)
        return False


SONDA_CLAUDE = {"formato": "claude-initialize",
                "args": ["-p", "--input-format", "stream-json", "--output-format", "stream-json"]}
SONDA_CODEX = {"formato": "codex-modelos", "args": ["debug", "models"]}

CORPO_CLAUDE = f'''
pedido = json.loads(sys.stdin.readline())
anotar(pedido=pedido)
if modo == "mudo":
    sys.exit(0)
if modo == "travado":
    time.sleep(60)
resposta = {{"type": "control_response", "response": {{
    "subtype": "success", "request_id": pedido["request_id"],
    "response": {{"models": {MODELOS_CLAUDE!r},
                 "account": {{"email": "ana@example.com", "organization": "Casa da Ana"}}}}}}}}
# Duas linhas numa escrita só (como o programa de verdade pode fazer), depois fica esperando mais pedidos.
saida = [{{"type": "system", "subtype": "init"}}, resposta]
sys.stdout.write("\\n".join(json.dumps(l) for l in saida) + "\\n")
sys.stdout.flush()
time.sleep(30)
'''


class SondaClaudeTest(FakeProgramaMixin):
    def adaptador(self, caminho, **cli):
        return AdaptadorCli(_provedor_claude(cli={"comando": caminho, "sonda": SONDA_CLAUDE, **cli}))

    def test_pergunta_os_modelos_ao_programa_sem_mandar_prompt(self):
        lista = self.adaptador(self.programa(CORPO_CLAUDE)).listar_modelos()
        self.assertEqual([m["id"] for m in lista][:3], ["padrao", "opus", "fable"])
        self.assertEqual(lista[1]["esforcos"], NIVEIS)
        chamada, = self.chamadas()
        self.assertEqual(chamada["pedido"], {"type": "control_request", "request_id": "clippit-modelos",
                                              "request": {"subtype": "initialize"}})
        self.assertEqual(chamada["argv"], SONDA_CLAUDE["args"])
        self.assertNotEqual(chamada["cwd"], os.getcwd())  # numa pasta temporária, nunca nos arquivos da pessoa

    def test_dados_da_conta_nao_saem_do_programa(self):
        lista = self.adaptador(self.programa(CORPO_CLAUDE)).listar_modelos()
        texto = json.dumps(lista, ensure_ascii=False)
        for segredo in ("ana@example.com", "Casa da Ana", "account", "email"):
            self.assertNotIn(segredo, texto)

    def test_nao_usa_a_chave_de_api_do_ambiente(self):
        self.ambiente(ANTHROPIC_API_KEY="sk-ant-do-ambiente-SEGREDO1234567890")
        self.adaptador(self.programa(CORPO_CLAUDE)).listar_modelos()
        self.assertIsNone(self.chamadas()[0]["api_key"])

    def test_programa_que_sai_sem_responder(self):
        self.ambiente(FAKE_MODO="mudo")
        with self.assertRaises(erros.ErroServidor) as ctx:
            self.adaptador(self.programa(CORPO_CLAUDE)).listar_modelos()
        self.assertEqual(ctx.exception.mensagem,
                         "Não consegui perguntar ao Claude Code quais modelos a sua conta tem.")

    def test_programa_travado_acaba_no_tempo_e_nao_fica_rodando(self):
        self.ambiente(FAKE_MODO="travado")
        inicio = time.monotonic()
        with self.assertRaises(erros.ErroServidor):
            self.adaptador(self.programa(CORPO_CLAUDE)).listar_modelos(timeout=1)
        self.assertLess(time.monotonic() - inicio, 6)
        self.assertTrue(self.processo_morreu())

    def test_depois_da_resposta_o_programa_e_encerrado(self):
        self.adaptador(self.programa(CORPO_CLAUDE)).listar_modelos()
        self.assertTrue(self.processo_morreu())

    def test_resposta_sem_lista_de_modelos(self):
        corpo = '''
pedido = json.loads(sys.stdin.readline())
print(json.dumps({"type": "control_response", "response": {"subtype": "success", "request_id": pedido["request_id"],
                                                            "response": {"commands": []}}}), flush=True)
'''
        with self.assertRaises(erros.ErroServidor):
            self.adaptador(self.programa(corpo)).listar_modelos()

    def test_programa_que_recusa_o_pedido(self):
        corpo = '''
pedido = json.loads(sys.stdin.readline())
print(json.dumps({"type": "control_response", "response": {"subtype": "error", "request_id": pedido["request_id"],
                                                            "error": "unknown"}}), flush=True)
'''
        with self.assertRaises(erros.ErroServidor):
            self.adaptador(self.programa(corpo)).listar_modelos()

    def test_resposta_sem_quebra_de_linha_no_fim(self):
        corpo = '''
pedido = json.loads(sys.stdin.readline())
sys.stdout.write(json.dumps({"type": "control_response", "response": {"subtype": "success",
    "request_id": pedido["request_id"], "response": {"models": [{"value": "opus", "displayName": "Opus 5.5"}]}}}))
sys.stdout.flush()
'''
        lista = self.adaptador(self.programa(corpo)).listar_modelos()
        self.assertEqual([m["id"] for m in lista], ["opus"])

    def test_programa_nao_instalado(self):
        with self.assertRaises(erros.ErroConfiguracao) as ctx:
            self.adaptador("comando-inexistente-clippit-xyz").listar_modelos()
        self.assertIn("não está instalado", ctx.exception.mensagem)

    def test_sem_sonda_vale_a_lista_sugerida_do_catalogo(self):
        provedor = _provedor_claude(cli={"comando": "comando-inexistente-clippit-xyz"})
        lista = AdaptadorCli(provedor).listar_modelos()
        # Sem saber a versão, o apelido diz só o que é: a mais nova da família.
        self.assertEqual([(m["id"], m["nome"]) for m in lista],
                         [("padrao", "Padrão da assinatura"), ("sonnet", "Sonnet (mais recente)"),
                          ("haiku", "Haiku (mais recente)")])
        self.assertTrue(all(m["esforcos"] == [] for m in lista))


class SondaCodexTest(FakeProgramaMixin):
    def adaptador(self, caminho):
        return AdaptadorCli(_provedor_codex(cli={"comando": caminho, "sonda": SONDA_CODEX}))

    def corpo(self, so_embutido=False):
        saida = json.dumps(CODEX_CATALOGO)
        return f'''
anotar()
if {so_embutido!r} and "--bundled" not in sys.argv:
    print("sem rede", file=sys.stderr)
    sys.exit(1)
if modo == "vazio":
    print("{{}}")
    sys.exit(0)
print({saida!r})
'''

    def test_le_o_catalogo_do_programa(self):
        lista = self.adaptador(self.programa(self.corpo())).listar_modelos()
        self.assertEqual([m["id"] for m in lista], ["padrao", "gpt-6-luna", "gpt-5.6-terra"])
        self.assertEqual(lista[1]["esforco_padrao"], "high")
        self.assertEqual([c["argv"] for c in self.chamadas()], [["debug", "models"]])

    def test_sem_rede_cai_para_o_catalogo_embutido(self):
        lista = self.adaptador(self.programa(self.corpo(so_embutido=True))).listar_modelos()
        self.assertEqual([m["id"] for m in lista][:2], ["padrao", "gpt-6-luna"])
        self.assertEqual([c["argv"] for c in self.chamadas()], [["debug", "models"], ["debug", "models", "--bundled"]])

    def test_catalogo_vazio_e_erro(self):
        self.ambiente(FAKE_MODO="vazio")
        with self.assertRaises(erros.ErroServidor) as ctx:
            self.adaptador(self.programa(self.corpo())).listar_modelos()
        self.assertEqual(ctx.exception.mensagem,
                         "Não consegui perguntar ao Codex quais modelos a sua conta tem.")

    def test_programa_nao_instalado(self):
        with self.assertRaises(erros.ErroConfiguracao):
            self.adaptador("comando-inexistente-clippit-xyz").listar_modelos()


if __name__ == "__main__":
    unittest.main()
