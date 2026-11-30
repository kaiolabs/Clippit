"""Ganchos de auditoria em clippit-correct (sem modelo)."""

import json
import os
import shutil
import tempfile
import unittest
from unittest import mock

from tests.test_correct_status import carregar_correct


class GanchosAuditoriaTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.correct = carregar_correct()

    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="c3-hook-")
        self.addCleanup(shutil.rmtree, self.tmp, ignore_errors=True)
        self.conf = os.path.join(self.tmp, "config", "clippit")
        os.makedirs(self.conf, exist_ok=True)
        # `patch.dict` devolve HOME e as demais variáveis ao valor que tinham, em vez de apagá-las.
        patcher = mock.patch.dict(os.environ, {
            "CLIPPIT_DATA_DIR": self.tmp,
            "XDG_CONFIG_HOME": os.path.join(self.tmp, "config"),
            "HOME": self.tmp,
        })
        patcher.start()
        self.addCleanup(patcher.stop)
        self.correct.DATA = self.tmp
        self.correct.NOTAS = os.path.join(self.tmp, "notas.json")
        with open(os.path.join(self.conf, "corretor.conf"), "w", encoding="utf-8") as f:
            f.write("atividade_registro = true\n")
        self.correct.ia_auditoria._CFG_CACHE.clear()
        self.correct.PENDING.clear()
        self.correct.CONFIRMED.clear()
        self.correct.OUTPUTS.clear()

    def test_organizar_pendente_com_pares(self):
        base = os.path.join(self.tmp, "arq")
        a = os.path.join(base, "x.txt")
        os.makedirs(base, exist_ok=True)
        with open(a, "w", encoding="utf-8") as f:
            f.write("1")
        dest = os.path.join(base, "pasta", "x.txt")
        r = self.correct.tool_organizar_arquivos({
            "operacoes": [{"acao": "mover", "de": a, "para": dest}],
        })
        self.assertEqual(r, "AGUARDANDO_CONFIRMACAO")
        self.assertEqual(len(self.correct.PENDING), 1)
        cmd = self.correct.PENDING[0]
        self.assertIn(self.correct.ia_auditoria.AUDIT_TAG, cmd)

    def test_pendente_guarda_o_resumo_mas_nao_o_comando(self):
        # O comando pode ter senha ou chave na linha; o pendente só precisa do que vira o registro.
        comando = "export SEGREDO_DE_TESTE=valor-que-nao-pode-ir-para-o-disco && ./implantar.sh"
        saida = self.correct._auditoria_pendente(
            comando, "comando", "Rodar implantação", desfazer=None, alvo="/tmp/projeto",
        )
        self.assertIn(self.correct.ia_auditoria.AUDIT_TAG, saida)
        caminho = self.correct.ia_auditoria._arquivo_pendentes(self.tmp)
        with open(caminho, encoding="utf-8") as f:
            bruto = f.read()
        pendentes = json.loads(bruto)
        self.assertEqual(len(pendentes), 1)
        (meta,) = pendentes.values()
        self.assertNotIn("cmd", meta)
        self.assertEqual(meta["resumo"], "Rodar implantação")
        self.assertNotIn("valor-que-nao-pode-ir-para-o-disco", bruto)
        # E o ciclo continua fechando: confirmar o comando registra a ação no log.
        self.correct._auditoria_registrar_pendente(saida, 0)
        itens = self.correct.ia_auditoria.listar(dados_dir=self.tmp)
        self.assertTrue(any(i.get("resumo") == "Rodar implantação" for i in itens))

    def test_nota_registra(self):
        r = self.correct._invocar_ferramenta(
            "notas", self.correct.tool_notas, {"acao": "criar", "texto": "lista de mercado"},
        )
        self.assertIn("Anotado", r)
        itens = self.correct.ia_auditoria.listar(dados_dir=self.tmp)
        self.assertTrue(any("lista" in (i.get("resumo") or "").lower() for i in itens))


if __name__ == "__main__":
    unittest.main()