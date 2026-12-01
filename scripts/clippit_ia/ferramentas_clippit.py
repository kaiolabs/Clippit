"""As ferramentas do Clippit que o agente do chat (Codex, Claude Code) pode usar, e o que cada nível de acesso deixa.

O agente roda no sandbox do próprio programa: lá dentro ele não enxerga os processos do computador, as janelas, o
volume. As ferramentas do Clippit (`TOOLS` em `scripts/clippit-correct`) rodam fora dele, no servidor do Clippit, e
chegam ao agente por um servidor MCP (`clippit-correct --mcp`). Esta tabela diz quais são oferecidas e o que cada
uma é, para o nível de acesso do chat decidir o que fica disponível e o que pede cartão de aprovação.

Classes:
  leitura    só lê (informações do sistema, arquivos, web, clima...). Sem cartão em qualquer nível.
  interface  mexe no que é da pessoa de um jeito leve e desfazível (janelas, volume, notas, abrir um app, colar no
             campo). Sem cartão: é para isso que o Clippit existe. Não existe no nível "só ler".
  confirma   o que pode alterar arquivos ou fechar programas (organizar arquivos, rodar tarefa, encerrar programa).
             A própria ferramenta não executa: ela entrega o pedido à tela do Clippit, onde a pessoa vê o comando e
             aperta Rodar (a confirmação é essa, por isso também não gera cartão do Codex). Não existe em "só ler".

Ficam de fora do MCP: `executar_comando` (o agente já tem o shell dele, com a política de aprovação dele; a
ferramenta do Clippit rodaria fora do sandbox e passaria por cima do nível escolhido) e `traduzir` (chama um modelo:
o agente traduz sozinho e não deve acionar outro modelo de dentro de uma conversa).
"""

from __future__ import annotations

from typing import Optional

SERVIDOR = "clippit"

LEITURA = "leitura"
INTERFACE = "interface"
CONFIRMA = "confirma"

CLASSES = {
    # ---- só lê
    "info_sistema": LEITURA,
    "processos": LEITURA,
    "pesquisar_web": LEITURA,
    "noticias": LEITURA,
    "cotacao": LEITURA,
    "abrir_pagina": LEITURA,
    "data_hora": LEITURA,
    "buscar_arquivos": LEITURA,
    "buscar_documentos": LEITURA,
    "area_de_transferencia": LEITURA,
    "apps_mais_usados": LEITURA,
    "git": LEITURA,
    "espaco_em_disco": LEITURA,
    "calcular": LEITURA,
    "converter": LEITURA,
    "arquivos_recentes": LEITURA,
    "ler_arquivo": LEITURA,
    "clima": LEITURA,
    # ---- mexe na interface e nos dados do Clippit
    "janelas": INTERFACE,
    "controles": INTERFACE,
    "historico_copiados": INTERFACE,
    "escrever_no_campo": INTERFACE,
    "print_da_tela": INTERFACE,
    "notas": INTERFACE,
    "tarefas": INTERFACE,
    "abrir_projeto": INTERFACE,
    "modo_de_energia": INTERFACE,
    "diagnosticar": INTERFACE,
    "abrir": INTERFACE,
    "perguntar_usuario": INTERFACE,
    "lembrete": INTERFACE,
    "lembretes": INTERFACE,
    "criar_snippet": INTERFACE,
    "converter_arquivos": INTERFACE,
    # ---- passa pelo Rodar da tela do Clippit
    "organizar_arquivos": CONFIRMA,
    "tarefa_longa": CONFIRMA,
    "encerrar_programa": CONFIRMA,
}

# As ferramentas do registro que o MCP não oferece (e por quê, no texto acima). Um teste confere que toda ferramenta
# nova do `TOOLS` entra em `CLASSES` ou aqui: ela não pode ficar sem classe por esquecimento.
FORA_DO_MCP = frozenset({"executar_comando", "traduzir"})

# No nível "só ler" as ferramentas mistas (listar x mexer) ficam só com o que é leitura. Cada uma diz qual
# argumento escolhe a ação e quais valores são só leitura (vazio = o padrão da ferramenta, que é ler).
ACOES_DE_LEITURA = {
    "janelas": ("acao", {"", "listar"}),
    "controles": ("acao", {"", "estado"}),
    "tarefas": ("acao", {"", "listar", "ver"}),
    "notas": ("acao", {"", "listar", "buscar", "procurar"}),
    "lembretes": ("cancelar", {""}),
    "historico_copiados": ("copiar_id", {""}),
}

NIVEL_SO_LER = "leitura"


def classe(nome: str) -> Optional[str]:
    """A classe da ferramenta, ou None se o MCP não a oferece."""
    return CLASSES.get(str(nome or ""))


def exposta(nome: str) -> bool:
    return classe(nome) is not None


def somente_leitura(nome: str) -> bool:
    """Vira a dica `readOnlyHint` do MCP: o Codex não pede aprovação de ferramenta só de leitura."""
    return classe(nome) == LEITURA


def oferecidas(acesso: str) -> list:
    """Os nomes que o MCP lista neste nível de acesso (no "só ler": as de leitura e as mistas, que ali só leem)."""
    if str(acesso or "") != NIVEL_SO_LER:
        return list(CLASSES)
    return [n for n, c in CLASSES.items() if c == LEITURA or n in ACOES_DE_LEITURA]


def recusa(nome: str, args: Optional[dict], acesso: str) -> str:
    """Por que a ferramenta não pode rodar neste nível, ou "" se pode. É o texto que volta para o agente."""
    c = classe(nome)
    if c is None:
        return f"A ferramenta {nome!r} não existe no Clippit."
    if str(acesso or "") != NIVEL_SO_LER or c == LEITURA:
        return ""
    regra = ACOES_DE_LEITURA.get(nome)
    if regra is not None:
        chave, validos = regra
        valor = str((args or {}).get(chave) or "").strip().lower()
        if valor in validos:
            return ""
    return (f"O chat está no nível 'Só ler': {nome} mexeria no computador. "
            "Diga ao usuário que ele pode trocar o acesso em "
            "Configurações → Inteligência artificial → Nuvem e assinaturas.")


def nome_qualificado(nome: str) -> str:
    """Como o Claude Code chama a ferramenta MCP (`mcp__<servidor>__<ferramenta>`)."""
    return f"mcp__{SERVIDOR}__{nome}"


def liberadas(acesso: str) -> tuple:
    """As ferramentas que rodam sem cartão neste nível (todas as oferecidas: a confirmação das que mexem fica na
    tela do Clippit, não no cartão do programa)."""
    return tuple(oferecidas(acesso))
