"""Sessões quentes do agente (continuam de onde pararam) e a memória de qual sessão do programa é de qual conversa."""

import io
import json
import os
import stat
import sys
import tempfile
import threading
import time
import unittest
from unittest import mock

from clippit_ia.agente import SessaoAgente, SessoesQuentes, id_conversa_valido, id_sessao_valido
from clippit_ia.agente import quentes as modulo


class Falsa(SessaoAgente):
    """Uma sessão que só conta quantas vezes foi fechada."""

    def __init__(self):
        self.fechadas = 0
        self._aberta = True
        self.ao_fechar = None

    def enviar(self, texto, ao_mudar):
        raise NotImplementedError

    def responder(self, aprovacao_id, decisao, ao_mudar):
        raise NotImplementedError

    def interromper(self):
        pass

    def fechar(self):
        self.fechadas += 1
        self._aberta = False
        if self.ao_fechar is not None:
            self.ao_fechar()

    @property
    def aberta(self):
        return self._aberta


class IdsTest(unittest.TestCase):
    def test_conversa_so_vale_como_palavra_simples(self):
        self.assertEqual(id_conversa_valido("1764300000000"), "1764300000000")
        self.assertEqual(id_conversa_valido(" abc-1_2.3 "), "abc-1_2.3")
        for ruim in ("", None, "-x", "../etc", "a b", "a/b", "a;b", "x" * 65, "ç", "\n"):
            self.assertEqual(id_conversa_valido(ruim), "", repr(ruim))

    def test_sessao_do_programa_nunca_vira_opcao_de_linha_de_comando(self):
        self.assertEqual(id_sessao_valido("019e1f3c-6a2b-7c10-8d3e-0123456789ab"), "019e1f3c-6a2b-7c10-8d3e-0123456789ab")
        self.assertEqual(id_sessao_valido("thread:abc_1.2"), "thread:abc_1.2")
        for ruim in ("", None, "--dangerously-skip-permissions", "-r", "a b", "a;b", "x" * 129, "$(id)"):
            self.assertEqual(id_sessao_valido(ruim), "", repr(ruim))


class SessoesAbertasTest(unittest.TestCase):
    def test_devolver_e_pegar(self):
        q = SessoesQuentes(validade=30.0)
        s = Falsa()
        q.devolver("c1", "sig", s)
        self.assertEqual(q.quentes(), 1)
        self.assertIs(q.pegar("c1", "sig"), s)
        self.assertEqual(q.quentes(), 0, "quem pega a sessão a tem só para si até devolver")
        self.assertIsNone(q.pegar("c1", "sig"))
        self.assertEqual(s.fechadas, 0)

    def test_assinatura_diferente_encerra_a_sessao_velha(self):
        q = SessoesQuentes(validade=30.0)
        s = Falsa()
        q.devolver("c1", "codex|low|perguntar", s)
        self.assertIsNone(q.pegar("c1", "codex|high|perguntar"))
        self.assertEqual(s.fechadas, 1)
        self.assertEqual(q.quentes(), 0)

    def test_programa_que_fechou_sozinho_nao_volta(self):
        q = SessoesQuentes(validade=30.0)
        s = Falsa()
        q.devolver("c1", "sig", s)
        s._aberta = False
        self.assertIsNone(q.pegar("c1", "sig"))

    def test_sem_conversa_ou_sem_assinatura_ou_fechada_so_encerra(self):
        q = SessoesQuentes(validade=30.0)
        for conversa, sig, aberta in (("", "sig", True), ("c1", "", True), ("c1", "sig", False), ("-x", "sig", True)):
            s = Falsa()
            s._aberta = aberta
            q.devolver(conversa, sig, s)
            self.assertEqual(q.quentes(), 0)
            self.assertEqual(s.fechadas, 1)

    def test_a_mais_antiga_sai_quando_passa_do_maximo(self):
        q = SessoesQuentes(validade=30.0, maximo=2)
        a, b, c = Falsa(), Falsa(), Falsa()
        q.devolver("a", "s", a)
        q.devolver("b", "s", b)
        q.devolver("c", "s", c)
        self.assertEqual((a.fechadas, b.fechadas, c.fechadas), (1, 0, 0))
        self.assertEqual(q.quentes(), 2)
        self.assertIsNone(q.pegar("a", "s"))
        self.assertIs(q.pegar("b", "s"), b)
        q.fechar_todas()

    def test_devolver_de_novo_a_mesma_conversa_encerra_a_anterior(self):
        q = SessoesQuentes(validade=30.0)
        velha, nova = Falsa(), Falsa()
        q.devolver("c1", "s", velha)
        q.devolver("c1", "s", nova)
        self.assertEqual(velha.fechadas, 1)
        self.assertIs(q.pegar("c1", "s"), nova)

    def test_expira(self):
        q = SessoesQuentes(validade=0.05)
        s = Falsa()
        q.devolver("c1", "s", s)
        for _ in range(60):
            if s.fechadas:
                break
            time.sleep(0.05)
        self.assertEqual(s.fechadas, 1)
        self.assertEqual(q.quentes(), 0)
        self.assertIsNone(q.pegar("c1", "s"))

    def test_pegar_cancela_a_expiracao(self):
        q = SessoesQuentes(validade=0.1)
        s = Falsa()
        q.devolver("c1", "s", s)
        self.assertIs(q.pegar("c1", "s"), s)
        time.sleep(0.3)
        self.assertEqual(s.fechadas, 0, "a sessão em uso não pode ser fechada pelo relógio da quente")

    def test_tirar_e_fechar_todas(self):
        q = SessoesQuentes(validade=30.0, maximo=3)
        a, b = Falsa(), Falsa()
        q.devolver("a", "s", a)
        q.devolver("b", "s", b)
        self.assertTrue(q.tirar("a"))
        self.assertFalse(q.tirar("a"))
        self.assertFalse(q.tirar(""))
        self.assertEqual(a.fechadas, 1)
        self.assertEqual(q.fechar_todas(), 1)
        self.assertEqual(b.fechadas, 1)
        self.assertEqual(q.quentes(), 0)

    def test_despejar_nao_trava_o_registro(self):
        """Fechar uma sessão espera o programa sair: com o lock do registro seguro, quem mexe no registro enquanto
        isso (como a própria sessão ao fechar) trava o servidor. O teste falha em vez de travar a suíte."""
        q = SessoesQuentes(validade=30.0, maximo=1)
        velha = Falsa()
        velha.ao_fechar = q.quentes  # volta ao registro de dentro do fechar()
        q.devolver("a", "s", velha)
        fio = threading.Thread(target=lambda: q.devolver("b", "s", Falsa()), daemon=True)
        fio.start()
        fio.join(5)
        self.assertFalse(fio.is_alive(), "devolver() travou ao despejar a sessão mais antiga")
        q.fechar_todas()

    def test_fechar_que_da_erro_nao_derruba_quem_chamou(self):
        q = SessoesQuentes(validade=30.0)
        s = Falsa()

        def explode():
            raise RuntimeError("o programa já tinha morrido")

        s.ao_fechar = explode
        q.devolver("a", "s", s)
        self.assertEqual(q.fechar_todas(), 1)


class MemoriaTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.arquivo = os.path.join(self.tmp.name, "estado", "agente-sessoes.json")

    def test_lembrar_e_lembrada(self):
        q = SessoesQuentes(arquivo=self.arquivo)
        q.lembrar("c1", "cli-codex", "thread-abc")
        self.assertEqual(q.lembrada("c1", "cli-codex"), "thread-abc")
        self.assertEqual(q.lembrada("c1", "cli-claude"), "", "a sessão de um programa não serve a outro")
        self.assertEqual(q.lembrada("c2", "cli-codex"), "")
        self.assertEqual(q.lembrada("", "cli-codex"), "")

    def test_a_memoria_sobrevive_a_um_novo_servidor(self):
        SessoesQuentes(arquivo=self.arquivo).lembrar("c1", "cli-codex", "thread-abc")
        self.assertEqual(SessoesQuentes(arquivo=self.arquivo).lembrada("c1", "cli-codex"), "thread-abc")

    def test_arquivo_so_do_dono(self):
        SessoesQuentes(arquivo=self.arquivo).lembrar("c1", "cli-codex", "thread-abc")
        self.assertEqual(stat.S_IMODE(os.stat(self.arquivo).st_mode), 0o600)
        self.assertEqual(stat.S_IMODE(os.stat(os.path.dirname(self.arquivo)).st_mode) & 0o077, 0)
        sobras = [n for n in os.listdir(os.path.dirname(self.arquivo)) if n.endswith(".tmp")]
        self.assertEqual(sobras, [])

    def test_esquecer(self):
        q = SessoesQuentes(arquivo=self.arquivo)
        q.lembrar("c1", "cli-codex", "thread-abc")
        q.esquecer("c1")
        self.assertEqual(q.lembrada("c1", "cli-codex"), "")
        self.assertEqual(SessoesQuentes(arquivo=self.arquivo).lembrada("c1", "cli-codex"), "")
        q.esquecer("nunca-existiu")  # não é erro

    def test_id_ruim_nao_e_guardado(self):
        q = SessoesQuentes(arquivo=self.arquivo)
        q.lembrar("c1", "cli-codex", "--yolo")
        q.lembrar("../c2", "cli-codex", "thread-abc")
        q.lembrar("c3", "", "thread-abc")
        self.assertFalse(os.path.exists(self.arquivo))

    def test_arquivo_corrompido_ou_com_lixo_e_ignorado(self):
        os.makedirs(os.path.dirname(self.arquivo))
        with open(self.arquivo, "w", encoding="utf-8") as f:
            f.write("{isto não é json")
        q = SessoesQuentes(arquivo=self.arquivo)
        self.assertEqual(q.lembrada("c1", "cli-codex"), "")
        q.lembrar("c1", "cli-codex", "thread-abc")  # e volta a gravar normalmente
        self.assertEqual(SessoesQuentes(arquivo=self.arquivo).lembrada("c1", "cli-codex"), "thread-abc")

        with open(self.arquivo, "w", encoding="utf-8") as f:
            json.dump({"conversas": {"ok": {"provedor": "p", "sessao": "s1", "atualizado": 1},
                                     "../ruim": {"provedor": "p", "sessao": "s2"},
                                     "sem-sessao": {"provedor": "p"},
                                     "opcao": {"provedor": "p", "sessao": "-rf"},
                                     "lixo": 7}}, f)
        q = SessoesQuentes(arquivo=self.arquivo)
        self.assertEqual(q.lembrada("ok", "p"), "s1")
        for chave in ("../ruim", "sem-sessao", "opcao", "lixo"):
            self.assertEqual(q.lembrada(chave, "p"), "")

    def test_memoria_velha_e_excesso_sao_podados(self):
        agora = [1_000_000_000.0]
        q = SessoesQuentes(arquivo=self.arquivo, relogio=lambda: agora[0])
        q.lembrar("velha", "p", "s-velha")
        agora[0] += (modulo.DIAS_DE_MEMORIA + 1) * 86400
        q.lembrar("nova", "p", "s-nova")
        self.assertEqual(q.lembrada("velha", "p"), "")
        self.assertEqual(q.lembrada("nova", "p"), "s-nova")

        for i in range(modulo.LIMITE_DE_MEMORIA + 5):
            agora[0] += 1
            q.lembrar(f"c{i}", "p", f"s{i}")
        with open(self.arquivo, encoding="utf-8") as f:
            guardadas = json.load(f)["conversas"]
        self.assertEqual(len(guardadas), modulo.LIMITE_DE_MEMORIA)
        self.assertIn(f"c{modulo.LIMITE_DE_MEMORIA + 4}", guardadas, "as mais novas ficam")
        self.assertNotIn("c0", guardadas, "as mais antigas saem")

    def test_sem_arquivo_a_memoria_vale_na_sessao_do_servidor(self):
        q = SessoesQuentes()
        q.lembrar("c1", "cli-codex", "thread-abc")
        self.assertEqual(q.lembrada("c1", "cli-codex"), "thread-abc")

    def test_falha_ao_gravar_avisa_em_stderr(self):
        q = SessoesQuentes(arquivo=self.arquivo, relogio=time.time)
        anterior = modulo._ultimo_aviso_gravacao
        self.addCleanup(setattr, modulo, "_ultimo_aviso_gravacao", anterior)
        modulo._ultimo_aviso_gravacao = None
        saida = io.StringIO()
        with mock.patch.object(modulo.os, "makedirs", side_effect=OSError(13, "sem permissão")):
            with mock.patch.object(sys, "stderr", saida):
                q.lembrar("c1", "cli-codex", "thread-abc")
        self.assertIn("[Clippit] Não consegui guardar as sessões do agente", saida.getvalue())

    def test_o_primeiro_aviso_sai_mesmo_com_a_maquina_recem_ligada(self):
        """time.monotonic() é o uptime: com menos de 10 min ele fica abaixo do intervalo do aviso, e o aviso
        inicial não pode depender disso (foi o que quebrou numa VM nova do CI)."""
        q = SessoesQuentes(arquivo=self.arquivo, relogio=time.time)
        anterior = modulo._ultimo_aviso_gravacao
        self.addCleanup(setattr, modulo, "_ultimo_aviso_gravacao", anterior)
        modulo._ultimo_aviso_gravacao = None
        saida = io.StringIO()
        with mock.patch.object(modulo, "time", mock.Mock(monotonic=lambda: 5.0)):
            with mock.patch.object(modulo.os, "makedirs", side_effect=OSError(13, "sem permissão")):
                with mock.patch.object(sys, "stderr", saida):
                    q.lembrar("c1", "cli-codex", "thread-abc")
                    q.lembrar("c2", "cli-codex", "thread-def")
        texto = saida.getvalue()
        self.assertEqual(texto.count("Não consegui guardar as sessões do agente"), 1,
                         "avisa na primeira falha e só uma vez dentro do intervalo")


if __name__ == "__main__":
    unittest.main()
