"""Traduz texto de erro do programa em ErroProvedor (mesmas pistas que adaptadores/cli)."""

from __future__ import annotations

import re
from typing import Optional

from .. import erros, rede

_RE_AUTH = re.compile(
    r"(/login\b|not logged in|please log in|authenticate|authentication required|fa[cç]a login|entrar com)",
    re.I,
)
_RE_LIMITE = re.compile(
    r"(usage limit|usage_limit|rate limit|limit reached|five.hour|quota|\blimit\b)",
    re.I,
)
_RE_SEM_APP = re.compile(
    r"(unrecognized subcommand|unknown command|no such subcommand)",
    re.I,
)


def stderr_sem_app_server(texto: str) -> bool:
    return bool(_RE_SEM_APP.search(texto or ""))


def classificar_saida(
    texto: str,
    *,
    provedor: str,
    dica_login: str = "",
) -> Optional[erros.ErroProvedor]:
    if not texto:
        return None
    red = rede.redigir(texto)
    if _RE_AUTH.search(red):
        entrada = dica_login or "login"
        return erros.ErroAutenticacao(
            f"É preciso entrar na sua assinatura. Rode `{entrada}` no terminal.",
            provedor=provedor,
            detalhe=red[:500],
        )
    if _RE_LIMITE.search(red):
        erro = erros.ErroLimite(
            red.strip()[:400] or "Limite de uso da assinatura atingido. Tente de novo mais tarde.",
            provedor=provedor,
            detalhe=red[:500],
        )
        erro.recuperavel = False
        return erro
    return None


def erro_servidor(texto: str, *, provedor: str, nome: str, codigo_saida=None) -> erros.ErroServidor:
    fim = rede.redigir((texto or "").strip())
    if len(fim) > 400:
        fim = "…" + fim[-400:]
    if fim:
        msg = f"O {nome} respondeu com erro. {fim}"
    elif codigo_saida is not None:
        if codigo_saida < 0:
            msg = f"O {nome} fechou sozinho (sinal {-codigo_saida})."
        else:
            msg = f"O {nome} fechou sozinho (código {codigo_saida})."
    else:
        msg = f"O {nome} respondeu com erro."
    return erros.ErroServidor(msg, provedor=provedor, detalhe=fim)