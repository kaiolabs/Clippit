"""Plano e limites a partir do stream-json do Claude Code (sem expor conta/e-mail)."""

from __future__ import annotations

import time
from typing import Optional

from .. import erros, rede
from . import processo, sessao


def rotulo_plano_claude(subscription_type: str) -> str:
    """"Claude Pro" (como o `initialize` do Claude Code devolve), "pro", "max_5x"… → "Pro", "Pro", "Max 5x"."""
    t = (subscription_type or "").strip().lower().replace(" ", "_")
    if t.startswith("claude_"):
        t = t[len("claude_"):]
    if not t:
        return ""
    mapa = {
        "pro": "Pro",
        "max": "Max",
        "max_5x": "Max 5x",
        "max_20x": "Max 20x",
        "team": "Team",
        "enterprise": "Enterprise",
        "free": "Gratuito",
    }
    if t in mapa:
        return mapa[t]
    return t.replace("_", " ").title()


def plano_e_login_do_initialize(corpo: dict) -> tuple:
    """`(plano, logado)` da resposta do `initialize` do Claude Code, sem devolver nada da conta.

    Os dados da pessoa vêm em `account` (`subscriptionType` como "Claude Pro", `apiProvider`, `organization` e o
    e-mail). Daqui sai só o rótulo do plano e se há alguém logado: o resto nunca é guardado nem repassado."""
    if not isinstance(corpo, dict):
        return "", False
    conta = corpo.get("account") if isinstance(corpo.get("account"), dict) else {}
    plano = rotulo_plano_claude(str(conta.get("subscriptionType") or corpo.get("subscriptionType") or corpo.get("planType") or ""))
    logado = bool(
        conta.get("email") or conta.get("subscriptionType") or conta.get("organization") or conta.get("apiKeySource")
        or plano or corpo.get("loggedIn") or corpo.get("apiKeySource")
    )
    return plano, logado


def modo_de_permissao_do_initialize(corpo: dict) -> str:
    """O modo de permissão em vigor: `current_permission_mode` no `initialize` (`permissionMode` no `system/init`)."""
    if not isinstance(corpo, dict):
        return ""
    bruto = corpo.get("current_permission_mode") or corpo.get("permissionMode") or corpo.get("permission_mode") or ""
    return str(bruto).strip().lower()


def _nome_janela(rate_limit_type: str, window_mins: Optional[int]) -> str:
    t = (rate_limit_type or "").strip().lower().replace("-", "_")
    mapa = {
        "five_hour": "Janela de 5 horas",
        "seven_day": "Semana",
        "semana": "Semana",
    }
    if t in mapa:
        return mapa[t]
    if window_mins == 300:
        return "Janela de 5 horas"
    if window_mins == 10080:
        return "Semana"
    if window_mins:
        return f"Janela de {window_mins} minutos"
    return "Limite"


def _pct_de(info: dict) -> Optional[float]:
    for chave in ("utilization", "usedPercent", "used_percent"):
        val = info.get(chave)
        if val is None:
            continue
        try:
            n = float(val)
            if 0 <= n <= 1:
                return round(n * 100, 2)
            return round(n, 2)
        except (TypeError, ValueError):
            pass
    return None


def normalizar_limites_claude(evento: dict) -> list:
    """Extrai uma lista de limites a partir de um `rate_limit_event`."""
    info = evento.get("rate_limit_info") if isinstance(evento, dict) else None
    if not isinstance(info, dict):
        info = evento if isinstance(evento, dict) else {}
    saida = []
    entradas = info.get("limits") or info.get("buckets")
    if isinstance(entradas, list) and entradas:
        for i, bloco in enumerate(entradas):
            if not isinstance(bloco, dict):
                continue
            rid = str(bloco.get("rateLimitType") or bloco.get("id") or f"janela_{i + 1}")
            mins = bloco.get("windowDurationMins") or bloco.get("window_min")
            try:
                mins = int(mins) if mins is not None else None
            except (TypeError, ValueError):
                mins = None
            reinicia = bloco.get("resetsAt") or bloco.get("resets_at")
            try:
                reinicia = int(reinicia) if reinicia is not None else None
            except (TypeError, ValueError):
                reinicia = None
            saida.append(
                {
                    "id": rid.replace(" ", "_"),
                    "nome": _nome_janela(rid, mins),
                    "usado_pct": _pct_de(bloco),
                    "reinicia_em": reinicia,
                    "janela_min": mins,
                }
            )
        return saida
    rtipo = info.get("rateLimitType") or info.get("type") or "primaria"
    mins = info.get("windowDurationMins")
    try:
        mins = int(mins) if mins is not None else None
    except (TypeError, ValueError):
        mins = None
    reinicia = info.get("resetsAt")
    try:
        reinicia = int(reinicia) if reinicia is not None else None
    except (TypeError, ValueError):
        reinicia = None
    saida.append(
        {
            "id": "primaria",
            "nome": _nome_janela(str(rtipo), mins),
            "usado_pct": _pct_de(info),
            "reinicia_em": reinicia,
            "janela_min": mins,
        }
    )
    return saida


def normalizar_snapshot_limites_claude(evento: dict) -> dict:
    plano = ""
    info = evento.get("rate_limit_info") if isinstance(evento, dict) else {}
    if isinstance(info, dict):
        plano = rotulo_plano_claude(str(info.get("subscriptionType") or info.get("planType") or ""))
    return {
        "limites": normalizar_limites_claude(evento),
        "plano": plano,
        "creditos": None,
        "atualizado": int(time.time()),
    }


def ler_conta_claude(programa: list, ambiente: Optional[dict], timeout: float = 10.0) -> dict:
    """Sobe um processo curto, faz `initialize` e lê só plano/logado. Nunca levanta."""
    base = {
        "provedor": "cli-claude",
        "logado": False,
        "conta": "",
        "plano": "",
        "limites": [],
        "creditos": None,
        "atualizado": int(time.time()),
        "origem": "último pedido",
        "erro": "",
    }
    params = sessao.ParametrosSessao(
        provedor="cli-claude",
        nome="Claude Code",
        formato="claude-controle",
        programa=list(programa),
        ambiente=dict(ambiente) if ambiente else None,
        enxuto=True,
        somente_texto=True,
        acesso="leitura",
        timeout_inatividade=timeout,
        timeout_total=timeout + 5,
    )
    proc = None
    try:
        from . import claude

        argv = claude.argv_conta_enxuto(programa)
        proc = processo.ProcessoLinhas(params, argv)
        proc.abrir()
        if proc._proc and proc._proc.poll() is not None:
            proc._levantar_morte()
        plano, logado = claude.ler_plano_initialize(proc, timeout=timeout)
        base["logado"] = logado
        base["plano"] = plano
        if not logado and not plano:
            base["erro"] = "Não foi possível confirmar o login no Claude Code."
    except sessao.ProtocoloIndisponivel as e:
        base["erro"] = rede.redigir(str(e))[:200]
    except erros.ErroProvedor as e:
        base["erro"] = rede.redigir(str(e))[:200]
    except Exception:
        base["erro"] = "Não foi possível ler a conta do Claude Code."
    finally:
        if proc:
            proc.fechar()
    return base