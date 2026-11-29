"""O limite de uso da assinatura do Claude Code (janela de 5 horas e semana), como o Orca mostra.

O Claude Code não diz a porcentagem usada no stream-json (o `rate_limit_event` só traz o aviso e a hora do
reinício). Quem sabe é o servidor da Anthropic, que responde à mesma conta que o Claude Code já usa:
`GET /api/oauth/usage` com o login que o próprio Claude Code guardou em `~/.claude/.credentials.json`.

Cuidados: o login só é lido para esta consulta, só vai para o `api.anthropic.com` (https) e nunca é gravado, mostrado
nem posto em mensagem de erro. Não renovamos o login (isso é do Claude Code): se ele venceu, o limite fica como
estava até a próxima vez que o Claude Code for usado."""

from __future__ import annotations

import datetime
import json
import os
import time
from typing import Optional

from .. import erros, rede

URL_USO = "https://api.anthropic.com/api/oauth/usage"
_BETA = "oauth-2025-04-20"

_JANELAS = (
    ("five_hour", "Janela de 5 horas", 300),
    ("seven_day", "Semana", 10080),
    ("seven_day_opus", "Opus", None),
    ("seven_day_sonnet", "Sonnet", None),
)


def _arquivo_de_login(home: Optional[str], ambiente: Optional[dict]) -> str:
    env = ambiente if ambiente is not None else os.environ
    pasta = env.get("CLAUDE_CONFIG_DIR")
    if not pasta:
        pasta = os.path.join(home or os.path.expanduser("~"), ".claude")
    return os.path.join(pasta, ".credentials.json")


def ler_token(home: Optional[str] = None, ambiente: Optional[dict] = None, agora: Optional[float] = None) -> str:
    """O token de acesso do Claude Code, ou "" se não há login de assinatura (ou ele já venceu)."""
    try:
        with open(_arquivo_de_login(home, ambiente), encoding="utf-8") as f:
            dados = json.load(f)
    except (OSError, ValueError):
        return ""
    oauth = dados.get("claudeAiOauth") if isinstance(dados, dict) else None
    if not isinstance(oauth, dict):
        return ""
    token = oauth.get("accessToken")
    if not isinstance(token, str) or not token:
        return ""
    vence = oauth.get("expiresAt")
    ts = time.time() if agora is None else agora
    if isinstance(vence, (int, float)) and vence / 1000.0 <= ts:
        return ""
    return token


def _epoch(texto) -> Optional[int]:
    if not isinstance(texto, str) or not texto:
        return None
    try:
        d = datetime.datetime.fromisoformat(texto.replace("Z", "+00:00"))
    except ValueError:
        return None
    if d.tzinfo is None:
        d = d.replace(tzinfo=datetime.timezone.utc)
    return int(d.timestamp())


def normalizar_uso(corpo: dict) -> list:
    """`[{id, nome, usado_pct, reinicia_em, janela_min}]` da resposta do servidor. Janela ausente não entra."""
    if not isinstance(corpo, dict):
        return []
    saida = []
    for chave, nome, mins in _JANELAS:
        janela = corpo.get(chave)
        if not isinstance(janela, dict):
            continue
        pct = janela.get("utilization")
        try:
            pct = round(float(pct), 1) if pct is not None else None
        except (TypeError, ValueError):
            pct = None
        if pct is None and chave not in ("five_hour", "seven_day"):
            continue
        saida.append({"id": chave, "nome": nome, "usado_pct": pct,
                      "reinicia_em": _epoch(janela.get("resets_at")), "janela_min": mins})
    return saida


def ler_uso(home: Optional[str] = None, ambiente: Optional[dict] = None, timeout: float = 8.0) -> list:
    """Os limites de agora. Levanta ErroProvedor se não deu (sem login, venceu, sem rede); a mensagem nunca leva o
    token."""
    token = ler_token(home, ambiente)
    if not token:
        raise erros.ErroProvedor("Sem login válido do Claude Code para ler o limite.", provedor="cli-claude")
    resp = rede.abrir(URL_USO, metodo="GET", timeout=timeout, provedor=None, segredos=(token,),
                      cabecalhos={"Authorization": f"Bearer {token}", "anthropic-beta": _BETA})
    return normalizar_uso(rede.ler_json(resp, None, (token,)))
