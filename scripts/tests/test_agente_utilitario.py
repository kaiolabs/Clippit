"""Motor utilitário do Codex."""

from __future__ import annotations

import json
import os
import tempfile
import time
import unittest

from clippit_ia import erros
from clippit_ia.agente import sessao
from clippit_ia.agente.utilitario import MotorUtilitario, fechar_global, motor_global
from tests.test_agente_util import _env, params_codex, params_codex_cenario


class _Cancelado(BaseException):
    """Como o `Cancelled` do servidor: BaseException, para o `except Exception` de ninguém engolir."""


class MotorUtilitarioTest(unittest.TestCase):
    def setUp(self):
        fechar_global()
        self._fim = []

    def tearDown(self):
        fechar_global()
        for caminho in self._fim:
            for extra in ("", ".ambiente"):
                try:
                    os.unlink(caminho + extra)
                except OSError:
                    pass

    def _saida(self) -> str:
        with tempfile.NamedTemporaryFile("w+", delete=False) as tmp:
            caminho = tmp.name
        self._fim.append(caminho)
        return caminho

    def _spawns(self, caminho: str) -> int:
        with open(caminho, encoding="utf-8") as f:
            return len([1 for ln in f if '"spawn"' in ln])

    def test_dois_pedidos_um_spawn(self):
        caminho = self._saida()
        motor = MotorUtilitario(ocioso=600)
        p = params_codex_cenario("simple", out_path=caminho, somente_texto=True)
        r1 = motor.completar(p, "um")
        r2 = motor.completar(p, "dois")
        self.assertIn("Olá", r1.texto)
        self.assertIn("Olá", r2.texto)
        self.assertEqual(self._spawns(caminho), 1)
        motor.fechar()

    def test_uso_de_cada_pedido_e_so_dele(self):
        """O processo é o mesmo e o Codex soma tudo no `total`: o segundo pedido não pode contar o primeiro de novo."""
        motor = MotorUtilitario(ocioso=600)
        p = params_codex_cenario("simple", somente_texto=True)
        r1 = motor.completar(p, "um")
        r2 = motor.completar(p, "dois")
        self.assertEqual(r1.uso, {"tokens_entrada": 10, "tokens_saida": 5})
        self.assertEqual(r2.uso, {"tokens_entrada": 10, "tokens_saida": 5})
        motor.fechar()

    def test_turno_com_login_pedido_vira_erro_de_autenticacao(self):
        motor = MotorUtilitario(ocioso=600)
        p = params_codex_cenario("auth", somente_texto=True)
        with self.assertRaises(erros.ErroAutenticacao) as ctx:
            motor.completar(p, "oi")
        self.assertIn("codex login", str(ctx.exception))
        motor.fechar()

    def test_turno_que_falha_sem_aviso_nao_vira_resposta_vazia(self):
        motor = MotorUtilitario(ocioso=600)
        p = params_codex_cenario("turno_falhou", somente_texto=True)
        with self.assertRaises(erros.ErroServidor) as ctx:
            motor.completar(p, "oi")
        self.assertIn("falha interna", str(ctx.exception))
        motor.fechar()

    def test_processo_que_morre_no_turno_e_erro_e_o_proximo_pedido_abre_outro(self):
        caminho = self._saida()
        motor = MotorUtilitario(ocioso=600)
        p = params_codex_cenario("morte", out_path=caminho, somente_texto=True)
        with self.assertRaises(erros.ErroProvedor):
            motor.completar(p, "oi")
        self.assertIsNone(motor._proc)
        with self.assertRaises(erros.ErroProvedor):
            motor.completar(p, "de novo")
        self.assertEqual(self._spawns(caminho), 2)

    def test_sem_sinal_do_codex_o_tempo_de_inatividade_corta_e_fecha(self):
        motor = MotorUtilitario(ocioso=600)
        p = params_codex_cenario("lento", somente_texto=True, timeout_inatividade=0.6, timeout_total=30.0)
        inicio = time.monotonic()
        with self.assertRaises(erros.ErroRede):
            motor.completar(p, "oi")
        self.assertLess(time.monotonic() - inicio, 5.0)
        self.assertIsNone(motor._proc)

    def test_cancelar_fecha_o_processo_para_o_turno_nao_continuar(self):
        motor = MotorUtilitario(ocioso=600)
        chamadas = []

        def cancelar():
            chamadas.append(1)
            if len(chamadas) > 6:
                raise _Cancelado()

        p = params_codex_cenario("lento", somente_texto=True, cancel_check=cancelar, timeout_total=30.0,
                                 timeout_inatividade=30.0)
        with self.assertRaises(_Cancelado):
            motor.completar(p, "oi")
        self.assertIsNone(motor._proc)

    def test_mudar_o_ambiente_abre_outro_processo(self):
        """Mudou o programa ou o ambiente (outro HOME, outro CODEX_HOME): o processo quente não vale mais."""
        caminho = self._saida()
        motor = MotorUtilitario(ocioso=600)
        p1 = params_codex_cenario("simple", out_path=caminho, somente_texto=True)
        motor.completar(p1, "um")
        env2 = _env("simple", caminho)
        env2["CLIPPIT_TESTE_OUTRO_AMBIENTE"] = "1"
        p2 = params_codex("simple", ambiente=env2, somente_texto=True)
        motor.completar(p2, "dois")
        self.assertEqual(self._spawns(caminho), 2)
        motor.fechar()

    def test_motor_global_idempotente(self):
        m1 = motor_global()
        m2 = motor_global()
        self.assertIs(m1, m2)
        fechar_global()
        fechar_global()

    def test_importar_o_motor_primeiro_nao_quebra(self):
        """O motor importa o driver do Codex, que importa os adaptadores: nenhum desses imports pode ser circular."""
        import subprocess
        import sys

        raiz = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
        for modulo in ("clippit_ia.agente.utilitario", "clippit_ia.agente.codex", "clippit_ia.adaptadores.cli"):
            r = subprocess.run([sys.executable, "-I", "-c", f"import sys; sys.path.insert(0, {raiz!r}); import {modulo}"],
                               capture_output=True, text=True, timeout=30)
            self.assertEqual(r.returncode, 0, f"{modulo}: {r.stderr[-400:]}")


class ProtocoloIndisponivelNoMotorTest(unittest.TestCase):
    def test_programa_sem_app_server_levanta_protocolo_indisponivel(self):
        motor = MotorUtilitario(ocioso=600)
        p = params_codex_cenario("sem_app", somente_texto=True)
        with self.assertRaises(sessao.ProtocoloIndisponivel):
            motor.completar(p, "oi")
        self.assertIsNone(motor._proc)


if __name__ == "__main__":
    unittest.main()
