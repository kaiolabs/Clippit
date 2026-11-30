#!/usr/bin/env -S python3 -I
"""Avalia qualidade da busca semântica do histórico com modelo real (desenvolvimento).

Uso (servidor de embeddings já rodando, p.ex. porta CLIPPIT_EMBED_PORT):
  env CLIPPIT_EMBED_URL=http://127.0.0.1:38087 \\
    python3 scripts/dev/avaliar-semantica.py

Parâmetros:
  --embed-url URL   (default: env CLIPPIT_EMBED_URL ou http://127.0.0.1:38087)
  --corpus PATH     (default: scripts/tests/dados/semantica_avaliacao.json)
  --latencia        mede N sintético 1000/5000/20000 sem rede

Não grava fora de /tmp; não usa portas 18087-18089 nem 28087-28089.
"""

from __future__ import annotations

import argparse
import json
import math
import random
import sys
import time
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(SCRIPTS))

from clippit_ia import busca_hibrida, vetores_util  # noqa: E402

_LOTE_EMBED = 12


def _embed_em_lotes(textos: list[str], url: str) -> list[list[float]]:
    out: list[list[float]] = []
    for off in range(0, len(textos), _LOTE_EMBED):
        lote = textos[off : off + _LOTE_EMBED]
        vecs = vetores_util.embed_http(lote, url)
        if not vecs:
            raise RuntimeError("embed falhou")
        out.extend(vecs)
    return out


def _recall_at(rank_ids: list[int], esperados: set[int], k: int) -> int:
    return len(set(rank_ids[:k]) & esperados)


def _mrr(rank_ids: list[int], esperados: set[int]) -> float:
    for i, rid in enumerate(rank_ids, start=1):
        if rid in esperados:
            return 1.0 / i
    return 0.0


def _modo_busca(
    *,
    centralizar: bool,
    prefixo: str,
    peso_sem: float,
    limiar_sem: float,
    limiar_score: float,
    piso_norm_sem: float,
    piso_sem: float | None,
    limiar_rel: float | None,
    min_centralizar: int,
):
    return {
        "centralizar": centralizar,
        "prefixo": prefixo,
        "peso_sem": peso_sem,
        "limiar_sem": limiar_sem,
        "limiar_score": limiar_score,
        "piso_norm_sem": piso_norm_sem,
        "piso_sem": piso_sem,
        "limiar_rel": limiar_rel,
        "min_centralizar": min_centralizar,
    }


def _embed_lote(textos: list[str], url: str, prefixo: str, centralizar_docs: list[list[float]] | None) -> list[list[float]]:
    raw = vetores_util.embed_http([prefixo + (t[-600:] if not t.startswith("Instruct:") else t) for t in textos], url)
    if raw is None:
        raise RuntimeError("falha ao embutir")
    if centralizar_docs is not None:
        centro = busca_hibrida.centroide(raw)
        if centro:
            return [busca_hibrida.centralizar(v, centro) for v in raw]
    return raw


def avaliar_corpus(url: str, corpus_path: Path, modo: dict) -> dict:
    dados = json.loads(corpus_path.read_text(encoding="utf-8"))
    itens = dados["itens"]
    consultas = dados["consultas"]
    vazias = dados.get("consultas_sem_relevante", [])
    tamanhos = dados.get("tamanhos_acervo", [len(itens)])

    pref = modo["prefixo"]
    pref_doc = pref if pref else ""

    resultados: dict = {}

    for tam in tamanhos:
        sub = itens[:tam] if tam <= len(itens) else itens
        ids = [it["id"] for it in sub]
        textos = [it["texto"] for it in sub]
        vetores = _embed_em_lotes([pref_doc + t[:4000] for t in textos], url)
        centro = None
        vet_busca = vetores
        if modo["centralizar"] and len(vetores) >= modo["min_centralizar"]:
            centro = busca_hibrida.centroide(vetores)
            vet_busca = [busca_hibrida.centralizar(v, centro) for v in vetores]

        id_por_idx = {i: ids[i] for i in range(len(ids))}

        tot_rel = ok3 = ok5 = 0
        mrr_s = 0.0
        lixo = prec_ok = 0
        consultas_n = 0

        for cq in consultas:
            q = cq["texto"]
            esp = set(cq["relevantes"]) & set(ids)
            if not esp:
                continue
            consultas_n += 1
            qv = _embed_em_lotes([pref + q[-600:]], url)[0]
            if centro:
                qv = busca_hibrida.centralizar(qv, centro)
            rank = busca_hibrida.ranking_hibrido(
                q,
                textos,
                vet_busca,
                qv,
                peso_sem=modo["peso_sem"],
                limiar_sem=modo["limiar_sem"],
                limiar_score=modo["limiar_score"],
                piso_norm_sem=modo["piso_norm_sem"],
                piso_sem=modo["piso_sem"],
                limiar_sem_relativo=modo["limiar_rel"],
            )
            ranked_ids = [id_por_idx[i] for _, i in rank]
            tot_rel += len(esp)
            ok3 += _recall_at(ranked_ids, esp, 3)
            ok5 += _recall_at(ranked_ids, esp, 5)
            mrr_s += _mrr(ranked_ids, esp)
            top = ranked_ids[:5]
            ruins = sum(1 for rid in top if sub[ids.index(rid)]["assunto"] == "ruido")
            bons = sum(1 for rid in top if rid in esp)
            lixo += ruins
            prec_ok += bons

        vazias_resp = 0
        for q in vazias:
            qv = _embed_em_lotes([pref + q[-600:]], url)[0]
            if centro:
                qv = busca_hibrida.centralizar(qv, centro)
            rank = busca_hibrida.ranking_hibrido(
                q,
                textos,
                vet_busca,
                qv,
                peso_sem=modo["peso_sem"],
                limiar_sem=modo["limiar_sem"],
                limiar_score=modo["limiar_score"],
                piso_norm_sem=modo["piso_norm_sem"],
                piso_sem=modo["piso_sem"],
                limiar_sem_relativo=modo["limiar_rel"],
            )
            vazias_resp += len(rank)

        resultados[tam] = {
            "recall_at_3": f"{ok3}/{tot_rel}",
            "recall_at_5": f"{ok5}/{tot_rel}",
            "mrr": round(mrr_s / max(1, consultas_n), 4),
            "precisao_top5": round(prec_ok / max(1, consultas_n * 5), 4),
            "lixo_top5": lixo,
            "resultados_consultas_vazias": vazias_resp,
            "consultas": consultas_n,
        }
    return resultados


def latencia_sintetica() -> dict:
    random.seed(0)
    dim = 1024
    out = {}
    for n in (1000, 5000, 20000):
        docs = [[random.gauss(0, 0.1) for _ in range(dim)] for _ in range(n)]
        docs = [busca_hibrida.normalizar_vetor(d) for d in docs]
        centro = busca_hibrida.centroide(docs)
        dv = [busca_hibrida.centralizar(v, centro) for v in docs]
        qv = busca_hibrida.centralizar(docs[0], centro)
        textos = [f"d{i}" for i in range(n)]
        t0 = time.perf_counter()
        busca_hibrida.ranking_hibrido(
            "teste",
            textos,
            dv,
            qv,
            peso_sem=0.88,
            limiar_sem=0.10,
            limiar_score=0.14,
            piso_norm_sem=0.02,
            piso_sem=0.08,
            limiar_sem_relativo=0.40,
        )
        out[n] = round(time.perf_counter() - t0, 3)
    return out


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--embed-url", default=None)
    ap.add_argument("--corpus", type=Path, default=SCRIPTS / "tests" / "dados" / "semantica_avaliacao.json")
    ap.add_argument("--latencia", action="store_true")
    args = ap.parse_args()
    import os

    url = (args.embed_url or os.environ.get("CLIPPIT_EMBED_URL") or "http://127.0.0.1:38087").rstrip("/")

    if args.latencia:
        print("Latência sintética (s):", latencia_sintetica())
        return

    pref_hist = busca_hibrida.prefixo_embed_consulta_historico()
    pref_conv = busca_hibrida.prefixo_embed_consulta()

    modos = {
        "antes (conversa, sem centro)": _modo_busca(
            centralizar=False,
            prefixo=pref_conv,
            peso_sem=0.75,
            limiar_sem=0.4,
            limiar_score=0.1,
            piso_norm_sem=0.3,
            piso_sem=None,
            limiar_rel=None,
            min_centralizar=99999,
        ),
        "histórico sem centralizar": _modo_busca(
            centralizar=False,
            prefixo=pref_hist,
            peso_sem=0.75,
            limiar_sem=0.4,
            limiar_score=0.1,
            piso_norm_sem=0.3,
            piso_sem=None,
            limiar_rel=None,
            min_centralizar=99999,
        ),
        "histórico centralizado (produto)": _modo_busca(
            centralizar=True,
            prefixo=pref_hist,
            peso_sem=0.88,
            limiar_sem=0.10,
            limiar_score=0.14,
            piso_norm_sem=0.02,
            piso_sem=0.08,
            limiar_rel=0.40,
            min_centralizar=16,
        ),
    }

    for nome, modo in modos.items():
        print(f"\n=== {nome} ===")
        try:
            res = avaliar_corpus(url, args.corpus, modo)
        except RuntimeError as e:
            print("ERRO:", e)
            continue
        for tam, m in res.items():
            print(f"  acervo={tam}: {m}")

    print("\nLatência sintética (s):", latencia_sintetica())


if __name__ == "__main__":
    main()