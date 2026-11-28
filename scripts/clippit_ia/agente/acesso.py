"""Níveis de acesso do agente (Codex, Claude Code) no chat do Clippit.

O Codex e o Claude Code são programas inteiros, com ferramentas próprias (rodar comandos, ler e editar
arquivos, pesquisar na web). No chat eles usam essas ferramentas neste computador; o que muda de um nível para
outro é quanto eles podem fazer sozinhos. Os níveis seguem os "modos de permissão" do Orca (pedir aprovação,
aceitar edições, automático, acesso total), com o texto do Clippit. O automático é o "approve for me" do Codex
(sandbox de trabalho + revisão automática dos pedidos) e o modo `auto` do Claude Code.

Este módulo só descreve os níveis (nome, texto, risco) e diz quais cada programa oferece, lendo o bloco
`cli.agente` do catálogo. Quem traduz um nível para os argumentos de cada programa são os módulos de cada
protocolo (`codex.py`, `claude.py`).

  catalogo.json → "cli": {"agente": {"formato": "codex-app-server", "acessos": ["perguntar", ...],
                                     "terminal": true}}
"""

from __future__ import annotations

from typing import Optional

# As duas chaves do corretor.conf (o painel grava, o servidor lê). Só a tarefa `chat` é um agente: o corretor,
# o assistente de resposta, as ações no texto e o doutor continuam respondendo só com texto.
CHAVE_ACESSO = "acesso_chat"
CHAVE_MODO = "modo_chat"

PERGUNTAR = "perguntar"
LEITURA = "leitura"
AUTOMATICO = "automatico"
EDICOES = "edicoes"
TOTAL = "total"

# O nível que vale quando a pessoa não escolheu (ou escolheu um que o programa não oferece): o que mais
# protege sem deixar o agente inútil (ele consulta à vontade e pergunta antes de mudar algo).
PADRAO = PERGUNTAR

MODO_CONVERSA = "conversa"
MODO_TERMINAL = "terminal"
MODO_PADRAO = MODO_CONVERSA

ACESSOS = {
    PERGUNTAR: {
        "nome": "Pedir aprovação",
        "descricao": "Consulta o computador à vontade (lê arquivos, vê processos). Antes de mudar algo, "
                     "pergunta a você no chat.",
        "risco": False,
    },
    LEITURA: {
        "nome": "Só ler",
        "descricao": "Consulta o computador, mas nunca muda nada e não pergunta: o que exigir uma mudança "
                     "é recusado.",
        "risco": False,
    },
    AUTOMATICO: {
        "nome": "Automático",
        "descricao": "Trabalha sozinho numa pasta de trabalho do Clippit (ou na do projeto) e a revisão automática "
                     "do programa aprova o que é seguro e recusa o arriscado, sem te perguntar.",
        "risco": False,
    },
    EDICOES: {
        "nome": "Aceitar edições",
        "descricao": "Edita arquivos da sua pasta pessoal sem perguntar. O resto (comandos, outros "
                     "lugares) ainda pede a sua aprovação.",
        "risco": False,
    },
    TOTAL: {
        "nome": "Acesso total",
        "descricao": "Faz tudo o que quiser, sem perguntar: instala, apaga e mexe em qualquer arquivo "
                     "seu. Só use se confia no que está pedindo.",
        "risco": True,
    },
}


def bloco_agente(cli: Optional[dict]) -> Optional[dict]:
    """O bloco `cli.agente` do catálogo, ou None se o programa não tem modo agente."""
    bloco = (cli or {}).get("agente")
    return bloco if isinstance(bloco, dict) and bloco.get("formato") else None


def ids_oferecidos(cli: Optional[dict]) -> list:
    """Os níveis que o programa oferece, na ordem do catálogo (só os que o Clippit conhece)."""
    bloco = bloco_agente(cli)
    if not bloco:
        return []
    ids = [i for i in (bloco.get("acessos") or []) if i in ACESSOS]
    return ids or [PADRAO]


def acesso_valido(valor, cli: Optional[dict]) -> str:
    """O nível a usar: o escolhido, se o programa o oferece; senão o padrão (ou o primeiro que ele oferece)."""
    oferecidos = ids_oferecidos(cli)
    texto = str(valor or "").strip()
    if texto in oferecidos:
        return texto
    if PADRAO in oferecidos or not oferecidos:
        return PADRAO
    return oferecidos[0]


def modo_valido(valor, cli: Optional[dict]) -> str:
    """`conversa` (o Clippit conversa com o programa e mostra o que ele faz) ou `terminal` (abre o programa
    no terminal). `terminal` só vale se o catálogo diz que o programa sabe abrir assim."""
    bloco = bloco_agente(cli)
    if str(valor or "").strip() == MODO_TERMINAL and bloco and bloco.get("terminal"):
        return MODO_TERMINAL
    return MODO_PADRAO


def escolha_do_chat(cfg: dict, cli: Optional[dict]) -> tuple:
    """(acesso, modo) que valem para o chat, lidos do corretor.conf e ajustados ao que o programa oferece."""
    return acesso_valido(cfg.get(CHAVE_ACESSO), cli), modo_valido(cfg.get(CHAVE_MODO), cli)


def descrever(cli: Optional[dict]) -> Optional[dict]:
    """O que o painel mostra do modo agente de um programa (vai em `agente` no `--provedores`), ou None."""
    bloco = bloco_agente(cli)
    if not bloco:
        return None
    ids = ids_oferecidos(cli)
    return {
        "formato": str(bloco["formato"]),
        "acessos": [{"id": i, **ACESSOS[i]} for i in ids],
        "padrao": acesso_valido("", cli),
        "terminal": bool(bloco.get("terminal")),
    }
