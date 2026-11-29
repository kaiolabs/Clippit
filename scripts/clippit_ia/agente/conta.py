"""Leitura da conta e limites do Codex (`account/read`, `account/rateLimits/read`)."""

from __future__ import annotations

import time
from typing import Optional

from .. import erros, rede
from . import processo, sessao


def _par_de_tokens(parte: dict) -> tuple:
    ent = parte.get("inputTokens") or parte.get("prompt_tokens") or 0
    sai = parte.get("outputTokens") or parte.get("completion_tokens") or 0
    return int(ent or 0), int(sai or 0)


def uso_do_turno(bruto: dict, base: Optional[tuple] = None) -> tuple:
    """Os tokens gastos NESTE turno, a partir de um `thread/tokenUsage/updated`.

    A notificação traz `total` (a conversa inteira até aqui) e `last` (a última chamada ao modelo). Numa conversa
    que continua (sessão quente, retomada) usar o `total` contaria de novo o que os turnos anteriores já gastaram.
    O uso do turno é o total de agora menos o total de antes da primeira chamada do turno (`total - last` da
    primeira notificação, guardado em `base`). Devolve `(uso, base)`: passe a `base` de volta nas notificações
    seguintes do mesmo turno (comece cada turno com `None`)."""
    total = bruto.get("total") if isinstance(bruto.get("total"), dict) else None
    ultimo = bruto.get("last") if isinstance(bruto.get("last"), dict) else None
    if total is None:
        ent, sai = _par_de_tokens(ultimo if ultimo is not None else bruto)
        return {"tokens_entrada": ent, "tokens_saida": sai}, base
    ent, sai = _par_de_tokens(total)
    if base is None:
        if ultimo is None:
            base = (0, 0)  # sem o `last` não há como separar o turno: vale o total
        else:
            le, ls = _par_de_tokens(ultimo)
            base = (max(0, ent - le), max(0, sai - ls))
    return {"tokens_entrada": max(0, ent - base[0]), "tokens_saida": max(0, sai - base[1])}, base


def mascarar_email(email: str) -> str:
    email = (email or "").strip()
    if not email or "@" not in email:
        return ""
    local, dominio = email.rsplit("@", 1)
    if not local:
        return ""
    if len(local) == 1:
        return f"{local[0]}***@{dominio}"
    return f"{local[0]}***@{dominio}"


def rotulo_plano(plan_type: str) -> str:
    t = (plan_type or "").strip().lower()
    if not t:
        return ""
    mapa = {
        "plus": "Plus",
        "pro": "Pro",
        "team": "Team",
        "enterprise": "Enterprise",
        "free": "Gratuito",
        "go": "Go",
    }
    if t in mapa:
        return mapa[t]
    return t.replace("_", " ").title()


def _rotulo_janela(minutos: Optional[int]) -> str:
    if minutos is None:
        return "Limite"
    if minutos == 300:
        return "Janela de 5 horas"
    if minutos == 10080:
        return "Semana"
    if minutos < 120:
        return f"Janela de {minutos} minutos"
    horas = minutos / 60
    if horas < 48:
        h = int(horas) if horas == int(horas) else round(horas, 1)
        return f"Janela de {h} horas"
    dias = minutos / 1440
    d = int(dias) if dias == int(dias) else round(dias, 1)
    return f"Janela de {d} dias"


def _janela_para_dict(chave: str, nome: str, janela: Optional[dict]) -> Optional[dict]:
    if not isinstance(janela, dict):
        return None
    pct = janela.get("usedPercent")
    if pct is not None:
        try:
            pct = float(pct)
        except (TypeError, ValueError):
            pct = None
    reinicia = janela.get("resetsAt")
    if reinicia is not None:
        try:
            reinicia = int(reinicia)
        except (TypeError, ValueError):
            reinicia = None
    mins = janela.get("windowDurationMins")
    if mins is not None:
        try:
            mins = int(mins)
        except (TypeError, ValueError):
            mins = None
    return {
        "id": chave,
        "nome": nome,
        "usado_pct": pct,
        "reinicia_em": reinicia,
        "janela_min": mins,
    }


def normalizar_limites(rate_limits: dict) -> list:
    if not isinstance(rate_limits, dict):
        return []
    saida = []
    prim = _janela_para_dict(
        "primaria",
        _rotulo_janela((rate_limits.get("primary") or {}).get("windowDurationMins")),
        rate_limits.get("primary"),
    )
    if prim:
        saida.append(prim)
    sec = _janela_para_dict(
        "secundaria",
        _rotulo_janela((rate_limits.get("secondary") or {}).get("windowDurationMins")),
        rate_limits.get("secondary"),
    )
    if sec:
        saida.append(sec)
    return saida


def _creditos_de(rate_limits: dict) -> Optional[dict]:
    cred = rate_limits.get("credits")
    if not isinstance(cred, dict):
        return None
    saldo = cred.get("balance")
    if saldo is not None:
        saldo = str(saldo)
    return {
        "saldo": saldo if saldo is not None else "",
        "ilimitado": bool(cred.get("unlimited")),
    }


def normalizar_snapshot_rate_limits(rate_limits: dict) -> dict:
    """Formato interno para `Resultado.limites` e cache."""
    return {
        "limites": normalizar_limites(rate_limits),
        "plano": rotulo_plano(rate_limits.get("planType") or ""),
        "creditos": _creditos_de(rate_limits),
        "atualizado": int(time.time()),
    }


def ler_conta_codex(programa: list, ambiente: Optional[dict], timeout: float = 10.0,
                    *, com_limites: bool = True) -> dict:
    """Sobe um app-server curto, lê conta e limites, e fecha. Sempre pode devolver `erro`."""
    base = {
        "provedor": "cli-codex",
        "logado": False,
        "conta": "",
        "plano": "",
        "limites": [],
        "creditos": None,
        "atualizado": int(time.time()),
        "origem": "ao vivo",
        "erro": "",
    }
    params = sessao.ParametrosSessao(
        provedor="cli-codex",
        nome="Codex",
        formato="codex-app-server",
        programa=list(programa),
        ambiente=dict(ambiente) if ambiente else None,
        enxuto=True,
        timeout_inatividade=timeout,
        timeout_total=timeout + 5,
    )
    proc = None
    try:
        from . import codex

        proc = processo.ProcessoLinhas(params, list(programa) + ["app-server"])
        proc.abrir()
        codex.handshake_codex(proc)
        conta_resp = proc.pedir("account/read", {}, timeout=timeout)
        limits_resp = {}
        if com_limites:
            limits_resp = proc.pedir("account/rateLimits/read", {}, timeout=timeout)
        acc = conta_resp.get("account") if isinstance(conta_resp.get("account"), dict) else conta_resp
        if isinstance(acc, dict):
            if acc.get("type") == "chatgpt" or acc.get("email"):
                base["logado"] = True
                base["conta"] = mascarar_email(str(acc.get("email") or ""))
                base["plano"] = rotulo_plano(str(acc.get("planType") or ""))
            elif acc.get("type") == "apiKey":
                base["logado"] = True
        rl = limits_resp.get("rateLimits") if isinstance(limits_resp, dict) else limits_resp
        if isinstance(rl, dict):
            base["limites"] = normalizar_limites(rl)
            if not base["plano"] and rl.get("planType"):
                base["plano"] = rotulo_plano(str(rl.get("planType")))
            base["creditos"] = _creditos_de(rl)
    except sessao.ProtocoloIndisponivel as e:
        base["erro"] = rede.redigir(str(e))[:200]
    except erros.ErroProvedor as e:
        base["erro"] = rede.redigir(str(e))[:200]
    except Exception:
        base["erro"] = "Não foi possível ler a conta do Codex."
    finally:
        if proc:
            proc.fechar()
    return base