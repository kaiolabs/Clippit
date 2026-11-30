"""Registro de sessões de agente em disco (agente_sessoes.py)."""

import json
import os
import stat
import tempfile
import threading
import unittest

from clippit_ia import agente_sessoes


class AgenteSessoesTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dados = self.tmp.name

    def tearDown(self):
        self.tmp.cleanup()

    def _arquivo(self):
        return os.path.join(self.dados, "agentes", "sessoes.json")

    def test_gravacao_atomica_e_permissoes(self):
        self.assertTrue(
            agente_sessoes.atualizar(
                "conv1",
                agente="codex",
                sessao_id="sid-1",
                cwd="/tmp/proj",
                titulo="Como funciona o asyncio?",
                estado="trabalhando",
                dados_dir=self.dados,
            )
        )
        pasta = os.path.join(self.dados, "agentes")
        self.assertTrue(os.path.isdir(pasta))
        self.assertEqual(stat.S_IMODE(os.stat(pasta).st_mode), 0o700)
        arq = self._arquivo()
        self.assertTrue(os.path.isfile(arq))
        self.assertEqual(stat.S_IMODE(os.stat(arq).st_mode), 0o600)
        with open(arq, encoding="utf-8") as f:
            doc = json.load(f)
        self.assertEqual(doc["sessoes"][0]["conversa"], "conv1")
        self.assertEqual(doc["sessoes"][0]["titulo"], "Como funciona o asyncio?")
        self.assertNotIn("resposta", json.dumps(doc))

    def test_limite_30(self):
        for i in range(35):
            agente_sessoes.atualizar(
                f"c{i:02d}",
                agente="claude",
                sessao_id=f"s{i}",
                estado="pronta",
                titulo=f"t{i}",
                dados_dir=self.dados,
                agora_ms=i * 1000,
            )
        lista = agente_sessoes.listar(self.dados)
        self.assertEqual(len(lista), 30)
        ids = {x["conversa"] for x in lista}
        self.assertIn("c34", ids)
        self.assertNotIn("c00", ids)

    def test_concorrencia_duas_threads(self):
        erros = []

        def gravar(n):
            try:
                for j in range(20):
                    agente_sessoes.atualizar(
                        f"thr{n}-{j}",
                        agente="codex",
                        estado="trabalhando",
                        titulo=f"p{n}-{j}",
                        dados_dir=self.dados,
                        agora_ms=n * 1000 + j,
                    )
            except Exception as e:  # noqa: BLE001
                erros.append(e)

        t1 = threading.Thread(target=gravar, args=(1,))
        t2 = threading.Thread(target=gravar, args=(2,))
        t1.start()
        t2.start()
        t1.join()
        t2.join()
        self.assertEqual(erros, [])
        self.assertLessEqual(len(agente_sessoes.listar(self.dados)), 30)

    def test_arquivo_corrompido_nao_derruba(self):
        pasta = os.path.join(self.dados, "agentes")
        os.makedirs(pasta, mode=0o700)
        arq = self._arquivo()
        with open(arq, "w", encoding="utf-8") as f:
            f.write("{isto não é json")
        self.assertEqual(agente_sessoes.listar(self.dados), [])
        self.assertTrue(
            agente_sessoes.atualizar("ok1", agente="claude", estado="pronta", titulo="x", dados_dir=self.dados)
        )
        self.assertEqual(len(agente_sessoes.listar(self.dados)), 1)

    def test_remover(self):
        agente_sessoes.atualizar("a", agente="codex", estado="pronta", titulo="a", dados_dir=self.dados)
        agente_sessoes.atualizar("b", agente="codex", estado="pronta", titulo="b", dados_dir=self.dados)
        self.assertTrue(agente_sessoes.remover("a", self.dados))
        self.assertIsNone(agente_sessoes.obter("a", self.dados))
        self.assertIsNotNone(agente_sessoes.obter("b", self.dados))

    def test_retomada_escolhe_sessao_certa(self):
        agente_sessoes.atualizar(
            "c1",
            agente="codex",
            sessao_id="codex-thread",
            estado="pronta",
            titulo="um",
            dados_dir=self.dados,
        )
        agente_sessoes.atualizar(
            "c2",
            agente="claude",
            sessao_id="claude-sess",
            estado="pronta",
            titulo="dois",
            dados_dir=self.dados,
        )
        self.assertEqual(agente_sessoes.sessao_id_para_retomar("c1", "codex", self.dados), "codex-thread")
        self.assertEqual(agente_sessoes.sessao_id_para_retomar("c1", "claude", self.dados), "")
        self.assertEqual(agente_sessoes.sessao_id_para_retomar("c2", "claude", self.dados), "claude-sess")
        agente_sessoes.atualizar("c1", agente="codex", sessao_id="x", estado="erro", titulo="e", dados_dir=self.dados)
        self.assertEqual(agente_sessoes.sessao_id_para_retomar("c1", "codex", self.dados), "")


if __name__ == "__main__":
    unittest.main()