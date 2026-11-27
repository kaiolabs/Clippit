"""O agente do chat: Codex e Claude Code usando as ferramentas que já têm, neste computador.

  acesso.py   níveis de acesso (pedir aprovação, só ler, aceitar edições, acesso total) e o que cada programa oferece
  sessao.py   contrato público (ParametrosSessao, SessaoAgente, GerenteSessoes, criar_sessao)
  codex.py    protocolo `codex app-server`
  claude.py   protocolo Claude stream-json com controle
"""

from .sessao import (
    Aprovacao,
    GerenteSessoes,
    ParametrosSessao,
    ProtocoloIndisponivel,
    Resultado,
    SessaoAgente,
    criar_sessao,
)

__all__ = [
    "ParametrosSessao",
    "Aprovacao",
    "Resultado",
    "SessaoAgente",
    "GerenteSessoes",
    "ProtocoloIndisponivel",
    "criar_sessao",
]