"""O agente do chat: Codex e Claude Code usando as ferramentas que já têm, neste computador.

  acesso.py   níveis de acesso (pedir aprovação, só ler, aceitar edições, automático, acesso total) e o que cada programa oferece
  sessao.py   contrato público (ParametrosSessao, SessaoAgente, GerenteSessoes, criar_sessao)
  quentes.py  sessões que continuam de onde pararam (SessoesQuentes) e a memória de retomada
  codex.py    protocolo `codex app-server`
  claude.py   protocolo Claude stream-json com controle
"""

from .quentes import SessoesQuentes, id_conversa_valido, id_sessao_valido
from .sessao import (
    Aprovacao,
    GerenteSessoes,
    NivelIndisponivel,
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
    "SessoesQuentes",
    "NivelIndisponivel",
    "ProtocoloIndisponivel",
    "criar_sessao",
    "id_conversa_valido",
    "id_sessao_valido",
]