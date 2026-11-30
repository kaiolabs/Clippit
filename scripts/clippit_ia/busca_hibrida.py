"""Termos, BM25 e mistura com similaridade por cosseno (busca híbrida local)."""

from __future__ import annotations

import math
import re
import unicodedata

STOPWORDS = set(
    """a o as os um uma uns umas de do da dos das em no na nos nas por pra pro para com sem
    que e é ser ter foi são foi já também mas ou se não sim como mais muito já até quando
    onde esse essa isso aqui ali então porque pra pro the and or for to of in on is it this that
    """.split()
)

_EMBED_INSTRUCT = (
    "Instruct: Dada a mensagem de uma conversa, encontre mensagens parecidas já respondidas\nQuery: "
)

_EMBED_INSTRUCT_HISTORICO = (
    "Instruct: Dada uma busca, encontre textos copiados da área de transferência "
    "com o mesmo significado\nQuery: "
)


def normalizar_palavra(w: str) -> str:
    w = unicodedata.normalize("NFD", w.lower())
    return "".join(c for c in w if unicodedata.category(c) != "Mn")


def termos(texto: str) -> list[str]:
    palavras = re.findall(r"[a-zà-ÿ0-9]{3,}", (texto or "").lower())
    return [w for w in (normalizar_palavra(x) for x in palavras) if w not in STOPWORDS]


def consulta_fts5(consulta: str) -> str:
    """Monta consulta FTS5 com OR entre termos significativos (prefixo * se >=4 letras)."""
    ts = termos(consulta)
    if not ts:
        return ""
    partes: list[str] = []
    for t in ts:
        esc = t.replace('"', '""')
        if len(t) >= 4:
            partes.append(f'"{esc}"*')
        else:
            partes.append(f'"{esc}"')
    return " OR ".join(partes)


def bm25_scores(consulta: str, documentos: list[str]) -> list[float]:
    """BM25 sobre os termos de cada documento (lista de textos)."""
    q = set(termos(consulta))
    if not q or not documentos:
        return [0.0] * len(documentos)
    items = [termos(d) for d in documentos]
    n = len(items)
    df: dict[str, int] = {}
    for ts in items:
        for t in set(ts):
            df[t] = df.get(t, 0) + 1
    avg = sum(len(ts) for ts in items) / n or 1
    scores = []
    for ts in items:
        tf: dict[str, int] = {}
        for t in ts:
            tf[t] = tf.get(t, 0) + 1
        score = 0.0
        for t in q & tf.keys():
            idf = math.log(1 + (n - df[t] + 0.5) / (df[t] + 0.5))
            f = tf[t]
            score += idf * f * 2.2 / (f + 1.2 * (0.25 + 0.75 * len(ts) / avg))
        scores.append(score)
    return scores


def cosseno(a: list[float], b: list[float]) -> float:
    if not a or not b or len(a) != len(b):
        return 0.0
    return sum(x * y for x, y in zip(a, b))


def normalizar_vetor(v: list[float]) -> list[float]:
    n = math.sqrt(sum(x * x for x in v)) or 1.0
    return [x / n for x in v]


def centroide(vetores: list[list[float]]) -> list[float] | None:
    if not vetores:
        return None
    dim = len(vetores[0])
    acc = [0.0] * dim
    n = 0
    for v in vetores:
        if not v or len(v) != dim:
            continue
        for i, x in enumerate(v):
            acc[i] += x
        n += 1
    if n == 0:
        return None
    return [x / n for x in acc]


def centralizar(v: list[float], centro: list[float] | None) -> list[float]:
    if not v:
        return v
    if not centro or len(v) != len(centro):
        return normalizar_vetor(v)
    return normalizar_vetor([x - y for x, y in zip(v, centro)])


def ranking_hibrido(
    consulta: str,
    textos: list[str],
    vetores: list[list[float] | None],
    vetor_consulta: list[float] | None,
    *,
    peso_sem: float = 0.75,
    limiar_sem: float = 0.4,
    limiar_score: float = 0.1,
    piso_norm_sem: float = 0.3,
    piso_sem: float | None = None,
    limiar_sem_relativo: float | None = None,
) -> list[tuple[float, int]]:
    """Devolve (score, índice) ordenado do melhor para o pior."""
    if not textos:
        return []
    bm25 = bm25_scores(consulta, textos)
    top_bm = max(bm25) or 1.0
    sem = [cosseno(vetor_consulta, v) if vetor_consulta and v else 0.0 for v in vetores]
    best_sem = max(sem) if any(sem) else 0.0
    saida = []
    for i, _ in enumerate(textos):
        if best_sem > 0:
            denom = max(1e-6, best_sem - piso_norm_sem)
            s_norm = max(0.0, sem[i] - piso_norm_sem) / denom
            score = peso_sem * s_norm + (1 - peso_sem) * bm25[i] / top_bm
            if limiar_sem_relativo is not None and best_sem > 0:
                if sem[i] < best_sem * limiar_sem_relativo and bm25[i] == 0:
                    continue
            if piso_sem is not None and sem[i] < piso_sem and bm25[i] == 0:
                continue
            if sem[i] < limiar_sem and bm25[i] == 0:
                continue
        else:
            score = bm25[i] / top_bm
        if score <= limiar_score:
            continue
        saida.append((score, i))
    saida.sort(key=lambda x: -x[0])
    return saida


def prefixo_embed_consulta() -> str:
    return _EMBED_INSTRUCT


def prefixo_embed_consulta_historico() -> str:
    return _EMBED_INSTRUCT_HISTORICO