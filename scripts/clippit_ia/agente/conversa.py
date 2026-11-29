"""Montagem de turno e resposta JSON do chat com agente (Codex, Claude Code)."""

from __future__ import annotations

import json
import os
import re
from typing import Callable, Optional

from .. import erros
from .sessao import Aprovacao, ParametrosSessao, Resultado

_MAX_TURNOS_HISTORICO = 12
_MAX_CHARS_TURNO = 4000
_MAX_TEXTO_ANEXO = 6000
_MAX_INSTRUCOES_BASE = 1700
_MAX_INSTRUCOES_PROJETO = 2000

_RESPOSTA_VAZIA = "O programa terminou sem escrever uma resposta."
_APROVACAO_EXPIRADA = (
    "Essa aprovação expirou (passou muito tempo ou o Clippit reiniciou). "
    "É só fazer a pergunta de novo."
)
_DECISAO_INVALIDA = "Não entendi essa escolha de aprovação. Tente de novo."
# A tela fechou o cartão sem a pessoa decidir: o programa é encerrado, não negado nem aprovado em nome dela.
DECISAO_CANCELAR = "cancelar"
_APROVACAO_CANCELADA = "Cancelado."

_RE_URL = re.compile(r"https?://[^\s\]\)\"']+")


class RastreadorTrecho:
    """Cada chamada publica e devolve só os passos do trecho atual. Numa pergunta nova o trecho é tudo; ao retomar
    depois de uma aprovação, ele começa no passo que estava esperando (que reaparece com o estado novo) e segue
    com o que vier depois, sem repetir o que a tela já mostra."""

    def __init__(self, retomada: bool = False):
        self._inicio = 0
        self._falta_achar_inicio = retomada

    def _achar_inicio(self, passos: list) -> None:
        for i, p in enumerate(passos):
            if p.get("estado") == "espera":
                self._inicio = i
                return
        # Quando o programa já tirou o passo do estado "espera", ele é o último: nada novo veio antes da resposta.
        self._inicio = max(0, len(passos) - 1)

    def trecho(self, passos: list) -> list:
        if self._falta_achar_inicio and passos:
            self._falta_achar_inicio = False  # acha uma vez só, na primeira lista que chega
            self._achar_inicio(passos)
        return list(passos[self._inicio :])


def montar_texto_continuacao(pergunta: str, anexos=None) -> str:
    """Só a pergunta nova (e anexos), para turnos seguintes com a sessão quente ou retomada."""
    return montar_texto(pergunta, None, anexos)


def montar_texto(pergunta: str, historico=None, anexos=None) -> str:
    partes = []
    if historico:
        linhas = []
        for item in historico[-_MAX_TURNOS_HISTORICO:]:
            if not isinstance(item, dict):
                continue
            role = (item.get("role") or "").strip().lower()
            if role not in ("user", "assistant"):
                continue
            conteudo = (item.get("content") or "")[:_MAX_CHARS_TURNO]
            if not conteudo.strip():
                continue
            rotulo = "Usuário" if role == "user" else "Assistente"
            linhas.append(f"{rotulo}: {conteudo}")
        if linhas:
            partes.append("Conversa até aqui:\n" + "\n".join(linhas))
    if anexos:
        for a in anexos:
            if not isinstance(a, dict):
                continue
            tipo = (a.get("tipo") or "").strip()
            nome = (a.get("nome") or "").strip()
            if tipo == "app":
                partes.append(f"- app @{nome or '?'}")
            elif tipo == "arquivo":
                caminho = (a.get("caminho") or nome or "").strip()
                partes.append(f"- arquivo @{nome or '?'}: {caminho}")
            elif tipo == "texto":
                texto = (a.get("texto") or "")[:_MAX_TEXTO_ANEXO]
                if texto.strip():
                    partes.append(f"[Texto selecionado]\n{texto}")
            elif tipo == "imagem":
                caminho = (a.get("caminho") or nome or "").strip()
                partes.append(
                    f"- imagem anexa: {caminho} (veja com a sua ferramenta de leitura)"
                )
    partes.append((pergunta or "").strip())
    return "\n\n".join(p for p in partes if p)


def instrucoes(
    nome_usuario: str = "",
    data_hora: str = "",
    *,
    acesso: str = "perguntar",
    com_ferramentas_clippit: bool = True,
    instrucoes_projeto: str = "",
) -> str:
    dono = f" de {nome_usuario}" if (nome_usuario or "").strip() else ""
    agora = data_hora or ""
    partes = [
        f"Você responde no Clippit, assistente do computador{dono} (Linux, GNOME). "
        "Português do Brasil, frases curtas: a janela de chat é pequena.",
    ]
    if com_ferramentas_clippit:
        partes.append(
            "Você roda num sandbox: pelo shell não vê processos, janelas nem volume do computador. "
            "Para isso use as ferramentas do servidor MCP `clippit`."
        )
        partes.append(
            "Mapa: processos, memória e CPU em uso → processos; RAM, GPU e bateria → info_sistema; apps mais "
            "usados → apps_mais_usados; abrir → abrir; janelas → janelas; volume/brilho/wifi/"
            "bluetooth/tema/música → controles; cópias recentes → historico_copiados; colar no campo → "
            "escrever_no_campo; tela → print_da_tela; arquivos → organizar_arquivos; git → git; disco → "
            "espaco_em_disco; contas → calcular; unidades → converter; notas/lembretes → notas, lembrete, "
            "lembretes; script demorado → tarefa_longa (tarefas para ver); projeto no editor → abrir_projeto; "
            "arquivos recentes → arquivos_recentes; fechar programa → encerrar_programa; converter arquivos → "
            "converter_arquivos; energia/jogo → modo_de_energia; problema do Clippit → diagnosticar; "
            "clima/cotação/notícias → clima, cotacao, noticias; pesquisa → pesquisar_web e abrir_pagina. "
            "Dúvida ambígua → perguntar_usuario (opções reais, sem 'Outro'). Depois de perguntar_usuario, "
            "organizar_arquivos, tarefa_longa ou encerrar_programa siga a orientação que a ferramenta devolver."
        )
    partes.append(
        "Use o shell do programa para comandos que não tenham ferramenta no Clippit. "
        "Não invente números nem fatos; diga o que não conseguiu."
    )
    if str(acesso or "") == "leitura":
        partes.append("Nível só leitura: você só pode ler; não mude nada no computador.")
    partes.append(f"Agora: {agora}.")
    # A parte fixa tem um teto (é custo de tokens a cada conversa nova); as instruções do projeto vêm depois dele,
    # inteiras (até 2000 caracteres): cortar o total deixaria a regra da pessoa pela metade.
    texto = " ".join(partes)
    if len(texto) > _MAX_INSTRUCOES_BASE:
        texto = texto[:_MAX_INSTRUCOES_BASE]
    projeto = (instrucoes_projeto or "").strip()
    if projeto:
        texto = f"{texto} Instruções deste projeto: {projeto[:_MAX_INSTRUCOES_PROJETO]}"
    return texto


def _agente_completo(cfg: Optional[dict]) -> bool:
    if not cfg:
        return False
    return str(cfg.get("agente_completo", "false")).strip().lower() in ("true", "1", "sim")


def parametros_sessao(
    ag,
    instrucoes_texto: str,
    cancel_check: Optional[Callable] = None,
    *,
    conversa: str = "",
    retomar: str = "",
    persistente: bool = False,
    enxuto: Optional[bool] = None,
    mcp: Optional[dict] = None,
    liberadas: tuple = (),
    cwd: Optional[str] = None,
    cfg: Optional[dict] = None,
) -> ParametrosSessao:
    if enxuto is None:
        enxuto = not _agente_completo(cfg)
    pasta = (cwd or "").strip() or os.path.expanduser("~")
    return ParametrosSessao(
        provedor=ag.provedor.id,
        nome=ag.nome,
        formato=ag.formato,
        programa=list(ag.programa),
        modelo=ag.modelo,
        esforco=ag.esforco,
        acesso=ag.acesso,
        instrucoes=instrucoes_texto,
        cwd=pasta,
        # O ambiente do agente já é o do processo menos o que desviaria da assinatura (`ambiente_cli`): somar o
        # `os.environ` de volta devolveria a chave de API e a assinatura deixaria de ser a usada.
        ambiente=dict(ag.ambiente) if ag.ambiente else None,
        dica_login=ag.dica_login,
        timeout_inatividade=120.0,
        timeout_total=450.0,
        cancel_check=cancel_check,
        conversa=conversa,
        retomar=retomar,
        persistente=persistente,
        enxuto=enxuto,
        mcp=mcp,
        liberadas=tuple(liberadas or ()),
    )


def assinatura_para_agente(ag, instrucoes_texto: str, cancel_check: Optional[Callable] = None, **kwargs) -> str:
    """A assinatura que `criar_sessao` usaria com estes parâmetros (não abre processo)."""
    from .sessao import criar_sessao  # import tardio: evita ciclo com codex/claude

    params = parametros_sessao(ag, instrucoes_texto, cancel_check, **kwargs)
    return criar_sessao(params).assinatura


def pedido_nao_saiu(erro: BaseException) -> bool:
    """O pedido não chegou a ser atendido (sem rede, programa que não abre): não conta no limite do dia, como nos
    outros provedores. O Parar não entra aqui: a pergunta já saiu e pode ter gasto a assinatura."""
    return isinstance(erro, (erros.ErroRede, erros.ErroConfiguracao))


def passos_strings(passos: list) -> list:
    saida = []
    for p in passos:
        titulo = (p.get("titulo") or "").strip()
        detalhe = (p.get("detalhe") or "").strip()
        if titulo and detalhe:
            saida.append(f"{titulo}: {detalhe}")
        elif titulo:
            saida.append(titulo)
        elif detalhe:
            saida.append(detalhe)
    return saida


def fontes_de_passos(passos: list) -> list:
    urls = []
    for p in passos:
        ferramenta = (p.get("ferramenta") or "").lower()
        if ferramenta not in ("web", "webfetch", "websearch"):
            det = p.get("detalhe") or ""
            if "http" in det:
                urls.extend(_RE_URL.findall(det))
            continue
        det = (p.get("detalhe") or "") + " " + (p.get("resumo") or "")
        urls.extend(_RE_URL.findall(det))
    vistos = []
    for u in urls:
        if u not in vistos:
            vistos.append(u)
    return vistos[:8]


def aprovacao_json(ap: Aprovacao) -> dict:
    return {
        "id": ap.id,
        "tipo": ap.tipo,
        "titulo": ap.titulo,
        "detalhe": ap.detalhe,
        "opcoes": list(ap.opcoes),
    }


def envelope_base() -> dict:
    return {
        "fontes": [],
        "saidas": [],
        "acoes": [],
        "escolha": None,
        "confirmar": None,
        "aprovar": None,
    }


def json_resposta_curta(texto: str) -> str:
    corpo = envelope_base()
    corpo.update({"resposta": texto, "passos": []})
    return json.dumps(corpo, ensure_ascii=False)


def json_de_resultado(res: Resultado, trecho: RastreadorTrecho, extras: Optional[dict] = None) -> str:
    pedaco = trecho.trecho(res.passos)
    corpo = envelope_base()
    corpo["passos"] = passos_strings(pedaco)
    corpo["fontes"] = fontes_de_passos(pedaco)
    if res.fim == "aprovacao" and res.aprovacao:
        corpo["aprovar"] = aprovacao_json(res.aprovacao)
        corpo["resposta"] = res.texto or ""
    else:
        texto = (res.texto or "").strip()
        corpo["resposta"] = texto or _RESPOSTA_VAZIA
    if extras:
        for chave in ("saidas", "acoes", "escolha", "confirmar"):
            if chave in extras:
                corpo[chave] = extras[chave]
    return json.dumps(corpo, ensure_ascii=False)


def publicar_trecho(
    publicar: Callable[[str], None],
    trecho: RastreadorTrecho,
    passos: list,
    pensando: bool,
    texto: str,
) -> None:
    vivo = trecho.trecho(passos)
    publicar(
        json.dumps({"passos": vivo, "pensando": pensando, "texto": texto}, ensure_ascii=False)
    )


def _aviso_protocolo_antigo(nome_programa: str) -> tuple:
    return (
        "Modo com ferramentas indisponível",
        f"O {nome_programa} deste computador é antigo demais para o modo com ferramentas; "
        f"respondi só com texto. Atualize o {nome_programa}.",
    )


def _aviso_nivel_indisponivel(nome_programa: str) -> tuple:
    return (
        "Modo automático indisponível",
        f"O {nome_programa} deste computador não aceitou o modo automático; segui com as ferramentas no nível "
        "“Perguntar antes” (você aprova cada ação).",
    )


def passo_nivel_indisponivel(nome_programa: str) -> str:
    """O aviso como texto, para a lista `passos` da resposta."""
    titulo, detalhe = _aviso_nivel_indisponivel(nome_programa)
    return f"{titulo}: {detalhe}"


def passo_protocolo_antigo(nome_programa: str) -> str:
    """O aviso como texto, para a lista `passos` da resposta."""
    titulo, detalhe = _aviso_protocolo_antigo(nome_programa)
    return f"{titulo}: {detalhe}"


def passo_protocolo_antigo_ao_vivo(nome_programa: str) -> dict:
    """O mesmo aviso como passo da tela: o chat do lançador mostra os passos do arquivo de status, não os da
    resposta, então é por aqui que a pessoa fica sabendo que o programa dela é antigo."""
    titulo, detalhe = _aviso_protocolo_antigo(nome_programa)
    return {"ferramenta": "aviso", "titulo": titulo, "detalhe": detalhe, "estado": "info"}