#!/usr/bin/env -S python3 -I
"""Mede a qualidade da busca por significado do histórico com um modelo de embeddings REAL (só desenvolvimento).

Não é um teste automático: precisa de um servidor de embeddings (o mesmo que o Clippit usa, o llama-server com o
Qwen3-Embedding-0.6B). Suba um isolado, em porta alta sua, e aponte para ele:

  python3 scripts/dev/avaliar-semantica.py --embed-url http://127.0.0.1:38087
  python3 scripts/dev/avaliar-semantica.py --embed-url http://127.0.0.1:38087 --tamanho 60 --semente 3

O acervo vem de scripts/dev/dados/semantica_avaliacao.json (itens sintéticos, sem dados pessoais) e é carregado num
banco temporário; o programa usa a MESMA classe do produto (HistoricoSemantico.buscar), então mede a lista final
que o lançador mostraria (com a centralização do acervo e os limiares). Nada é gravado fora do diretório temporário.

Gabarito POR ASSUNTO: o resultado é certo se for do mesmo assunto da consulta (cada assunto tem ~12 itens). Isso
mede o que o usuário sente ("achou coisas do tema") e não exige adivinhar qual item específico ele queria.
  precisão  = certos / mostrados            recall = certos / min(limite, itens do assunto)
  lixo      = mostrados que não são do assunto
  consultas vazias = pedidos sem nenhum assunto no acervo (o ideal é mostrar pouco ou nada)
"""

from __future__ import annotations

import argparse
import collections
import json
import os
import random
import sqlite3
import sys
import tempfile
from functools import partial
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(SCRIPTS))

from clippit_ia import semantica, vetores_util  # noqa: E402

CORPUS = Path(__file__).resolve().parent / "dados" / "semantica_avaliacao.json"
LIMITE = 8


def _carregar(tamanho: int | None, semente: int):
    dados = json.loads(CORPUS.read_text(encoding="utf-8"))
    itens = dados["itens"]
    if tamanho and tamanho < len(itens):
        itens = sorted(random.Random(semente).sample(itens, tamanho), key=lambda i: i["id"])
    return itens, dados["consultas"], dados["consultas_sem_relevante"], {i["id"]: i["assunto"] for i in dados["itens"]}


def _banco_temporario(itens, pasta: str) -> str:
    caminho = os.path.join(pasta, "history.db")
    con = sqlite3.connect(caminho)
    con.execute(
        "CREATE TABLE clipboard_history (id INTEGER PRIMARY KEY, content_type TEXT, content_text TEXT, "
        "image_path TEXT, ocr_text TEXT, timestamp TEXT)"
    )
    for it in itens:
        con.execute("INSERT INTO clipboard_history VALUES (?,?,?,?,?,?)", (it["id"], "text", it["texto"], "", "", "t"))
    con.commit()
    con.close()
    return caminho


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--embed-url", default=os.environ.get("CLIPPIT_EMBED_URL", ""), help="servidor de embeddings (porta sua)")
    ap.add_argument("--tamanho", type=int, default=0, help="usa só N itens sorteados do acervo (padrão: todos)")
    ap.add_argument("--semente", type=int, default=7)
    args = ap.parse_args()
    if not args.embed_url:
        ap.error("informe --embed-url (ou CLIPPIT_EMBED_URL) de um servidor de embeddings SEU")
    if any(p in args.embed_url for p in (":18087", ":18088", ":18089")):
        ap.error("essas portas são do Clippit real: use uma porta própria")

    itens, consultas, vazias, assunto = _carregar(args.tamanho, args.semente)
    presentes = {i["id"] for i in itens}
    por_assunto = collections.defaultdict(set)
    for i in itens:
        por_assunto[i["assunto"]].add(i["id"])

    with tempfile.TemporaryDirectory(prefix="avaliar-semantica-") as pasta:
        banco = _banco_temporario(itens, pasta)
        embed = partial(vetores_util.embed_http, url_base=args.embed_url)
        indice = semantica.HistoricoSemantico(banco, os.path.join(pasta, "vetores.json"), embed)
        indice.sincronizar(segundo_plano=False)
        indexados, total, _ = indice.status_indexacao()
        if indexados < total:
            print(f"só {indexados}/{total} itens indexados: o servidor de embeddings respondeu?", file=sys.stderr)
            return 1

        mostrados = certos = recall_num = recall_den = 0
        for q in consultas:
            esperados = por_assunto[assunto[q["relevantes"][0]]] & presentes
            if not esperados:
                continue
            ids = [r["id"] for r in indice.buscar(q["texto"], LIMITE)]
            acertos = len([i for i in ids if i in esperados])
            mostrados += len(ids)
            certos += acertos
            recall_num += acertos
            recall_den += min(LIMITE, len(esperados))
        em_vazias = sum(len(indice.buscar(q, LIMITE)) for q in vazias)

    precisao = certos / mostrados if mostrados else 0.0
    recall = recall_num / recall_den if recall_den else 0.0
    print(f"acervo={len(itens)} itens | consultas={len(consultas)} (+{len(vazias)} vazias) | limite={LIMITE}")
    print(f"precisão={precisao:.2f}  recall={recall:.2f}  mostrados={mostrados}  lixo={mostrados - certos}")
    print(f"resultados nas consultas vazias: {em_vazias} ({em_vazias / max(1, len(vazias)):.1f} por consulta)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
