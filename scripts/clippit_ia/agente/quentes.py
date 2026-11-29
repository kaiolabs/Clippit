"""Sessões do agente que ficam abertas entre as perguntas de uma conversa, e a memória de qual sessão do programa
é de qual conversa (para ela continuar mesmo depois que o programa fechou).

O chat conversa com o Codex e o Claude Code por um processo. Abrir um a cada pergunta custa um ou dois segundos
antes de o modelo ver a pergunta e joga fora tudo o que ele já sabia da conversa (os comandos que rodou, o que
leu). Aqui o processo fica quente por alguns minutos; passado esse tempo (ou depois de o Clippit reiniciar) a
sessão dele volta pelo id que ele mesmo deu (`thread/resume` no Codex, `--resume` no Claude Code).

  SessoesQuentes.devolver(conversa, assinatura, sessao)   guarda a sessão (com o programa aberto) para a próxima pergunta
  SessoesQuentes.pegar(conversa, assinatura)              a sessão quente da conversa, se ainda serve
  SessoesQuentes.lembrar / lembrada / esquecer            qual sessão do programa é desta conversa (em disco)
"""

from __future__ import annotations

import json
import os
import re
import sys
import tempfile
import threading
import time
from collections import OrderedDict
from typing import Callable, Optional

from .sessao import SessaoAgente

# O id da conversa vem da tela e o da sessão vem do programa: os dois acabam em arquivo e em linha de comando
# (`--resume ID`), então só valem como palavra simples, começando por letra ou número (nunca uma opção).
_RE_CONVERSA = re.compile(r"^[A-Za-z0-9][A-Za-z0-9_.-]{0,63}$")
_RE_SESSAO = re.compile(r"^[A-Za-z0-9][A-Za-z0-9_.:-]{0,127}$")

DIAS_DE_MEMORIA = 30
LIMITE_DE_MEMORIA = 200
_AVISO_GRAVACAO_INTERVALO = 600.0
# None = nunca avisou. Não serve 0.0: time.monotonic() é o uptime da máquina, e numa máquina ligada há menos de
# 10 minutos (VM nova do CI, logo depois de ligar) o primeiro aviso seria engolido.
_ultimo_aviso_gravacao = None


def id_conversa_valido(valor) -> str:
    """O id de conversa pronto para usar, ou "" (sem continuidade) se não for uma palavra simples."""
    texto = str(valor or "").strip()
    return texto if _RE_CONVERSA.match(texto) else ""


def id_sessao_valido(valor) -> str:
    """O id de sessão do programa pronto para ir numa linha de comando, ou "" se não for."""
    texto = str(valor or "").strip()
    return texto if _RE_SESSAO.match(texto) else ""


def _fechar(sessao: SessaoAgente) -> None:
    try:
        sessao.fechar()
    except Exception:  # noqa: BLE001 - fechar nunca pode derrubar quem chamou
        pass


class _Quente:
    __slots__ = ("sessao", "assinatura", "timer")

    def __init__(self, sessao: SessaoAgente, assinatura: str):
        self.sessao = sessao
        self.assinatura = assinatura
        self.timer: Optional[threading.Timer] = None


class SessoesQuentes:
    """Até `maximo` sessões abertas, cada uma por `validade` segundos depois da última pergunta (a mais antiga sai
    primeiro). `arquivo` guarda a memória de retomada; sem ele a memória vale só enquanto o servidor roda."""

    def __init__(self, validade: float = 600.0, maximo: int = 3, arquivo: Optional[str] = None, *,
                 relogio: Callable[[], float] = time.time):
        self.validade = validade
        self.maximo = max(1, int(maximo))
        self._arquivo = arquivo
        self._relogio = relogio
        self._lock = threading.Lock()
        self._quentes: "OrderedDict[str, _Quente]" = OrderedDict()
        self._lock_memoria = threading.Lock()
        self._memoria: Optional[dict] = None

    # ---- sessões abertas

    def devolver(self, conversa: str, assinatura: str, sessao: SessaoAgente) -> None:
        """Guarda a sessão, com o programa aberto, para a próxima pergunta da conversa. Sem conversa, sem assinatura
        ou com o programa já fechado ela só é encerrada."""
        conversa = id_conversa_valido(conversa)
        if not conversa or not assinatura or not sessao.aberta:
            _fechar(sessao)
            return
        descartadas = []
        with self._lock:
            antiga = self._quentes.pop(conversa, None)
            if antiga is not None:
                descartadas.append(antiga)
            while len(self._quentes) >= self.maximo:
                descartadas.append(self._quentes.popitem(last=False)[1])
            quente = _Quente(sessao, assinatura)
            if self.validade > 0:
                quente.timer = threading.Timer(self.validade, self._expirar, args=(conversa, quente))
                quente.timer.daemon = True
                quente.timer.start()
            self._quentes[conversa] = quente
        # Fora do lock: fechar uma sessão espera o programa sair.
        for q in descartadas:
            self._descartar(q)

    def pegar(self, conversa: str, assinatura: str) -> Optional[SessaoAgente]:
        """A sessão quente da conversa, tirada do registro (quem a pega a devolve no fim do turno). `None` se não
        há, se o programa fechou ou se mudou o que a define (modelo, esforço, acesso...): essa é encerrada."""
        conversa = id_conversa_valido(conversa)
        if not conversa:
            return None
        with self._lock:
            quente = self._quentes.pop(conversa, None)
        if quente is None:
            return None
        if quente.timer is not None:
            quente.timer.cancel()
        if quente.assinatura != assinatura or not quente.sessao.aberta:
            _fechar(quente.sessao)
            return None
        return quente.sessao

    def tirar(self, conversa: str) -> bool:
        """Encerra a sessão quente da conversa (conversa nova, apagada...). Diz se havia uma."""
        conversa = id_conversa_valido(conversa)
        with self._lock:
            quente = self._quentes.pop(conversa, None) if conversa else None
        if quente is None:
            return False
        self._descartar(quente)
        return True

    def quentes(self) -> int:
        with self._lock:
            return len(self._quentes)

    def fechar_todas(self) -> int:
        """Encerra todas (o servidor está desligando)."""
        with self._lock:
            todas = list(self._quentes.values())
            self._quentes.clear()
        for q in todas:
            self._descartar(q)
        return len(todas)

    def _expirar(self, conversa: str, quente: _Quente) -> None:
        with self._lock:
            if self._quentes.get(conversa) is not quente:
                return
            del self._quentes[conversa]
        self._descartar(quente)

    @staticmethod
    def _descartar(quente: _Quente) -> None:
        if quente.timer is not None:
            quente.timer.cancel()
        _fechar(quente.sessao)

    # ---- memória de retomada (em disco)

    def _carregar(self) -> dict:
        if self._memoria is not None:
            return self._memoria
        dados: dict = {}
        if self._arquivo:
            try:
                with open(self._arquivo, encoding="utf-8") as f:
                    lido = json.load(f)
                if isinstance(lido, dict) and isinstance(lido.get("conversas"), dict):
                    for chave, valor in lido["conversas"].items():
                        if id_conversa_valido(chave) and isinstance(valor, dict) and id_sessao_valido(valor.get("sessao")):
                            dados[chave] = {"provedor": str(valor.get("provedor") or ""),
                                            "sessao": str(valor["sessao"]),
                                            "atualizado": float(valor.get("atualizado") or 0)}
            except (OSError, ValueError, TypeError):
                dados = {}
        self._memoria = dados
        return dados

    def _podar(self, dados: dict) -> None:
        corte = self._relogio() - DIAS_DE_MEMORIA * 86400
        for chave in [k for k, v in dados.items() if v.get("atualizado", 0) < corte]:
            del dados[chave]
        excesso = len(dados) - LIMITE_DE_MEMORIA
        if excesso > 0:
            for chave in sorted(dados, key=lambda k: dados[k].get("atualizado", 0))[:excesso]:
                del dados[chave]

    def _gravar(self, dados: dict) -> None:
        if not self._arquivo:
            return
        pasta = os.path.dirname(self._arquivo) or "."
        try:
            os.makedirs(pasta, mode=0o700, exist_ok=True)
            fd, tmp = tempfile.mkstemp(prefix=".sessoes-", suffix=".tmp", dir=pasta)
            try:
                with os.fdopen(fd, "w", encoding="utf-8") as f:
                    json.dump({"versao": 1, "conversas": dados}, f, ensure_ascii=False)
                os.chmod(tmp, 0o600)
                os.replace(tmp, self._arquivo)
            except BaseException:
                try:
                    os.unlink(tmp)
                except OSError:
                    pass
                raise
        except OSError as e:
            global _ultimo_aviso_gravacao
            agora = time.monotonic()
            if _ultimo_aviso_gravacao is None or agora - _ultimo_aviso_gravacao >= _AVISO_GRAVACAO_INTERVALO:
                _ultimo_aviso_gravacao = agora
                print(f"[Clippit] Não consegui guardar as sessões do agente: {e}", file=sys.stderr)

    def lembrar(self, conversa: str, provedor: str, sessao_id: str) -> None:
        """Anota que esta conversa é a sessão `sessao_id` do programa `provedor`."""
        conversa = id_conversa_valido(conversa)
        sessao_id = id_sessao_valido(sessao_id)
        if not (conversa and provedor and sessao_id):
            return
        with self._lock_memoria:
            dados = self._carregar()
            dados[conversa] = {"provedor": provedor, "sessao": sessao_id, "atualizado": self._relogio()}
            self._podar(dados)
            self._gravar(dados)

    def lembrada(self, conversa: str, provedor: str) -> str:
        """O id da sessão do programa que continua esta conversa, ou "" (nunca houve, ou era de outro programa)."""
        conversa = id_conversa_valido(conversa)
        if not conversa:
            return ""
        with self._lock_memoria:
            achada = self._carregar().get(conversa)
        if not achada or achada.get("provedor") != provedor:
            return ""
        return id_sessao_valido(achada.get("sessao"))

    def esquecer(self, conversa: str) -> None:
        """Esquece a sessão da conversa (a retomada falhou, ou a conversa foi apagada)."""
        conversa = id_conversa_valido(conversa)
        if not conversa:
            return
        with self._lock_memoria:
            dados = self._carregar()
            if dados.pop(conversa, None) is not None:
                self._gravar(dados)
