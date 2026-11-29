"""Stderr gigante não trava o turno; saída sem mensagem útil traz o código de saída."""

import sys
import time
import unittest

from clippit_ia import erros
from clippit_ia.agente import criar_sessao

from tests.test_agente_util import params_codex, params_codex_cenario


class AgenteStderrTest(unittest.TestCase):
    def _sem_mudar(self, *_a):
        pass

    def test_stderr_gigante_turno_termina_rapido(self):
        inicio = time.monotonic()
        s = criar_sessao(params_codex_cenario("stderr_gigante"))
        r = s.enviar("oi", self._sem_mudar)
        self.assertEqual(r.fim, "completo")
        self.assertLess(time.monotonic() - inicio, 15.0)

    def test_saida_sem_stderr_traz_codigo(self):
        from clippit_ia.agente.sessao import ParametrosSessao

        codigo = "import sys\n" "if 'app-server' in sys.argv: sys.exit(3)\n"
        p = params_codex("simple")
        p = ParametrosSessao(**{**p.__dict__, "programa": [sys.executable, "-c", codigo, "app-server"]})
        s = criar_sessao(p)
        with self.assertRaises(erros.ErroServidor) as ctx:
            s.enviar("x", self._sem_mudar)
        self.assertIn("código 3", str(ctx.exception))


if __name__ == "__main__":
    unittest.main()