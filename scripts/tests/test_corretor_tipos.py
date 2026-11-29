"""Tipos de correção, idiomas e chaves inválidas do corretor (sem modelo)."""

import os
import tempfile
import unittest
from unittest import mock

from unittest.mock import MagicMock, patch

from tests.test_correct_status import carregar_correct

SCRIPTS = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


class _SpellPt:
    h = object()

    def ok(self, palavra):
        return palavra.lower() in {
            "você", "voce", "oi", "esta", "está", "ai", "entao", "então", "blz", "gnete", "gente", "amanha",
        }


class _SpellEn:
    h = object()

    def ok(self, palavra):
        return palavra.lower() in {"deploy", "the", "firefox", "ok"}


class CorretorTiposTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.m = carregar_correct()
        if cls.m.SPELL is None:
            cls.m.SPELL = cls.m.Speller()
        if cls.m.ENGLISH is None:
            cls.m.ENGLISH = cls.m.Speller(cls.m.DICT_EN)

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.conf_dir = os.path.join(self.tmp.name, "clippit")
        os.makedirs(self.conf_dir)
        self.cfg = {"idiomas_corretor": "pt,en"}
        self.p_cfg = mock.patch.object(self.m, "CONFIG_DIR", self.conf_dir)
        self.p_cfg.start()
        self.addCleanup(self.p_cfg.stop)

    def _salvar(self, **extras):
        dados = dict(self.cfg, **extras)
        with open(os.path.join(self.conf_dir, "corretor.conf"), "w", encoding="utf-8") as f:
            f.write("\n".join(f"{k} = {v}" for k, v in dados.items()))

    def test_padrao_equivale_a_tudo_ligado(self):
        self._salvar()
        tipos = self.m.corretor_tipos()
        self.assertTrue(all(tipos.values()))
        self.assertEqual(self.m.system_corretor(), self.m.SYSTEM)

    def test_chave_invalida_cai_no_padrao_true(self):
        self._salvar(corrigir_ortografia="talvez")
        self.assertTrue(self.m.corretor_tipos()["ortografia"])

    def test_off_aceita_sinonimos(self):
        self._salvar(corrigir_pontuacao="nao", corrigir_girias="off")
        tipos = self.m.corretor_tipos()
        self.assertFalse(tipos["pontuacao"])
        self.assertFalse(tipos["girias"])

    def test_idiomas_pt_so(self):
        self.m.SPELL = _SpellPt()
        self.m.ENGLISH = _SpellEn()
        self._salvar(idiomas_corretor="pt")
        self.assertEqual(self.m.idiomas_corretor(), "pt")
        self.assertFalse(self.m.ingles_no_dicionario())
        ingles = "deploy"
        self.assertIn(ingles, self.m.misspelled(ingles.split(), self.m.load_config()))

    def test_idiomas_invalido_volta_pt_en(self):
        self._salvar(idiomas_corretor="pt-br")
        self.assertEqual(self.m.idiomas_corretor(), "pt,en")

    def test_idle_segundos_invalido(self):
        cfg = self.m.load_config()
        cfg["idle_seconds"] = "abc"
        self.assertEqual(self.m.idle_seconds_cfg(cfg), 60.0)

    def test_idle_zero_nunca_descarrega(self):
        cfg = {"idle_seconds": "0"}
        self.assertEqual(self.m.idle_seconds_cfg(cfg), float("inf"))

    def test_threads_vazio_automatico(self):
        fake = type("Rt", (), {"cfg": {"threads": ""}})()
        n = self.m.Runtime.threads(fake)
        self.assertGreaterEqual(n, 2)
        self.assertLessEqual(n, 8)

    def test_filtro_desliga_ortografia(self):
        src = "a gnete falou".split()
        out = "A gente falou.".split()
        tipos = {k: True for k in self.m.corretor_tipos()}
        tipos["ortografia"] = False
        res = self.m.filter_por_tipos(src, out, tipos)
        self.assertTrue(any("gnete" in w for w in res))

    def test_filtro_desliga_girias(self):
        src = "blz entao".split()
        out = "Beleza, então.".split()
        tipos = {k: True for k in self.m.corretor_tipos()}
        tipos["girias"] = False
        res = self.m.filter_por_tipos(src, out, tipos)
        self.assertTrue(any(w.lower().startswith("blz") for w in res))

    def test_filtro_desliga_acentos(self):
        src = "voce vem".split()
        out = "Você vem.".split()
        tipos = {k: True for k in self.m.corretor_tipos()}
        tipos["acentos"] = False
        texto = " ".join(self.m.filter_por_tipos(src, out, tipos))
        self.assertIn("voce", texto.lower())

    def test_filtro_tudo_ligado_igual_saida(self):
        src = "a gnete falou".split()
        out = "A gente falou.".split()
        res = self.m.filter_por_tipos(src, out, self.m.corretor_tipos())
        self.assertEqual(res, out)

    def test_palavra_intocavel_url(self):
        self.assertTrue(self.m.palavra_intocavel("https://exemplo.org/x"))
        self.assertFalse(self.m.checkable("https://exemplo.org/x", 0))

    def test_guard_preserva_url(self):
        src = "veja https://exemplo.org ok".split()
        out = "Veja https://exemplo.org/novo ok".split()
        res = self.m.guard(src, out)
        self.assertEqual(res[1], src[1])

    def test_camelcase_pode_ser_corrigido(self):
        src = "abri o firefox".split()
        out = "Abri o Firefox".split()
        res = self.m.guard(src, out)
        self.assertEqual(res[-1], out[-1])

    def test_looks_fine_respeita_girias_desligada(self):
        words = "blz certo.".split()
        cfg_ligado = {"corrigir_girias": "true", "corrigir_maiusculas": "false",
                      "corrigir_pontuacao": "false", "corrigir_acentos": "false"}
        cfg_desligado = dict(cfg_ligado, corrigir_girias="false")
        self.assertFalse(self.m.looks_fine("blz certo.", words, [], cfg_ligado))
        self.assertTrue(self.m.looks_fine("blz certo.", words, [], cfg_desligado))

    def test_system_pt_sem_ingles(self):
        self._salvar(idiomas_corretor="pt")
        sys = self.m.system_corretor(self.m.load_config())
        self.assertIn("não mantenha palavras em inglês", sys)

    def test_cache_shots_por_idioma(self):
        self.m._SHOTS_PREFIX.clear()
        a = self.m.mensagens_shots({"idiomas_corretor": "pt"})
        b = self.m.mensagens_shots({"idiomas_corretor": "pt,en"})
        self.assertIsNot(a, b)
        self.assertIs(self.m.mensagens_shots({"idiomas_corretor": "pt"}), a)

    def test_finish_reason_length_mantem_original(self):
        texto = "a gnete falou"
        self.m._CHUNK_CACHE.clear()
        with patch.object(self.m, "ai_on", return_value=True), patch.object(self.m.IA, "preparar"), \
                patch.object(self.m, "ask_model", return_value=None):
            saida = self.m.correct_chunk(texto)
        self.assertEqual(saida, texto)

    def test_cache_chunk_lru(self):
        self.m._CHUNK_CACHE.clear()
        with patch.object(self.m, "_CHUNK_CACHE_MAX", 3):
            self.m._chunk_cache_put(("a",), "um")
            self.m._chunk_cache_put(("b",), "dois")
            self.m._chunk_cache_put(("c",), "tres")
            self.m._chunk_cache_get(("a",))
            self.m._chunk_cache_put(("d",), "quatro")
            self.assertNotIn(("b",), self.m._CHUNK_CACHE)
            self.assertIn(("a",), self.m._CHUNK_CACHE)

    def test_dados_status_dicionario_sem_servidor(self):
        falso = MagicMock(h=None)
        with patch.object(self.m, "SPELL", falso):
            with patch.object(self.m, "healthy", return_value=False):
                info = self.m.dados_status(self.cfg)
        self.assertFalse(info["dicionario"])


if __name__ == "__main__":
    unittest.main()