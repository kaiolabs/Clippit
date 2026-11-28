"""Contrato público do agente: sessão, resultado, aprovação e gerenciador."""

from __future__ import annotations

import secrets
import threading
from abc import ABC, abstractmethod
from dataclasses import dataclass
from typing import Any, Callable, Optional

from .. import erros
from . import acesso

OPCOES_APROVACAO = [
    {"id": "permitir", "rotulo": "Permitir"},
    {"id": "sessao", "rotulo": "Permitir nesta conversa"},
    {"id": "negar", "rotulo": "Negar"},
]

OPCOES_SEM_SESSAO = [
    {"id": "permitir", "rotulo": "Permitir"},
    {"id": "negar", "rotulo": "Negar"},
]


class ProtocoloIndisponivel(erros.ErroConfiguracao):
    """O programa não suporta o modo estruturado (app-server / stream-json de controle)."""


class NivelIndisponivel(ProtocoloIndisponivel):
    """O programa fala o protocolo, mas não aceita o nível de acesso pedido (o modo automático, por exemplo).

    Quem pergunta pode seguir com as ferramentas num nível mais cauteloso em vez de cair para só texto."""


@dataclass
class ParametrosSessao:
    provedor: str
    nome: str
    formato: str
    programa: list
    modelo: str = ""
    esforco: str = ""
    acesso: str = "perguntar"
    instrucoes: str = ""
    cwd: str = ""
    ambiente: Optional[dict] = None
    dica_login: str = ""
    timeout_inatividade: float = 120.0
    timeout_total: float = 450.0
    cancel_check: Optional[Callable] = None
    # ---- continuidade: a sessão que continua de onde parou, em vez de uma nova a cada pergunta
    conversa: str = ""  # id da conversa no lançador ("" = sem continuidade: cada pergunta é uma sessão nova)
    retomar: str = ""  # id da sessão do próprio programa (thread do Codex, session do Claude Code) a retomar
    persistente: bool = False  # a conversa fica no histórico do programa (é o que permite retomar); False = efêmera
    # ---- integração com o Clippit
    mcp: Optional[dict] = None  # servidores MCP desta sessão: {"clippit": {"command": ..., "args": [...], "env": {...}}}
    liberadas: tuple = ()  # ferramentas MCP que NÃO pedem cartão de aprovação (a política: ferramentas_clippit)
    # Só o necessário: sem os plugins, hooks, memórias e servidores MCP da configuração pessoal do programa (que
    # deixavam cada pergunta lenta e faziam o agente usar ferramentas que a pessoa nunca pediu). False = tudo.
    enxuto: bool = True
    # Sem ferramentas: só responde com texto (assistente, ações no texto, doutor). Não pede aprovação a ninguém.
    somente_texto: bool = False


@dataclass
class Aprovacao:
    id: str
    tipo: str
    titulo: str
    detalhe: str
    opcoes: list


@dataclass
class Resultado:
    fim: str
    texto: str
    aprovacao: Optional[Aprovacao]
    passos: list
    uso: Optional[dict] = None
    modelo: Optional[str] = None
    # O id da sessão no próprio programa: guardado, deixa a conversa continuar depois que ele fechar.
    sessao_id: Optional[str] = None
    # O que o programa contou do limite da assinatura neste pedido (ver `agente/conta.py`), se contou.
    limites: Optional[dict] = None
    # Quanto da janela de contexto a conversa já usa: {"usado": tokens, "janela": tokens}, se o programa disse.
    contexto: Optional[dict] = None


class SessaoAgente(ABC):
    # Quem guarda a sessão (SessoesQuentes) liga isto: no fim do turno o programa fica aberto, esperando a próxima
    # pergunta da conversa, em vez de ser encerrado.
    manter_viva: bool = False

    @property
    def assinatura(self) -> str:
        """O que tem de ser igual para a sessão aberta servir de novo (programa, modelo, esforço, acesso, pasta...).
        Vazio = não dá para reaproveitar."""
        return ""

    @property
    def sessao_id(self) -> Optional[str]:
        """O id desta conversa no próprio programa (para retomar depois), se ele já deu um."""
        return None

    @property
    def retomou(self) -> Optional[bool]:
        """None = ninguém pediu para retomar uma sessão; True = retomou de onde parou; False = pediu e não deu
        (começou uma nova, e o texto usado foi a `reserva`): o servidor esquece o id que não serviu."""
        return None

    @abstractmethod
    def enviar(self, texto: str, ao_mudar: Callable, reserva: Optional[str] = None) -> Resultado:
        """Um turno. `texto` é só a pergunta quando a sessão continua (quente ou retomada); `reserva` é o texto a
        usar no lugar se ela NÃO puder continuar (a retomada falhou): a pergunta com o histórico da conversa."""
        ...

    @abstractmethod
    def responder(self, aprovacao_id: str, decisao: str, ao_mudar: Callable) -> Resultado:
        ...

    @abstractmethod
    def interromper(self) -> None:
        ...

    @abstractmethod
    def fechar(self) -> None:
        ...

    @property
    @abstractmethod
    def aberta(self) -> bool:
        ...


@dataclass
class _EntradaGerente:
    sessao: SessaoAgente
    aprovacao: Aprovacao
    timer: Optional[threading.Timer] = None
    contexto: Any = None  # o que quem guardou quer de volta ao retomar (o servidor guarda o alvo, para contar o uso)


class GerenteSessoes:
    """Sessões paradas aguardando decisão de aprovação."""

    def __init__(self, validade: float = 600.0, maximo: int = 3):
        self.validade = validade
        self.maximo = maximo
        self._lock = threading.Lock()
        self._por_id: dict = {}
        self._vivas: set = set()

    def guardar(self, sessao: SessaoAgente, aprovacao: Aprovacao, contexto: Any = None) -> None:
        expulsas = []
        with self._lock:
            while len(self._por_id) >= self.maximo:
                primeiro = next(iter(self._por_id))
                expulsas.append(self._por_id.pop(primeiro))
            entrada = _EntradaGerente(sessao, aprovacao, contexto=contexto)
            if self.validade > 0:
                entrada.timer = threading.Timer(self.validade, self._expirar_por_id, args=(aprovacao.id,))
                entrada.timer.daemon = True
                entrada.timer.start()
            self._por_id[aprovacao.id] = entrada
        # Fora do lock: fechar uma sessão volta a pegá-lo (`remover_viva`) e o Lock não é reentrante.
        for antiga in expulsas:
            self._expirar_entrada(antiga)

    def _expirar_por_id(self, aprovacao_id: str) -> None:
        with self._lock:
            entrada = self._por_id.pop(aprovacao_id, None)
        if entrada:
            self._expirar_entrada(entrada)

    def registrar_viva(self, sessao: SessaoAgente) -> None:
        with self._lock:
            self._vivas.add(sessao)

    def remover_viva(self, sessao: SessaoAgente) -> None:
        with self._lock:
            self._vivas.discard(sessao)

    def _expirar_entrada(self, entrada: _EntradaGerente) -> None:
        if entrada.timer:
            entrada.timer.cancel()
        self.remover_viva(entrada.sessao)
        try:
            entrada.sessao.fechar()
        except Exception:
            pass

    def fechar_todas(self) -> int:
        """Fecha sessões paradas e em turno (desligamento do servidor)."""
        with self._lock:
            paradas = list(self._por_id.values())
            self._por_id.clear()
            vivas = list(self._vivas)
            self._vivas.clear()
        vistos = set()
        n = 0
        for entrada in paradas:
            if entrada.timer:
                entrada.timer.cancel()
            chave = id(entrada.sessao)
            if chave in vistos:
                continue
            vistos.add(chave)
            try:
                entrada.sessao.fechar()
            except Exception:
                pass
            n += 1
        for sessao in vivas:
            chave = id(sessao)
            if chave in vistos:
                continue
            vistos.add(chave)
            try:
                sessao.fechar()
            except Exception:
                pass
            n += 1
        return n

    def retomar(self, aprovacao_id: str) -> Optional[SessaoAgente]:
        achado = self.retomar_com_contexto(aprovacao_id)
        return achado[0] if achado else None

    def retomar_com_contexto(self, aprovacao_id: str) -> Optional[tuple]:
        """`(sessão, contexto)` da aprovação, ou None se ela expirou (a sessão sai do gerenciador)."""
        with self._lock:
            entrada = self._por_id.pop(aprovacao_id, None)
        if entrada is None:
            return None
        if entrada.timer:
            entrada.timer.cancel()
        return entrada.sessao, entrada.contexto

    def cancelar_todas(self) -> int:
        with self._lock:
            itens = list(self._por_id.values())
            self._por_id.clear()
        for entrada in itens:
            self._expirar_entrada(entrada)
        return len(itens)

    def pendentes(self) -> int:
        with self._lock:
            return len(self._por_id)


def nova_aprovacao(tipo: str, titulo: str, detalhe: str, *, opcoes=None) -> Aprovacao:
    detalhe = detalhe or ""
    if len(detalhe) > 2000:
        corte = detalhe[:1999]
        if " " in corte:
            detalhe = corte[: corte.rfind(" ")] + "…"
        else:
            detalhe = corte + "…"
    return Aprovacao(
        id=secrets.token_urlsafe(16),
        tipo=tipo,
        titulo=titulo,
        detalhe=detalhe,
        opcoes=list(opcoes or OPCOES_APROVACAO),
    )


def criar_sessao(params: ParametrosSessao) -> SessaoAgente:
    if params.formato == "codex-app-server":
        from .codex import SessaoCodex
        return SessaoCodex(params)
    if params.formato == "claude-controle":
        from .claude import SessaoClaude
        return SessaoClaude(params)
    raise erros.ErroConfiguracao(
        f"O formato de agente {params.formato!r} não está configurado para {params.nome}.",
        provedor=params.provedor,
    )