"""Consentimento e limites de nuvem; uso diário persistido com cadeado."""

from __future__ import annotations

import fcntl
import json
import os
import tempfile
import threading
import time
from datetime import datetime
from typing import Optional

from . import erros

_VERDADEIRO = frozenset({"true", "1", "sim", "yes", "on", "ligado"})
_FALSO = frozenset({"false", "0", "nao", "não", "off", "desligado"})

def _estado_vazio(dia: str = "") -> dict:
    """Um estado novo a cada chamada: os dicionários de dentro não podem ser compartilhados."""
    return {
        "dia": dia,
        "pedidos": 0,
        "tokens_entrada": 0,
        "tokens_saida": 0,
        "por_provedor": {},
        "por_tarefa": {},
    }


def _verdadeiro_texto(valor: Optional[str], padrao: bool) -> bool:
    if valor is None or str(valor).strip() == "":
        return padrao
    v = str(valor).strip().lower()
    if v in _VERDADEIRO:
        return True
    if v in _FALSO:
        return False
    return padrao


def _inteiro_texto(valor: Optional[str], padrao: int) -> int:
    if valor is None or str(valor).strip() == "":
        return padrao
    try:
        n = int(str(valor).strip())
    except ValueError:
        return padrao
    return padrao if n < 0 else n


def _hoje_local(agora: float) -> str:
    return datetime.fromtimestamp(agora).strftime("%Y-%m-%d")


class Guarda:
    def __init__(self, carregar_config, state_dir, agora=None):
        self._carregar_config = carregar_config
        self._state_dir = state_dir
        self._agora = agora if agora is not None else time.time
        self._lock = threading.Lock()
        self._arquivo = os.path.join(state_dir, "uso-nuvem.json")
        self._lock_arquivo = os.path.join(state_dir, "uso-nuvem.lock")

    def nuvem_ligada(self) -> bool:
        return _verdadeiro_texto(self._carregar_config().get("nuvem"), False)

    def limite_dia(self) -> int:
        return _inteiro_texto(self._carregar_config().get("nuvem_limite_dia"), 500)

    def exigir_nuvem(self, provedor) -> None:
        """Bloqueia qualquer uso de provedor em nuvem se o interruptor estiver desligado (também modo terminal)."""
        if not provedor.nuvem:
            return
        if not self.nuvem_ligada():
            raise erros.ErroNuvemDesligada(
                "A nuvem está desligada: nada sai do seu computador. "
                "Ligue em Configurações → Inteligência artificial → Nuvem e assinaturas.",
                provedor=provedor.id,
            )

    def fallback_local(self) -> bool:
        return _verdadeiro_texto(self._carregar_config().get("nuvem_fallback_local"), True)

    def negar_coleta(self) -> bool:
        return _verdadeiro_texto(self._carregar_config().get("openrouter_negar_coleta"), False)

    def _com_flock(self, callback):
        os.makedirs(self._state_dir, mode=0o700, exist_ok=True)
        fd = os.open(self._lock_arquivo, os.O_WRONLY | os.O_CREAT | os.O_APPEND, 0o600)
        with os.fdopen(fd, "a") as lf:
            fcntl.flock(lf.fileno(), fcntl.LOCK_EX)
            try:
                return callback()
            finally:
                fcntl.flock(lf.fileno(), fcntl.LOCK_UN)

    def _ler_estado(self) -> dict:
        try:
            with open(self._arquivo, encoding="utf-8") as f:
                dados = json.load(f)
            return dados if isinstance(dados, dict) else _estado_vazio()
        except (OSError, json.JSONDecodeError):
            return _estado_vazio()

    def _gravar_estado(self, dados: dict) -> None:
        os.makedirs(self._state_dir, mode=0o700, exist_ok=True)
        fd, tmp = tempfile.mkstemp(dir=self._state_dir, suffix=".tmp")
        try:
            try:
                os.fchmod(fd, 0o600)
            except OSError:
                pass
            with os.fdopen(fd, "w", encoding="utf-8") as f:
                json.dump(dados, f, ensure_ascii=False, indent=2)
                f.write("\n")
            os.chmod(tmp, 0o600)
            os.replace(tmp, self._arquivo)
            try:
                os.chmod(self._arquivo, 0o600)
            except OSError:
                pass
        except Exception:
            try:
                os.unlink(tmp)
            except OSError:
                pass
            raise

    def _normalizar_dia(self, dados: dict) -> dict:
        hoje = _hoje_local(self._agora())
        if dados.get("dia") != hoje:
            return _estado_vazio(hoje)
        for campo, valor in _estado_vazio().items():
            dados.setdefault(campo, valor)
        return dados

    def uso_hoje(self) -> dict:
        with self._lock:
            dados = self._com_flock(self._ler_estado)
            return self._normalizar_dia(dados)

    def verificar(self, provedor, tarefa) -> Optional[str]:
        """Confere a nuvem e o limite do dia e já conta o pedido: o limite existe para segurar laço de
        erro e gasto, e um pedido que falha no meio pode ter sido cobrado. Devolve o dia em que o pedido
        foi contado (None para o modelo local, que não conta): quem sabe que o pedido nem saiu do
        computador chama `devolver` com esse dia."""
        if not provedor.nuvem:
            return None
        self.exigir_nuvem(provedor)
        limite = self.limite_dia()

        def contar():
            dados = self._normalizar_dia(self._ler_estado())
            if limite > 0 and dados["pedidos"] >= limite:
                raise erros.ErroLimiteDia(
                    f"Você chegou ao limite de {limite} pedidos de hoje para a nuvem. "
                    "Ele zera à meia-noite; ajuste em "
                    "Configurações → Inteligência artificial → Nuvem e assinaturas.",
                    provedor=provedor.id,
                )
            dados["pedidos"] += 1
            pp = dados["por_provedor"].setdefault(provedor.id, {
                "pedidos": 0, "tokens_entrada": 0, "tokens_saida": 0,
            })
            pp["pedidos"] += 1
            dados["por_tarefa"][tarefa] = dados["por_tarefa"].get(tarefa, 0) + 1
            self._gravar_estado(dados)
            return dados["dia"]

        with self._lock:
            return self._com_flock(contar)

    def devolver(self, provedor, tarefa, dia: Optional[str] = None) -> None:
        """Desfaz a contagem de um pedido que não chegou ao provedor (sem conexão, endereço inválido):
        quem está offline não gasta o limite do dia tentando. `dia` é o que `verificar` devolveu: se a
        meia-noite passou no meio do pedido, a contagem dele já foi zerada e o dia novo não se mexe."""
        if not provedor.nuvem:
            return

        def tirar():
            dados = self._normalizar_dia(self._ler_estado())
            if dia is not None and dados["dia"] != dia:
                return
            dados["pedidos"] = max(0, dados["pedidos"] - 1)
            pp = dados["por_provedor"].get(provedor.id)
            if pp:
                pp["pedidos"] = max(0, pp.get("pedidos", 0) - 1)
            if dados["por_tarefa"].get(tarefa):
                dados["por_tarefa"][tarefa] -= 1
            self._gravar_estado(dados)

        with self._lock:
            self._com_flock(tirar)

    def registrar_uso(self, provedor, usage) -> None:
        if not provedor.nuvem or not usage:
            return
        entrada = int(usage.get("prompt_tokens") or 0)
        saida = int(usage.get("completion_tokens") or 0)

        def somar():
            dados = self._normalizar_dia(self._ler_estado())
            dados["tokens_entrada"] += entrada
            dados["tokens_saida"] += saida
            pp = dados["por_provedor"].setdefault(provedor.id, {
                "pedidos": 0, "tokens_entrada": 0, "tokens_saida": 0,
            })
            pp["tokens_entrada"] += entrada
            pp["tokens_saida"] += saida
            self._gravar_estado(dados)

        with self._lock:
            self._com_flock(somar)