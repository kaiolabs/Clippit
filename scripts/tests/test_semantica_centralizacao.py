#!/usr/bin/env python3
"""Testes de centralização e hubs na busca semântica do histórico (vetores sintéticos, sem rede)."""

from __future__ import annotations

import math
import sqlite3
import tempfile
import unittest
from unittest import mock

from clippit_ia import busca_hibrida, semantica


_DIM = 48
_PESO_HUB = 0.92


def _norm(v: list[float]) -> list[float]:
    return busca_hibrida.normalizar_vetor(v)


def _eixo(k: int) -> list[float]:
    v = [0.0] * _DIM
    v[k % _DIM] = 1.0
    k2 = (k * 7 + 3) % _DIM
    v[k2] = 0.35
    return _norm(v)


def _vetor_hub(seed: int = 0) -> list[float]:
    base = [1.0] * _DIM
    return _norm(
        [_PESO_HUB * b + (1 - _PESO_HUB) * 0.01 * i + 0.002 * ((seed + i) % 5 - 2) for i, b in enumerate(base)]
    )


def _vetor_com_tema(tema: int, forca_tema: float = 0.55) -> list[float]:
    h = _vetor_hub(0)
    e = _eixo(tema)
    return _norm([forca_tema * x + (1 - forca_tema) * y for x, y in zip(e, h)])


def _consulta_tema(tema: int) -> list[float]:
    return _vetor_com_tema(tema, forca_tema=0.72)


class VetoresSinteticos:
    """Reproduz hubs: documento hub puro vs documento com sinal de tema."""

    def __init__(self):
        self.tema_receita = _vetor_com_tema(3, 0.6)
        self.tema_saude = _vetor_com_tema(11, 0.6)
        self._hub_cache: dict[int, list[float]] = {}

    def _hub(self, seed: int) -> list[float]:
        if seed not in self._hub_cache:
            self._hub_cache[seed] = _vetor_hub(seed)
        return self._hub_cache[seed]

    def __call__(self, textos: list[str]) -> list[list[float]]:
        out = []
        for t in textos:
            low = (t or "").lower()
            if "receita" in low or "bolo" in low or "ingredientes" in low:
                out.append(self.tema_receita[:])
            elif "saude" in low or "dentista" in low or "consulta" in low:
                out.append(self.tema_saude[:])
            elif "hub" in low or "genérico" in low or "ok" == low.strip():
                seed = sum(ord(c) for c in t) % 997
                out.append(self._hub(seed)[:])
            elif "comida" in low:
                out.append(_consulta_tema(3))
            elif "medico" in low:
                out.append(_consulta_tema(11))
            else:
                seed = sum(ord(c) for c in t) % 997
                out.append(self._hub(seed)[:])
        return out


def _completar_acervo(idx: semantica.HistoricoSemantico, n: int) -> None:
    """Garante pelo menos n itens indexados com vetores via embed falso + sync."""
    import os

    from clippit_ia import vetores_util

    con = sqlite3.connect(idx.db_path)
    for i in range(100, 100 + n):
        con.execute(
            "INSERT OR REPLACE INTO clipboard_history VALUES (?,?,?,?,?,?)",
            (i, "text", f"padding item {i} texto longo o suficiente", "", "", "t"),
        )
    con.commit()
    con.close()
    idx.embed_fn = vetores_util.embed_falso
    idx.sincronizar(segundo_plano=False)



def _embed_cos_fixo(cos: float = 0.3, dim: int = 32):
    """Todo item tem o MESMO cosseno (medíocre) com a consulta e um eixo só seu: nada se destaca, nada é mostrado."""
    consulta = [1.0] + [0.0] * (dim - 1)
    eixos: dict[str, int] = {}

    def fn(textos: list[str]) -> list[list[float]]:
        out = []
        for t in textos:
            if t.startswith("Instruct:"):
                out.append(consulta[:])
                continue
            k = eixos.setdefault(t, len(eixos) + 1)  # eixo exclusivo por texto (até dim-1 textos)
            v = [0.0] * dim
            v[0] = cos
            v[k] = math.sqrt(1 - cos * cos)
            out.append(v)
        return out

    return fn


class CentralizacaoBuscaTest(unittest.TestCase):
    def test_sem_centralizacao_hub_vence(self):
        hub = _vetor_hub(0)
        bom = _vetor_com_tema(5, 0.58)
        qv = hub[:]  # consulta vaga alinha com o componente hub
        textos = ["HUB", "RECEITA"]
        vetores = [hub, bom]
        r = busca_hibrida.ranking_hibrido(
            "comida",
            textos,
            vetores,
            qv,
            limiar_sem=0.0,
            limiar_score=0.0,
            piso_norm_sem=0.0,
        )
        self.assertTrue(r)
        self.assertEqual(r[0][1], 0, "hub deve liderar sem centralização")

    def test_com_centralizacao_relevante_vence(self):
        docs = [_vetor_hub(1), _vetor_com_tema(5, 0.58), _vetor_com_tema(9, 0.58)]
        centro = busca_hibrida.centroide(docs)
        self.assertIsNotNone(centro)
        qv = busca_hibrida.centralizar(_consulta_tema(5), centro)
        dv = [busca_hibrida.centralizar(v, centro) for v in docs]
        textos = ["HUB", "RECEITA", "OUTRO"]
        r = busca_hibrida.ranking_hibrido(
            "comida",
            textos,
            dv,
            qv,
            peso_sem=0.88,
            limiar_sem=0.08,
            limiar_score=0.12,
            piso_norm_sem=0.02,
            piso_sem=0.08,
            limiar_sem_relativo=0.4,
        )
        self.assertTrue(r)
        self.assertEqual(r[0][1], 1)

    def test_centroide_e_centralizar(self):
        v = [[1.0, 0.0], [0.0, 1.0], [1.0, 1.0]]
        c = busca_hibrida.centroide(v)
        self.assertAlmostEqual(c[0], 2 / 3, places=5)
        z = busca_hibrida.centralizar([1.0, 0.0], c)
        self.assertAlmostEqual(math.sqrt(sum(x * x for x in z)), 1.0, places=5)


class HistoricoSemanticoCentralizacaoTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.db = f"{self.tmp.name}/history.db"
        con = sqlite3.connect(self.db)
        con.execute(
            "CREATE TABLE clipboard_history "
            "(id INTEGER PRIMARY KEY, content_type TEXT, content_text TEXT, image_path TEXT, ocr_text TEXT, timestamp TEXT)"
        )
        rows = [
            (1, "HUB contato"),
            (2, "RECEITA bolo cenoura com chocolate"),
            (3, "SAUDE consulta dentista semana que vem"),
            (4, "HUB ok"),
            (5, "RECEITA lista ingredientes"),
        ]
        for i, t in rows:
            con.execute(
                "INSERT INTO clipboard_history VALUES (?,?,?,?,?,?)",
                (i, "text", t, "", "", "t"),
            )
        con.commit()
        con.close()
        self.cache = f"{self.tmp.name}/vetores.json"
        self.embed = VetoresSinteticos()

    def test_busca_integral_com_hub(self):
        con = sqlite3.connect(self.db)
        for i in range(10, 26):
            con.execute(
                "INSERT OR REPLACE INTO clipboard_history VALUES (?, 'text', ?, '', '', 't')",
                (i, "HUB genérico neutro item extra"),
            )
        con.commit()
        con.close()
        idx = semantica.HistoricoSemantico(self.db, self.cache, self.embed)
        idx.sincronizar(segundo_plano=False)
        r = idx.buscar("comida bolo", 5)
        ids = [x["id"] for x in r]
        self.assertTrue(ids)
        self.assertIn(2, ids[:2])

    def test_acervo_pequeno_nao_quebra(self):
        idx = semantica.HistoricoSemantico(self.db, self.cache, self.embed)
        idx.sincronizar(segundo_plano=False)
        idx._itens.clear()
        idx._invalidar_centroide()
        idx._itens[1] = {"hash": "a", "vector": [0.1, 0.2, 0.3]}
        self.assertIsNone(idx._centroide_acervo([[0.1, 0.2, 0.3]]))
        try:
            idx.buscar("x", 3)
        except Exception as exc:
            self.fail(f"busca com acervo mínimo não deveria falhar: {exc}")

    def _acervo(self, extras: int) -> None:
        con = sqlite3.connect(self.db)
        for i in range(10, 10 + extras):
            con.execute(
                "INSERT OR REPLACE INTO clipboard_history VALUES (?, 'text', ?, '', '', 't')",
                (i, f"anotacao numero {i} sobre assunto qualquer"),
            )
        con.commit()
        con.close()

    def test_acervo_pequeno_usa_limiares_do_cosseno_cru(self):
        idx = semantica.HistoricoSemantico(self.db, self.cache, self.embed)
        idx.sincronizar(segundo_plano=False)  # 5 itens: abaixo do mínimo para centralizar
        with mock.patch.object(busca_hibrida, "ranking_hibrido", wraps=busca_hibrida.ranking_hibrido) as rk:
            idx.buscar("comida bolo", 5)
        self.assertEqual(rk.call_count, 1)
        kw = rk.call_args.kwargs
        for chave in ("piso_sem", "limiar_sem_relativo", "piso_norm_sem", "limiar_score", "peso_sem"):
            self.assertNotIn(chave, kw, f"{chave} é do espaço centralizado; o cosseno cru usa os padrões")

    def test_acervo_grande_usa_limiares_do_espaco_centralizado(self):
        self._acervo(16)
        idx = semantica.HistoricoSemantico(self.db, self.cache, self.embed)
        idx.sincronizar(segundo_plano=False)
        with mock.patch.object(busca_hibrida, "ranking_hibrido", wraps=busca_hibrida.ranking_hibrido) as rk:
            idx.buscar("comida bolo", 5)
        kw = rk.call_args.kwargs
        self.assertEqual(kw["piso_sem"], semantica._PISO_SEM_HIST)
        self.assertEqual(kw["limiar_score"], semantica._LIMIAR_SCORE_HIST)

    def test_nada_se_destaca_nada_e_mostrado(self):
        """Todos os itens com o mesmo cosseno medíocre: com 5 itens (cru) e com 21 (centralizado) a lista é vazia."""
        for extras in (0, 16):
            with self.subTest(itens=5 + extras):
                self._acervo(extras)
                with tempfile.TemporaryDirectory() as pasta:
                    idx = semantica.HistoricoSemantico(self.db, f"{pasta}/v.json", _embed_cos_fixo())
                    idx.sincronizar(segundo_plano=False)
                    self.assertEqual(idx.buscar("qualquer coisa", 8), [])

    def test_invalida_centroide_ao_indexar(self):
        idx = semantica.HistoricoSemantico(self.db, self.cache, self.embed)
        idx.sincronizar(segundo_plano=False)
        idx._centroide = [0.1]
        idx._centroide_vista = (99, 99)
        con = sqlite3.connect(self.db)
        con.execute(
            "INSERT INTO clipboard_history VALUES (60,'text','NOVO texto longo','','','t')"
        )
        con.commit()
        con.close()
        idx.sincronizar(segundo_plano=False)
        self.assertIsNone(idx._centroide_vista)

    def test_muitos_itens_usa_memo_centroide(self):
        idx = semantica.HistoricoSemantico(self.db, self.cache, self.embed)
        idx.sincronizar(segundo_plano=False)
        _completar_acervo(idx, 20)
        vlist = [it["vector"] for it in idx._itens.values() if it.get("vector")]
        c1 = idx._centroide_acervo(vlist)
        marca = idx._centroide_vista
        c2 = idx._centroide_acervo(vlist)
        self.assertIs(c1, c2)
        self.assertEqual(marca, idx._centroide_vista)


class LatenciaBuscaSinteticaTest(unittest.TestCase):
    def test_busca_mil_vetores_abaixo_limite(self):
        import time

        dim = 64
        n = 1000
        hub = [0.5] * dim
        docs = [[hub[i % dim] + 0.01 * i for i in range(dim)] for _ in range(n)]
        docs = [busca_hibrida.normalizar_vetor(d) for d in docs]
        centro = busca_hibrida.centroide(docs)
        dv = [busca_hibrida.centralizar(v, centro) for v in docs]
        qv = busca_hibrida.centralizar(docs[10], centro)
        textos = [f"doc {i}" for i in range(n)]
        t0 = time.perf_counter()
        busca_hibrida.ranking_hibrido(
            "comida",
            textos,
            dv,
            qv,
            peso_sem=0.88,
            limiar_sem=0.1,
            limiar_score=0.14,
            piso_norm_sem=0.02,
            piso_sem=0.08,
            limiar_sem_relativo=0.4,
        )
        elapsed = time.perf_counter() - t0
        self.assertLess(elapsed, 2.0, f"busca N=1000 levou {elapsed:.2f}s")