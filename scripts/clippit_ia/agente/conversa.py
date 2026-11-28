"""Montagem de turno e resposta JSON do chat com agente (Codex, Claude Code)."""

from __future__ import annotations

import json
import os
import re
from typing import Callable, Optional

from .sessao import Aprovacao, ParametrosSessao, Resultado

_MAX_TURNOS_HISTORICO = 12
_MAX_CHARS_TURNO = 4000
_MAX_TEXTO_ANEXO = 6000

_RESPOSTA_VAZIA = "O programa terminou sem escrever uma resposta."
_APROVACAO_EXPIRADA = (
    "Essa aprovação expirou (passou muito tempo ou o Clippit reiniciou). "
    "É só fazer a pergunta de novo."
)
_DECISAO_INVALIDA = "Não entendi essa escolha de aprovação. Tente de novo."

_RE_URL = re.compile(r"https?://[^\s\]\)\"']+")


class RastreadorTrecho:
    """Cada chamada publica e devolve só os passos do trecho atual."""

    def __init__(self):
        self._inicio = 0

    def reset(self) -> None:
        self._inicio = 0

    def marcar_fim(self, passos: list) -> None:
        self._inicio = len(passos)

    def preparar_retomada(self, passos: list) -> None:
        for i, p in enumerate(passos):
            if p.get("estado") == "espera":
                self._inicio = i
                return
        self._inicio = max(0, len(passos) - 1)

    def trecho(self, passos: list) -> list:
        return list(passos[self._inicio :])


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


def instrucoes(nome_usuario: str = "", data_hora: str = "") -> str:
    dono = f" de {nome_usuario}" if (nome_usuario or "").strip() else ""
    agora = data_hora or ""
    return (
        f"Você está respondendo dentro do Clippit, o assistente do computador{dono} "
        "(Linux, GNOME). Responda em português do Brasil, curto e direto: a resposta aparece "
        "numa janela de chat pequena, então prefira frases e listas curtas, sem tabelas largas. "
        "Você está no computador da pessoa e pode usar as suas ferramentas (rodar comandos, "
        "ler arquivos, pesquisar na internet) sempre que a resposta depender disso, em vez de "
        "dizer que não consegue. Faça só o que foi pedido. Não invente números, preços ou fatos: "
        f"se não conseguiu descobrir, diga. Agora: {agora}."
    )


def parametros_sessao(
    ag,
    instrucoes_texto: str,
    cancel_check: Optional[Callable] = None,
) -> ParametrosSessao:
    return ParametrosSessao(
        provedor=ag.provedor.id,
        nome=ag.nome,
        formato=ag.formato,
        programa=list(ag.programa),
        modelo=ag.modelo,
        esforco=ag.esforco,
        acesso=ag.acesso,
        instrucoes=instrucoes_texto,
        cwd=os.path.expanduser("~"),
        # O ambiente do agente já é o do processo menos o que desviaria da assinatura (`ambiente_cli`): somar o
        # `os.environ` de volta devolveria a chave de API e a assinatura deixaria de ser a usada.
        ambiente=dict(ag.ambiente) if ag.ambiente else None,
        dica_login=ag.dica_login,
        timeout_inatividade=120.0,
        timeout_total=450.0,
        cancel_check=cancel_check,
    )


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


def json_de_resultado(res: Resultado, trecho: RastreadorTrecho) -> str:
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


def passo_protocolo_antigo(nome_programa: str) -> str:
    return (
        f"Modo com ferramentas indisponível: O {nome_programa} deste computador é antigo demais "
        f"para o modo com ferramentas; respondi só com texto. Atualize o {nome_programa}."
    )