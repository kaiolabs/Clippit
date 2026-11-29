import io
import json
import os
import tempfile
import unittest
from types import SimpleNamespace
from unittest import mock

from clippit_ia import comandos, erros, registro
from clippit_ia.agente import limites as cache_limites
from clippit_ia.agente import uso_claude

TOKEN = "sk-ant-oat01-SEGREDO-DE-TESTE"
RESPOSTA = {
    "five_hour": {"utilization": 37.0, "resets_at": "2026-11-28T15:00:00.123456+00:00"},
    "seven_day": {"utilization": 80.0, "resets_at": "2026-11-30T12:00:00Z"},
    "seven_day_opus": None,
    "seven_day_sonnet": {"utilization": 12.5, "resets_at": "2026-11-30T12:00:00Z"},
    "extra_usage": {"is_enabled": False},
}


class _Resp(io.BytesIO):
    def __enter__(self):
        return self

    def __exit__(self, *a):
        return False


def _login(pasta, token=TOKEN, vence_ms=None):
    os.makedirs(pasta, exist_ok=True)
    oauth = {"accessToken": token, "refreshToken": "nao-usar"}
    if vence_ms is not None:
        oauth["expiresAt"] = vence_ms
    with open(os.path.join(pasta, ".credentials.json"), "w", encoding="utf-8") as f:
        json.dump({"claudeAiOauth": oauth}, f)


class LerTokenTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.home = self.tmp.name

    def test_le_o_token_da_pasta_do_claude(self):
        _login(os.path.join(self.home, ".claude"), vence_ms=4_000_000_000_000)
        self.assertEqual(uso_claude.ler_token(self.home, {}, agora=1000.0), TOKEN)

    def test_login_vencido_ou_ausente_nao_vale(self):
        self.assertEqual(uso_claude.ler_token(self.home, {}), "")
        _login(os.path.join(self.home, ".claude"), vence_ms=1000)
        self.assertEqual(uso_claude.ler_token(self.home, {}, agora=5000.0), "")

    def test_respeita_claude_config_dir(self):
        outra = os.path.join(self.home, "outra")
        _login(outra)
        self.assertEqual(uso_claude.ler_token(self.home, {"CLAUDE_CONFIG_DIR": outra}), TOKEN)

    def test_arquivo_quebrado(self):
        pasta = os.path.join(self.home, ".claude")
        os.makedirs(pasta)
        with open(os.path.join(pasta, ".credentials.json"), "w") as f:
            f.write("não é json")
        self.assertEqual(uso_claude.ler_token(self.home, {}), "")


class NormalizarUsoTest(unittest.TestCase):
    def test_cinco_horas_e_semana(self):
        limites = uso_claude.normalizar_uso(RESPOSTA)
        self.assertEqual([l["id"] for l in limites], ["five_hour", "seven_day", "seven_day_sonnet"])
        self.assertEqual(limites[0]["usado_pct"], 37.0)
        self.assertEqual(limites[0]["janela_min"], 300)
        self.assertEqual(limites[0]["reinicia_em"], 1795878000)
        self.assertEqual(limites[1]["janela_min"], 10080)
        self.assertEqual(limites[2]["nome"], "Sonnet")

    def test_lixo_nao_quebra(self):
        self.assertEqual(uso_claude.normalizar_uso(None), [])
        self.assertEqual(uso_claude.normalizar_uso({"five_hour": "x"}), [])
        sem_pct = uso_claude.normalizar_uso({"five_hour": {"utilization": None, "resets_at": "lixo"}})
        self.assertEqual(sem_pct[0]["usado_pct"], None)
        self.assertEqual(sem_pct[0]["reinicia_em"], None)


class LerUsoTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        _login(os.path.join(self.tmp.name, ".claude"))

    def test_vai_so_para_a_anthropic_com_o_token(self):
        chamadas = []

        def falso(url, **kw):
            chamadas.append((url, kw))
            return _Resp(json.dumps(RESPOSTA).encode())

        with mock.patch("clippit_ia.rede.abrir", falso):
            limites = uso_claude.ler_uso(self.tmp.name, {})
        self.assertEqual(len(limites), 3)
        url, kw = chamadas[0]
        self.assertEqual(url, "https://api.anthropic.com/api/oauth/usage")
        self.assertEqual(kw["metodo"], "GET")
        self.assertEqual(kw["cabecalhos"]["Authorization"], f"Bearer {TOKEN}")
        self.assertIn(TOKEN, kw["segredos"])

    def test_sem_login_nao_chama_a_rede(self):
        with tempfile.TemporaryDirectory() as vazio, mock.patch("clippit_ia.rede.abrir") as abrir:
            with self.assertRaises(erros.ErroProvedor):
                uso_claude.ler_uso(vazio, {})
        abrir.assert_not_called()

    def test_o_erro_nunca_leva_o_token(self):
        with mock.patch("clippit_ia.rede.abrir", side_effect=erros.ErroProvedor(f"401 {TOKEN}")):
            with self.assertRaises(erros.ErroProvedor):
                uso_claude.ler_uso(self.tmp.name, {})


class ContaClaudeAoVivoTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.bin = os.path.join(self.tmp.name, "bin")
        os.makedirs(self.bin)
        caminho = os.path.join(self.bin, "claude")
        with open(caminho, "w", encoding="utf-8") as f:
            f.write("#!/bin/sh\nexit 0\n")
        os.chmod(caminho, 0o755)
        self.state = os.path.join(self.tmp.name, "state")
        self.cliente = SimpleNamespace(
            registro=registro.carregar(self.tmp.name, "http://127.0.0.1:1"),
            state_dir=self.state, config_dir=self.tmp.name, _ambiente={"PATH": self.bin}, _home=self.tmp.name)
        self.retorno = {"logado": True, "plano": "Pro", "erro": "", "conta": "", "limites": []}

    def _conta(self):
        with mock.patch("clippit_ia.agente.conta_claude.ler_conta_claude", return_value=self.retorno):
            return comandos.provedor_conta(self.cliente, "cli-claude", agora=2_000_000_000)

    def test_mostra_5h_e_semana_e_guarda(self):
        vivos = uso_claude.normalizar_uso(RESPOSTA)
        with mock.patch("clippit_ia.agente.uso_claude.ler_uso", return_value=vivos):
            out = self._conta()
        self.assertEqual(out["origem"], "ao vivo")
        self.assertEqual([l["id"] for l in out["limites"]][:2], ["five_hour", "seven_day"])
        guardado = cache_limites.ler(self.state, "cli-claude", agora=2_000_000_000)
        self.assertEqual(len(guardado["limites"]), 3)

    def test_se_falhar_fica_o_que_estava_guardado(self):
        cache_limites.gravar(self.state, "cli-claude", [{"id": "x", "nome": "Semana", "usado_pct": 5.0,
                                                        "reinicia_em": 9, "janela_min": 10080}], agora=50.0)
        with mock.patch("clippit_ia.agente.uso_claude.ler_uso", side_effect=erros.ErroProvedor("sem rede")):
            out = self._conta()
        self.assertEqual(out["origem"], "último pedido")
        self.assertEqual(len(out["limites"]), 1)


if __name__ == "__main__":
    unittest.main()
