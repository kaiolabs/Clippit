"""Retornos tipados do processamento de eventos do programa."""

from __future__ import annotations

from dataclasses import dataclass
from enum import Enum
from typing import Optional

# Objeto sentinela: fila vazia no timeout do poll (distinto de None = fim da leitura).
TIMEOUT_FILA = object()


class FimTurno(Enum):
    CONTINUAR = "continuar"
    APROVACAO = "aprovacao"
    COMPLETO = "completo"
    INTERROMPIDO = "interrompido"


@dataclass
class EfeitoEvento:
    fim: FimTurno = FimTurno.CONTINUAR
    texto_vivo: Optional[str] = None  # None = sem mudança
    pensando: Optional[bool] = None
    publicar: bool = False
    nova_mensagem: bool = False
    ferramenta_iniciou: bool = False
    ferramenta_concluiu: bool = False