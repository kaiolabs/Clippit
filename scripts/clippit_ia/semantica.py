"""Busca semântica incremental no histórico da área de transferência."""

from __future__ import annotations

import hashlib
import json
import os
import sqlite3
import threading
import time
from typing import Callable

from clippit_ia import busca_hibrida, vetores_util

_MAX_ITENS_CACHE = 20_000
_MAX_BYTES_CACHE = 40 * 1024 * 1024
_LOTE_EMBED = 12
# Com poucos itens o centroide é quase os próprios itens (e com 1 item o vetor centralizado seria zero): só
# centraliza a partir daqui. Os limiares abaixo valem para o espaço CENTRALIZADO (ruído perto de 0, acertos de
# ~0.15 a ~0.55); medidos com o Qwen3-Embedding-0.6B num acervo de 178 itens (precisão 0.47 -> 0.60, recall 0.41 -> 0.46)
# e em subconjuntos de 60 e 25 itens. Sem centroide usam-se os limiares padrão do cosseno cru.
_MIN_ITENS_CENTRALIZAR = 16
_PESO_SEM_HIST = 0.88
_LIMIAR_SEM_HIST = 0.10
_PISO_SEM_HIST = 0.15
_PISO_NORM_SEM_HIST = 0.05
_LIMIAR_SCORE_HIST = 0.20
_LIMIAR_SEM_REL_HIST = 0.40
_INDEX_LOCK = threading.Lock()
_INDEX_POR_DB: dict[str, "HistoricoSemantico"] = {}
_INTERVALO_FLUSH_S = 5.0


def _texto_item(texto: str, ocr: str) -> str:
    t = (texto or "").strip()
    o = (ocr or "").strip()
    if o and o not in t:
        return f"{t}\n{o}" if t else o
    return t or o


def _nome_cache(aprendizado_dir: str) -> str:
    return os.path.join(aprendizado_dir, "vetores-historico.json")


def apagar_cache_historico(aprendizado_dir: str) -> None:
    cache = _nome_cache(aprendizado_dir)
    try:
        os.unlink(cache)
    except OSError:
        pass
    with _INDEX_LOCK:
        for chave in list(_INDEX_POR_DB):
            if chave.split("\0", 1)[-1] == cache:
                _INDEX_POR_DB.pop(chave, None)


def remover_ids_do_cache(aprendizado_dir: str, ids: list[int] | tuple[int, ...]) -> int:
    """Tira ids do JSON de vetores no disco (sem modelo nem rede)."""
    if not ids:
        return 0
    cache = _nome_cache(aprendizado_dir)
    try:
        with open(cache, encoding="utf-8") as f:
            dados = json.load(f)
    except (OSError, ValueError, TypeError):
        try:
            os.unlink(cache)
        except OSError:
            pass
        return 0
    if not isinstance(dados, dict):
        try:
            os.unlink(cache)
        except OSError:
            pass
        return 0
    removidos = 0
    chaves = set()
    for i in ids:
        try:
            chaves.add(str(int(i)))
        except (TypeError, ValueError):
            continue
    for chave in chaves:
        if dados.pop(chave, None) is not None:
            removidos += 1
    for chave in list(dados):
        try:
            int(chave)
        except (TypeError, ValueError):
            dados.pop(chave, None)
            removidos += 1
    with _INDEX_LOCK:
        for idx in _INDEX_POR_DB.values():
            if idx.cache_path != cache:
                continue
            with idx._lock:
                for i in ids:
                    try:
                        idx._itens.pop(int(i), None)
                    except (TypeError, ValueError):
                        pass
                idx._invalidar_centroide()
    if removidos == 0:
        return 0
    if not dados:
        try:
            os.unlink(cache)
        except OSError:
            pass
        return removidos
    vetores_util.gravar_json_atomico(cache, dados)
    return removidos


def _embed_sem_modelo(_textos: list[str]) -> None:
    return None


class HistoricoSemantico:
    def __init__(
        self,
        db_path: str,
        cache_path: str,
        embed_fn: Callable[[list[str]], list[list[float]] | None],
        *,
        query_prefix: str | None = None,
    ):
        self.db_path = db_path
        self.cache_path = cache_path
        self.embed_fn = embed_fn
        self.query_prefix = query_prefix or busca_hibrida.prefixo_embed_consulta()
        self._lock = threading.Lock()
        self._centroide_vista: tuple[int, int] | None = None
        self._centroide: list[float] | None = None
        self._vetores_centrados_vista: tuple[int, int] | None = None
        self._vetores_centrados: list[list[float]] | None = None
        # Só uma gravação do cache por vez: a thread de indexação e as buscas (poda) podem salvar ao mesmo
        # tempo, e as duas escrevem no mesmo arquivo temporário (mesmo pid).
        self._salvar_lock = threading.Lock()
        self._indexando = False
        self._itens: dict[int, dict] = {}
        self._carregar_cache()

    def _carregar_cache(self) -> None:
        try:
            with open(self.cache_path, encoding="utf-8") as f:
                raw = json.load(f)
        except (OSError, ValueError, TypeError):
            raw = {}
        if isinstance(raw, dict):
            for k, v in raw.items():
                try:
                    i = int(k)
                except (TypeError, ValueError):
                    continue
                if isinstance(v, dict) and v.get("h") and v.get("v"):
                    self._itens[i] = {"hash": v["h"], "vector": v["v"]}

    def _dados_cache(self) -> dict:
        return {str(i): {"h": it["hash"], "v": it["vector"]} for i, it in self._itens.items()}

    def _podar_bytes_uma_vez(self, dados: dict) -> dict:
        bruto = json.dumps(dados, ensure_ascii=False).encode()
        if len(bruto) <= _MAX_BYTES_CACHE:
            return dados
        ids_ord = sorted(int(k) for k in dados)
        n = len(ids_ord)
        if n <= 1:
            return dados
        tam = len(bruto)
        alvo = _MAX_BYTES_CACHE
        proporcao = alvo / tam
        manter = max(1, int(n * proporcao * 0.92))
        cortar = ids_ord[: n - manter]
        for i in cortar:
            dados.pop(str(i), None)
            self._itens.pop(i, None)
        return dados

    def _salvar_cache(self) -> None:
        with self._salvar_lock:
            with self._lock:
                if not self._itens:
                    dados = {}
                else:
                    if len(self._itens) > _MAX_ITENS_CACHE:
                        manter = sorted(self._itens)[- _MAX_ITENS_CACHE :]
                        self._itens = {i: self._itens[i] for i in manter}
                    dados = self._podar_bytes_uma_vez(self._dados_cache())
            if not dados:
                try:
                    os.unlink(self.cache_path)
                except OSError:
                    pass
                return
            vetores_util.gravar_json_atomico(self.cache_path, dados)

    def _ler_db(self) -> list[tuple[int, str]]:
        if not os.path.exists(self.db_path):
            return []
        try:
            con = sqlite3.connect(f"file:{self.db_path}?mode=ro", uri=True, timeout=5)
        except sqlite3.Error:
            return []
        try:
            rows = con.execute(
                "SELECT id, content_text, ocr_text FROM clipboard_history "
                "WHERE (content_text IS NOT NULL AND TRIM(content_text) != '') "
                "OR (ocr_text IS NOT NULL AND TRIM(ocr_text) != '') "
                "ORDER BY id DESC LIMIT 5000"
            ).fetchall()
        except sqlite3.Error:
            return []
        finally:
            con.close()
        out = []
        for i, texto, ocr in rows:
            t = _texto_item(texto or "", ocr or "")
            if len(t) >= 3:
                out.append((int(i), t))
        return out

    def _textos_por_ids(self, ids: list[int]) -> dict[int, str]:
        if not ids or not os.path.exists(self.db_path):
            return {}
        marcadores = ",".join("?" for _ in ids)
        try:
            con = sqlite3.connect(f"file:{self.db_path}?mode=ro", uri=True, timeout=5)
        except sqlite3.Error:
            return {}
        try:
            rows = con.execute(
                f"SELECT id, content_text, ocr_text FROM clipboard_history WHERE id IN ({marcadores})",
                ids,
            ).fetchall()
        except sqlite3.Error:
            return {}
        finally:
            con.close()
        return {int(i): _texto_item(texto or "", ocr or "") for i, texto, ocr in rows}

    def _hash_texto(self, texto: str) -> str:
        return hashlib.sha1(texto.encode()).hexdigest()[:16]

    def _marca_indice(self) -> tuple[int, int]:
        with self._lock:
            ids = tuple(sorted(self._itens))
        return len(ids), hash(ids)

    def _invalidar_centroide(self) -> None:
        self._centroide_vista = None
        self._centroide = None
        self._vetores_centrados_vista = None
        self._vetores_centrados = None

    def _centroide_acervo(self, vetores: list[list[float]]) -> list[float] | None:
        if len(vetores) < _MIN_ITENS_CENTRALIZAR:
            return None
        marca = self._marca_indice()
        if self._centroide_vista == marca and self._centroide is not None:
            return self._centroide
        centro = busca_hibrida.centroide(vetores)
        self._centroide_vista = marca
        self._centroide = centro
        self._vetores_centrados_vista = None
        self._vetores_centrados = None
        return centro

    def _vetores_centralizados(
        self, vetores: list[list[float]], centro: list[float] | None
    ) -> list[list[float]]:
        if not centro:
            return vetores
        marca = self._marca_indice()
        if self._vetores_centrados_vista == marca and self._vetores_centrados is not None:
            if len(self._vetores_centrados) == len(vetores):
                return self._vetores_centrados
        out = [busca_hibrida.centralizar(v, centro) for v in vetores]
        self._vetores_centrados_vista = marca
        self._vetores_centrados = out
        return out

    def podar_com_banco(self) -> bool:
        """Remove ids que sumiram do banco; apaga o cache se o histórico ficou vazio. Devolve True se mudou."""
        registros = self._ler_db()
        ids_vivos = {i for i, _ in registros}
        mudou = False
        with self._lock:
            if not ids_vivos:
                self._itens.clear()
                mudou = True
            else:
                for apagado in list(self._itens):
                    if apagado not in ids_vivos:
                        del self._itens[apagado]
                        mudou = True
                if mudou:
                    self._invalidar_centroide()
        if mudou:
            self._salvar_cache()
        return mudou

    def sincronizar(
        self,
        *,
        segundo_plano: bool = True,
        ao_progredir: Callable[[], None] | None = None,
    ) -> None:
        self.podar_com_banco()
        if segundo_plano:
            with self._lock:
                if self._indexando:
                    return
                self._indexando = True
            threading.Thread(
                target=self._sincronizar_corpo,
                args=(ao_progredir,),
                daemon=True,
            ).start()
            return
        self._sincronizar_corpo(ao_progredir)

    def _sincronizar_corpo(self, ao_progredir: Callable[[], None] | None = None) -> None:
        ultimo_flush = 0.0
        try:
            registros = self._ler_db()
            if not registros:
                with self._lock:
                    self._itens.clear()
                self._salvar_cache()
                return
            ids_vivos = {i for i, _ in registros}
            with self._lock:
                removidos = False
                for apagado in list(self._itens):
                    if apagado not in ids_vivos:
                        del self._itens[apagado]
                        removidos = True
                if removidos:
                    self._invalidar_centroide()
            pendentes = []
            for i, texto in registros:
                h = self._hash_texto(texto)
                ant = self._itens.get(i)
                if ant and ant.get("hash") == h and ant.get("vector"):
                    continue
                pendentes.append((i, texto, h))
            mudou = False
            for off in range(0, len(pendentes), _LOTE_EMBED):
                lote = pendentes[off : off + _LOTE_EMBED]
                textos = [t[:4000] for _, t, _ in lote]
                vecs = self.embed_fn(textos)
                if vecs is None:
                    break
                with self._lock:
                    for (i, _texto, h), v in zip(lote, vecs):
                        self._itens[i] = {"hash": h, "vector": [round(x, 5) for x in v]}
                    mudou = True
                    self._invalidar_centroide()
                agora = time.monotonic()
                if mudou and (agora - ultimo_flush >= _INTERVALO_FLUSH_S or off + _LOTE_EMBED >= len(pendentes)):
                    self._salvar_cache()
                    ultimo_flush = agora
                if ao_progredir:
                    try:
                        ao_progredir()
                    except Exception:
                        pass
            if mudou:
                self._salvar_cache()
        finally:
            self._indexando = False

    def status_indexacao(self) -> tuple[int, int, bool]:
        total = len(self._ler_db())
        with self._lock:
            indexados = sum(1 for i in self._itens if self._itens[i].get("vector"))
        return indexados, total, self._indexando

    def buscar(self, consulta: str, limite: int = 20) -> list[dict]:
        consulta = (consulta or "").strip()
        if not consulta:
            return []
        with self._lock:
            ids = sorted((i for i in self._itens if self._itens[i].get("vector")), reverse=True)
            vetores = [self._itens[i].get("vector") for i in ids]
        textos_map = self._textos_por_ids(ids)
        pares: list[tuple[int, str]] = []
        vetores_ok: list[list[float]] = []
        for i, v in zip(ids, vetores):
            t = textos_map.get(i, "")
            if len(t) < 3:
                continue
            pares.append((i, t))
            vetores_ok.append(v)
        ids_busca = [i for i, _ in pares]
        textos = [t for _, t in pares]
        qv = None
        if self.embed_fn:
            emb = self.embed_fn([self.query_prefix + consulta[-600:]])
            if emb:
                qv = emb[0]
        centro = self._centroide_acervo(vetores_ok)
        if centro:
            if qv:
                qv = busca_hibrida.centralizar(qv, centro)
            ranking = busca_hibrida.ranking_hibrido(
                consulta,
                textos,
                self._vetores_centralizados(vetores_ok, centro),
                qv,
                peso_sem=_PESO_SEM_HIST,
                limiar_sem=_LIMIAR_SEM_HIST,
                limiar_score=_LIMIAR_SCORE_HIST,
                piso_norm_sem=_PISO_NORM_SEM_HIST,
                piso_sem=_PISO_SEM_HIST,
                limiar_sem_relativo=_LIMIAR_SEM_REL_HIST,
            )
        else:
            # Acervo pequeno: sem centroide confiável, vale o cosseno cru com os limiares padrão.
            ranking = busca_hibrida.ranking_hibrido(consulta, textos, vetores_ok, qv)
        return [{"id": ids_busca[i], "score": round(s, 4)} for s, i in ranking[: max(1, min(limite, 60))]]


def obter_indexador(
    data_dir: str,
    aprendizado_dir: str,
    embed_fn: Callable[[list[str]], list[list[float]] | None],
    *,
    db_path: str | None = None,
) -> HistoricoSemantico:
    db = db_path or os.path.join(data_dir, "history.db")
    cache = _nome_cache(aprendizado_dir)
    chave = f"{db}\0{cache}"
    with _INDEX_LOCK:
        if chave not in _INDEX_POR_DB:
            _INDEX_POR_DB[chave] = HistoricoSemantico(db, cache, embed_fn)
        return _INDEX_POR_DB[chave]


def _resolver_embed_fn(
    embed_fn: Callable[[list[str]], list[list[float]] | None] | None,
) -> Callable[[list[str]], list[list[float]] | None]:
    if embed_fn is not None:
        return embed_fn
    if os.environ.get("CLIPPIT_SEMANTICA_FALSO") == "1":
        return vetores_util.embed_falso
    return _embed_sem_modelo


def semantica_historico(
    consulta: str,
    limite: int,
    *,
    data_dir: str,
    aprendizado_dir: str,
    embed_fn: Callable[[list[str]], list[list[float]] | None] | None,
    ia_ligada: bool,
    historico_semantico: bool,
    modelo_embed_existe: bool,
    ao_progredir: Callable[[], None] | None = None,
) -> dict:
    if not ia_ligada or not historico_semantico:
        apagar_cache_historico(aprendizado_dir)
        motivo = "ia_desligada"
        return {"pronto": False, "motivo": motivo, "itens": []}
    if os.environ.get("CLIPPIT_SEMANTICA_FALSO") != "1" and not modelo_embed_existe:
        idx = obter_indexador(data_dir, aprendizado_dir, _embed_sem_modelo)
        idx.podar_com_banco()
        return {"pronto": False, "motivo": "sem_modelo", "itens": []}
    fn = _resolver_embed_fn(embed_fn)
    idx = obter_indexador(data_dir, aprendizado_dir, fn)
    idx.podar_com_banco()
    idx.sincronizar(segundo_plano=True, ao_progredir=ao_progredir)
    indexados, total, indexando = idx.status_indexacao()
    if not consulta.strip():
        return {
            "pronto": True,
            "itens": [],
            "indexados": indexados,
            "total": total,
            "indexando": indexando,
        }
    try:
        itens = idx.buscar(consulta, limite)
    except Exception:
        return {"pronto": False, "motivo": "erro", "itens": [], "indexados": indexados, "total": total}
    return {
        "pronto": True,
        "itens": itens,
        "indexados": indexados,
        "total": total,
        "indexando": indexando,
    }