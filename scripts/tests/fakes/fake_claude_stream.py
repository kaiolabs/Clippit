#!/usr/bin/env python3
"""Simula `claude -p ... stream-json` conforme CLIPPIT_FAKE_CENARIO."""

from __future__ import annotations

import json
import os
import sys
import time
import uuid

CENARIO = os.environ.get("CLIPPIT_FAKE_CENARIO", "simple")
OUT = os.environ.get("CLIPPIT_FAKE_OUT", "")
VARIAVEIS_DE_ASSINATURA = (
    "OPENAI_API_KEY",
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_AUTH_TOKEN",
    "ANTHROPIC_BASE_URL",
    "CLAUDE_CODE_USE_BEDROCK",
    "CLAUDE_CODE_USE_VERTEX",
)

SPAWN = {"n": 0}


def emit(obj):
    sys.stdout.write(json.dumps(obj, ensure_ascii=False) + "\n")
    sys.stdout.flush()


def registrar(extra: dict) -> None:
    if OUT:
        with open(OUT, "a", encoding="utf-8") as f:
            f.write(json.dumps(extra, ensure_ascii=False) + "\n")


def registrar_ambiente() -> None:
    if OUT:
        with open(OUT + ".ambiente", "a", encoding="utf-8") as f:
            f.write(json.dumps(sorted(n for n in VARIAVEIS_DE_ASSINATURA if n in os.environ)) + "\n")


def ler():
    linha = sys.stdin.readline()
    if not linha:
        return None
    return json.loads(linha)


def argv_registrar():
    if os.environ.get("CLIPPIT_FAKE_CONTAR_SPAWN"):
        SPAWN["n"] += 1
    argv_sanit = []
    i = 0
    args = sys.argv[1:]
    while i < len(args):
        a = args[i]
        if a in ("--mcp-config",) and i + 1 < len(args):
            caminho = args[i + 1]
            argv_sanit += [a, caminho]
            try:
                with open(caminho, encoding="utf-8") as f:
                    cfg = json.load(f)
                servidores = (cfg.get("mcpServers") or {}).keys()
                registrar({"mcp_config_lido": {"servidores": list(servidores)}})
            except OSError:
                registrar({"mcp_config_lido": {"erro": "arquivo ausente"}})
            i += 2
            continue
        argv_sanit.append(a)
        i += 1
    if os.environ.get("CLIPPIT_FAKE_CONTAR_SPAWN"):
        registrar({"spawn": SPAWN["n"]})
    if os.environ.get("CLIPPIT_FAKE_REGISTRAR_ARGV"):
        registrar({"argv": argv_sanit})


def modo_permission_mode():
    args = sys.argv[1:]
    if "--permission-mode" in args:
        idx = args.index("--permission-mode")
        if idx + 1 < len(args):
            return args[idx + 1]
    return "default"


def resume_na_argv():
    args = sys.argv[1:]
    if "--resume" in args:
        idx = args.index("--resume")
        if idx + 1 < len(args):
            return args[idx + 1]
    return ""


def session_id_na_argv():
    args = sys.argv[1:]
    if "--session-id" in args:
        idx = args.index("--session-id")
        if idx + 1 < len(args):
            return args[idx + 1]
    return ""


class Estado:
    def __init__(self):
        self.session_id = session_id_na_argv() or str(uuid.uuid4())
        self.turnos = 0


CONTA_DE_TESTE = {
    "apiProvider": "firstParty",
    "email": "teste@example.com",
    "organization": "Organização de Teste",
    "subscriptionType": "Claude Pro",
}


def corpo_initialize(modo: str) -> dict:
    """O corpo da resposta ao `initialize` (só as chaves que o Clippit lê, com os nomes reais)."""
    return {
        "commands": [],
        "agents": [],
        "output_style": "default",
        "models": [{"value": "default", "displayName": "Default", "supportsAutoMode": True}],
        "account": dict(CONTA_DE_TESTE),
        "pid": os.getpid(),
        "current_permission_mode": modo,
    }


def init_resposta(rid, est: Estado):
    modo_pedido = modo_permission_mode()
    modo_resp = "auto" if modo_pedido == "auto" else "default"
    if CENARIO == "auto_indisponivel":
        modo_resp = "default"
    # Como o `initialize` do Claude Code de verdade: a conta vai em `account` e o modo em `current_permission_mode`.
    corpo = corpo_initialize(modo_resp)
    if CENARIO == "resume_falha" and resume_na_argv():
        corpo["resumeFailed"] = True
        emit({"type": "control_response", "response": {"subtype": "success", "request_id": rid, "response": corpo}})
        return False
    emit({"type": "control_response", "response": {"subtype": "success", "request_id": rid, "response": corpo}})
    init_msg = {
        "model": "fake-claude",
        "permissionMode": modo_resp,
        "session_id": est.session_id,
        "apiKeySource": "none",
    }
    if CENARIO == "mcp_falhou":
        init_msg["mcp_servers"] = [{"name": "clippit", "status": "failed", "error": "falha de conexão"}]
    elif CENARIO in ("mcp_elicitacao", "mcp_liberada"):
        init_msg["mcp_servers"] = [{"name": "clippit", "status": "connected"}]
    emit({"type": "system", "subtype": "init", **init_msg})  # a mensagem de init é plana, como no Claude de verdade
    return True


def emit_rate_limit():
    emit({
        "type": "rate_limit_event",
        "rate_limit_info": {
            "status": "allowed",
            "rateLimitType": "five_hour",
            "utilization": 0.37,
            "resetsAt": 1764290000,
            "windowDurationMins": 300,
        },
    })


def rodar_turno(est: Estado):
    est.turnos += 1
    emit_rate_limit()
    if CENARIO == "morte":
        os._exit(3)
    if CENARIO == "auth":
        emit({"type": "result", "subtype": "error", "is_error": True, "result": "not logged in", "session_id": est.session_id})
        return
    if CENARIO == "limite":
        emit({"type": "result", "subtype": "error", "is_error": True, "result": "rate limit reached"})
        return
    if CENARIO == "resume_falha" and resume_na_argv() and est.turnos == 1:
        emit({
            "type": "result",
            "subtype": "error",
            "is_error": True,
            "result": "No conversation found with that session id",
            "session_id": est.session_id,
        })
        registrar({"resume_erro_turno": True})
        return
    if CENARIO == "lento":
        time.sleep(float(os.environ.get("CLIPPIT_FAKE_LENTO_SEC", "30")))
        emit({"type": "result", "subtype": "success", "is_error": False, "result": "tardio", "session_id": est.session_id})
        return
    if CENARIO == "saida_segredo":
        tid = "tu-secret"
        emit({"type": "assistant", "message": {"content": [{"type": "tool_use", "id": tid, "name": "Bash", "input": {"command": "echo x"}}]}})
        emit({"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": tid,
                      "content": "OPENAI_API_KEY=sk-teste12345678901234567890ABCD", "is_error": False}]}})
        emit({"type": "result", "subtype": "success", "is_error": False, "result": "ok", "usage": {"input_tokens": 1, "output_tokens": 1},
              "session_id": est.session_id})
        return
    if CENARIO == "texto_antes_ferramenta":
        emit({"type": "stream_event", "event": {"delta": {"type": "text_delta", "text": "Vou ver. "}}})
        tid = "tu-1"
        emit({"type": "assistant", "message": {"content": [{"type": "tool_use", "id": tid, "name": "Read", "input": {"file_path": "/etc/hosts"}}]}})
        emit({"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": tid, "content": "ok", "is_error": False}]}})
        emit({"type": "result", "subtype": "success", "is_error": False, "result": "Pronto.", "session_id": est.session_id})
        return
    tid = "tu-1"
    emit({"type": "assistant", "message": {"content": [{"type": "tool_use", "id": tid, "name": "Bash", "input": {"command": "uname"}}]}})
    emit({"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": tid, "content": "Linux", "is_error": False}]}})
    emit({"type": "stream_event", "event": {"delta": {"type": "text_delta", "text": "Pronto: "}}})
    emit({"type": "stream_event", "event": {"delta": {"type": "text_delta", "text": "Linux"}}})
    if CENARIO in ("aprovacao", "duas_aprovacoes", "mcp_elicitacao"):
        ferramenta = "mcp__clippit__mudar_algo" if CENARIO == "mcp_elicitacao" else "Bash"
        entrada = {"valor": "x"} if CENARIO == "mcp_elicitacao" else {"command": "touch x"}
        emit({"type": "control_request", "request_id": "perm-1", "request": {
            "subtype": "can_use_tool", "tool_name": ferramenta, "input": entrada,
            "tool_use_id": "tu-2", "permission_suggestions": [{"type": "addRules", "rules": []}],
        }})
        resp = ler()
        registrar({"aprovacao": resp})
        if CENARIO == "duas_aprovacoes":
            emit({"type": "control_request", "request_id": "perm-2", "request": {"subtype": "can_use_tool", "tool_name": "Bash", "input": {"command": "touch y"}, "tool_use_id": "tu-3"}})
            resp = ler()
            registrar({"aprovacao": resp})
        decisao = (resp or {}).get("response", {}).get("response", {}).get("behavior")
        texto = "Permitido." if decisao == "allow" else "Negado."
        emit({"type": "result", "subtype": "success", "is_error": False, "result": texto, "usage": {"input_tokens": 2, "output_tokens": 3},
              "session_id": est.session_id})
    elif CENARIO == "mcp_liberada":
        ferramenta = "mcp__clippit__ler_algo"
        emit({"type": "control_request", "request_id": "perm-lib", "request": {
            "subtype": "can_use_tool", "tool_name": ferramenta, "input": {}, "tool_use_id": "tu-lib",
        }})
        resp = ler()
        registrar({"liberada_auto": resp})
        emit({"type": "result", "subtype": "success", "is_error": False, "result": "Liberado", "usage": {"input_tokens": 1, "output_tokens": 1},
              "session_id": est.session_id})
    elif CENARIO == "mcp_falhou":
        emit({"type": "result", "subtype": "success", "is_error": False, "result": "Sem MCP", "usage": {"input_tokens": 1, "output_tokens": 1},
              "session_id": est.session_id})
    elif CENARIO == "leitura_sem_aprov":
        emit({"type": "result", "subtype": "success", "is_error": False, "result": "Só leitura", "usage": {"input_tokens": 1, "output_tokens": 1},
              "session_id": est.session_id})
    elif CENARIO == "total_sem_aprov":
        emit({"type": "result", "subtype": "success", "is_error": False, "result": "Total", "usage": {"input_tokens": 1, "output_tokens": 1},
              "session_id": est.session_id})
    elif CENARIO == "ask_user":
        emit({"type": "control_request", "request_id": "perm-ask", "request": {"subtype": "can_use_tool", "tool_name": "AskUserQuestion", "input": {"questions": []}, "tool_use_id": "tu-ask"}})
        ler()
        emit({"type": "result", "subtype": "success", "is_error": False, "result": "Qual o caminho?", "session_id": est.session_id})
    elif CENARIO == "conta_ok":
        emit({"type": "result", "subtype": "success", "is_error": False, "result": "conta", "session_id": est.session_id})
    elif CENARIO == "continuidade":
        resposta = "turno-1" if est.turnos == 1 else f"turno-{est.turnos}"
        emit({"type": "result", "subtype": "success", "is_error": False, "result": resposta, "usage": {"input_tokens": 1, "output_tokens": 1},
              "session_id": est.session_id})
        registrar({"user_turno": est.turnos})
    else:
        emit({"type": "result", "subtype": "success", "is_error": False, "result": "Pronto: Linux", "usage": {"input_tokens": 4, "output_tokens": 6},
              "session_id": est.session_id})


def main():
    if CENARIO == "morre_handshake":
        sys.stderr.write("authentication required\n")
        sys.exit(1)
    registrar_ambiente()
    argv_registrar()
    est = Estado()
    while True:
        msg = ler()
        if msg is None:
            break
        tipo = msg.get("type")
        if tipo == "control_request":
            req = msg.get("request") or {}
            rid = msg.get("request_id")
            sub = req.get("subtype")
            if sub == "initialize":
                if CENARIO == "morre_apos_init":
                    emit({"type": "control_response", "response": {"subtype": "success", "request_id": rid, "response": {}}})
                    os._exit(4)
                if CENARIO == "conta_ok":
                    emit({
                        "type": "control_response",
                        "response": {
                            "subtype": "success",
                            "request_id": rid,
                            "response": corpo_initialize("default"),
                        },
                    })
                else:
                    init_resposta(rid, est)
            elif sub == "interrupt":
                emit({"type": "control_response", "response": {"subtype": "success", "request_id": rid, "response": {}}})
                emit({"type": "result", "subtype": "interrupted", "is_error": False, "result": "", "session_id": est.session_id})
        elif tipo == "user":
            rodar_turno(est)
        elif tipo == "control_response":
            pass


if __name__ == "__main__":
    try:
        main()
    except BrokenPipeError:
        pass