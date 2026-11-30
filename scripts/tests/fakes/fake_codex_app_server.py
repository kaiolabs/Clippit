#!/usr/bin/env python3
"""Simula `codex app-server` conforme o cenário em CLIPPIT_FAKE_CENARIO."""

from __future__ import annotations

import json
import os
import sys
import time
import uuid

CENARIO = os.environ.get("CLIPPIT_FAKE_CENARIO", "simple")
OUT = os.environ.get("CLIPPIT_FAKE_OUT", "")
RESPOSTA = os.environ.get("CLIPPIT_FAKE_RESPOSTA", "Olá, mundo!")
ATRASO = float(os.environ.get("CLIPPIT_FAKE_ATRASO", "0"))  # espera antes de começar a responder
VARIAVEIS_DE_ASSINATURA = (
    "OPENAI_API_KEY",
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_AUTH_TOKEN",
    "ANTHROPIC_BASE_URL",
    "CLAUDE_CODE_USE_BEDROCK",
    "CLAUDE_CODE_USE_VERTEX",
)

SPAWN_CONTADO = {"n": 0}


def emit(obj):
    sys.stdout.write(json.dumps(obj, ensure_ascii=False) + "\n")
    sys.stdout.flush()


def registrar(extra: dict) -> None:
    if OUT:
        with open(OUT, "a", encoding="utf-8") as f:
            f.write(json.dumps(extra, ensure_ascii=False) + "\n")


def registrar_ambiente() -> None:
    """Num arquivo à parte (`<saída>.ambiente`): quem lê a primeira linha de `registrar` não muda."""
    if OUT:
        with open(OUT + ".ambiente", "a", encoding="utf-8") as f:
            f.write(json.dumps(sorted(n for n in VARIAVEIS_DE_ASSINATURA if n in os.environ)) + "\n")


def ler():
    linha = sys.stdin.readline()
    if not linha:
        return None
    return json.loads(linha)


class Estado:
    def __init__(self):
        self.thread_id = str(uuid.uuid4())
        self.turn_id = str(uuid.uuid4())
        self.aguardando_aprovacao = False
        self.aprovacoes_dadas = 0
        self.aguardando_user_input = False
        self.user_input_id = None
        self.aguardando_tool_call = False
        self.turnos_na_thread = 0
        self.uso_total = [0, 0]  # a conversa inteira (entrada, saída): cresce a cada turno, como no Codex de verdade


def emitir_uso(est: Estado) -> None:
    """Cada turno tem duas chamadas ao modelo (6+2 e 4+3 tokens = 10 de entrada e 5 de saída no turno). O `total` é
    da CONVERSA (soma os turnos anteriores), o `last` é só da chamada: quem conta o uso tem de usar a diferença."""
    for entrada, saida in ((6, 2), (4, 3)):
        est.uso_total[0] += entrada
        est.uso_total[1] += saida
        emit({"method": "thread/tokenUsage/updated", "params": {"threadId": est.thread_id, "turnId": est.turn_id,
                                                                  "tokenUsage": {
            "last": {"inputTokens": entrada, "outputTokens": saida, "cachedInputTokens": 0,
                     "reasoningOutputTokens": 0, "totalTokens": entrada + saida},
            "total": {"inputTokens": est.uso_total[0], "outputTokens": est.uso_total[1], "cachedInputTokens": 0,
                      "reasoningOutputTokens": 0, "totalTokens": sum(est.uso_total)}}}})


def _resultado_thread(prm, est: Estado) -> dict:
    ap = prm.get("approvalPolicy")
    sb = prm.get("sandbox")
    rev = prm.get("approvalsReviewer", "user")
    if CENARIO == "auto_indisponivel":
        rev = "user"  # um Codex que não conhece a revisão automática: devolve o revisor de sempre
    if CENARIO == "politica_mentirosa":
        return {"thread": {"id": est.thread_id}, "approvalPolicy": "never", "sandbox": {"type": "dangerFullAccess"}}
    tipo = "readOnly" if sb == "read-only" else ("dangerFullAccess" if sb == "danger-full-access" else ("workspaceWrite" if sb == "workspace-write" else sb))
    return {
        "thread": {"id": est.thread_id, "model": "fake-model"},
        "approvalPolicy": ap,
        "sandbox": {"type": tipo},
        "approvalsReviewer": rev,
        "model": "fake-model",
    }


def rodar_turno(est: Estado, prm):
    est.turnos_na_thread += 1
    # Como o Codex de verdade: o id do turno vem dentro de `turn`, não solto em `turnId`.
    emit({"method": "turn/started", "params": {"threadId": est.thread_id,
                                                "turn": {"id": est.turn_id, "status": "inProgress"}}})
    if ATRASO:
        time.sleep(ATRASO)

    if CENARIO == "morte":
        os._exit(1)
    if CENARIO == "lento":
        time.sleep(float(os.environ.get("CLIPPIT_FAKE_LENTO_SEC", "30")))
        emit({"method": "turn/completed", "params": {"threadId": est.thread_id, "turn": {"id": est.turn_id, "status": "completed"}}})
        return

    if CENARIO == "auth":
        emit({"method": "error", "params": {"error": {"message": "not logged in"}, "willRetry": False}})
        emit({"method": "turn/completed", "params": {"threadId": est.thread_id, "turn": {"id": est.turn_id, "status": "failed", "error": {"message": "not logged in"}}}})
        return

    if CENARIO == "turno_falhou":  # o turno acaba com erro, sem aviso `error` antes
        emit({"method": "turn/completed", "params": {"threadId": est.thread_id, "turn": {
            "id": est.turn_id, "status": "failed", "error": {"message": "falha interna do servidor"}}}})
        return

    if CENARIO == "mcp_falhou":
        emit({"method": "mcpServer/startupStatus/updated", "params": {"name": "clippit", "status": "failed", "error": "não achou o comando"}})
        emit({"method": "turn/completed", "params": {"threadId": est.thread_id, "turn": {"id": est.turn_id, "status": "completed"}}})
        return

    if CENARIO == "mcp_elicitacao_aprovacao":
        est.aguardando_aprovacao = True
        emit({"id": 71, "method": "mcpServer/elicitation/request", "params": {
            "threadId": est.thread_id, "turnId": est.turn_id, "serverName": "clippit", "mode": "form",
            "_meta": {
                "codex_approval_kind": "mcp_tool_call",
                "persist": ["session", "always"],
                "tool_name": "mudar_algo",
                "tool_description": "Muda um valor no computador.",
                "tool_params": {"valor": "x"},
                "tool_params_display": [{"name": "valor", "value": "x", "display_name": "valor"}],
            },
            "message": "Allow?",
            "requestedSchema": {"type": "object", "properties": {}},
        }})
        return

    if CENARIO == "mcp_liberada":
        est.aguardando_aprovacao = True
        emit({"id": 72, "method": "mcpServer/elicitation/request", "params": {
            "threadId": est.thread_id,
            "serverName": "clippit",
            "_meta": {"tool_name": "ler_algo", "persist": ["session"]},
            "requestedSchema": {"type": "object", "properties": {}},
        }})
        return

    if CENARIO == "mcp_formulario":
        est.aguardando_aprovacao = True
        emit({"id": 73, "method": "mcpServer/elicitation/request", "params": {
            "serverName": "outro",
            "requestedSchema": {"type": "object", "properties": {"campo": {"type": "string"}}},
        }})
        return

    if CENARIO == "conta_ok":
        mid = "msg-conta"
        emit({"method": "item/started", "params": {"threadId": est.thread_id, "item": {"id": mid, "type": "agentMessage", "phase": "final_answer"}}})
        emit({"method": "item/completed", "params": {"threadId": est.thread_id, "item": {"id": mid, "type": "agentMessage", "text": "ok", "phase": "final_answer"}}})
        emit({"method": "account/rateLimits/updated", "params": {"rateLimits": {
            "planType": "plus",
            "primary": {"usedPercent": 40, "windowDurationMins": 300, "resetsAt": 2000000000},
            "secondary": {"usedPercent": 10, "windowDurationMins": 10080, "resetsAt": 2000100000},
            "credits": {"balance": "12.50", "unlimited": False, "hasCredits": True},
        }}})
        emit({"method": "turn/completed", "params": {"threadId": est.thread_id, "turn": {"id": est.turn_id, "status": "completed"}}})
        return

    if CENARIO == "duas_fases":
        mid_c, mid_f = "msg-c", "msg-f"
        emit({"method": "item/started", "params": {"threadId": est.thread_id, "item": {"id": mid_c, "type": "agentMessage", "phase": "commentary"}}})
        emit({"method": "item/agentMessage/delta", "params": {"threadId": est.thread_id, "turnId": est.turn_id, "itemId": mid_c, "delta": "Vou verificar. "}})
        emit({"method": "item/completed", "params": {"threadId": est.thread_id, "item": {"id": mid_c, "type": "agentMessage", "phase": "commentary", "text": "Vou verificar. "}}})
        ic = "cmd-1"
        emit({"method": "item/started", "params": {"threadId": est.thread_id, "item": {"id": ic, "type": "commandExecution", "command": "ps aux"}}})
        emit({"method": "item/completed", "params": {"threadId": est.thread_id, "item": {"id": ic, "type": "commandExecution", "status": "completed", "exitCode": 0, "aggregatedOutput": "ok"}}})
        emit({"method": "item/started", "params": {"threadId": est.thread_id, "item": {"id": mid_f, "type": "agentMessage", "phase": "final_answer"}}})
        emit({"method": "item/agentMessage/delta", "params": {"threadId": est.thread_id, "turnId": est.turn_id, "itemId": mid_f, "delta": "Aqui está o resultado."}})
        emit({"method": "item/completed", "params": {"threadId": est.thread_id, "item": {"id": mid_f, "type": "agentMessage", "phase": "final_answer", "text": "Aqui está o resultado."}}})
        emit({"method": "turn/completed", "params": {"threadId": est.thread_id, "turn": {"id": est.turn_id, "status": "completed"}}})
        return

    if CENARIO == "saida_segredo":
        ic = "cmd-secret"
        emit({"method": "item/started", "params": {"threadId": est.thread_id, "item": {"id": ic, "type": "commandExecution", "command": "env"}}})
        emit({"method": "item/completed", "params": {"threadId": est.thread_id, "item": {"id": ic, "type": "commandExecution", "status": "completed", "exitCode": 0,
              "aggregatedOutput": "OPENAI_API_KEY=sk-teste12345678901234567890ABCD\n"}}})
        emit({"method": "turn/completed", "params": {"threadId": est.thread_id, "turn": {"id": est.turn_id, "status": "completed"}}})
        return

    if CENARIO == "tool_call":
        est.aguardando_tool_call = True
        emit({"id": 66, "method": "item/tool/call", "params": {"name": "noop", "arguments": {}}})
        return

    if CENARIO == "permissoes_aprovacao":
        est.aguardando_aprovacao = True
        emit({"id": 44, "method": "item/permissions/requestApproval", "params": {
            "itemId": "perm-1",
            "threadId": est.thread_id,
            "turnId": est.turn_id,
            "cwd": "/tmp",
            "startedAtMs": 1,
            "permissions": {"network": {"enabled": True}},
            "reason": "precisa acessar a internet",
        }})
        return

    if CENARIO == "command_declined":
        ic = "cmd-d"
        emit({"method": "item/started", "params": {"threadId": est.thread_id, "item": {"id": ic, "type": "commandExecution", "command": "rm -rf"}}})
        emit({"method": "item/completed", "params": {"threadId": est.thread_id, "item": {"id": ic, "type": "commandExecution", "status": "declined", "exitCode": None, "aggregatedOutput": "secret"}}})
        emit({"method": "turn/completed", "params": {"threadId": est.thread_id, "turn": {"id": est.turn_id, "status": "completed"}}})
        return

    if CENARIO == "saida_enorme":
        ic = "cmd-h"
        emit({"method": "item/started", "params": {"threadId": est.thread_id, "item": {"id": ic, "type": "commandExecution", "command": "cat big"}}})
        emit({"method": "item/completed", "params": {"threadId": est.thread_id, "item": {"id": ic, "type": "commandExecution", "status": "completed", "exitCode": 0, "aggregatedOutput": "x" * 50000}}})
        emit({"method": "turn/completed", "params": {"threadId": est.thread_id, "turn": {"id": est.turn_id, "status": "completed"}}})
        return

    if CENARIO == "imagem":
        # Como o Codex de verdade: o `completed` traz o PNG inteiro em base64 no `result` (aqui, 5 MiB numa linha só)
        # e o `started` ainda não conhece o prompt revisado. Depois segue a resposta final comum (RESPOSTA).
        gid = "exec-imagem-1"
        base_item = {"id": gid, "type": "imageGeneration", "transparentBackground": None, "failure": None}
        emit({"method": "item/started", "params": {"threadId": est.thread_id, "item": {
            **base_item, "status": "in_progress", "revisedPrompt": None, "result": ""}}})
        emit({"method": "item/completed", "params": {"threadId": est.thread_id, "item": {
            **base_item, "status": "completed", "revisedPrompt": "Uma praia ao entardecer",
            "result": "A" * (5 * 1024 * 1024), "savedPath": os.environ.get("CLIPPIT_FAKE_IMAGEM", "")}}})

    if CENARIO == "file_aprovacao":
        fid = "fc-1"
        emit({"method": "item/started", "params": {"threadId": est.thread_id, "item": {"id": fid, "type": "fileChange", "changes": [{"path": "/tmp/a.txt", "kind": "add"}]}}})
        est.aguardando_aprovacao = True
        emit({"id": 55, "method": "item/fileChange/requestApproval", "params": {"itemId": fid, "reason": "criar", "grantRoot": "/tmp"}})
        return

    if CENARIO == "stderr_gigante":
        sys.stderr.write("w" * 350000)
        sys.stderr.flush()

    item_cmd = "item-cmd-1"
    if CENARIO in ("simple", "streaming", "aprovacao_comando", "duas_aprovacoes", "leitura_sem_aprov", "continuidade",
                   "stderr_gigante"):
        emit({"method": "item/started", "params": {"threadId": est.thread_id, "item": {"id": item_cmd, "type": "commandExecution", "command": "echo ola"}}})
        emit({"method": "item/completed", "params": {"threadId": est.thread_id, "item": {"id": item_cmd, "type": "commandExecution", "status": "completed", "exitCode": 0, "aggregatedOutput": "ola\n"}}})

    mid = "msg-1"
    emit({"method": "item/started", "params": {"threadId": est.thread_id, "item": {"id": mid, "type": "agentMessage", "phase": "final_answer"}}})
    corte = len(RESPOSTA) // 2
    emit({"method": "item/agentMessage/delta", "params": {"threadId": est.thread_id, "turnId": est.turn_id, "itemId": mid, "delta": RESPOSTA[:corte]}})
    if CENARIO == "streaming":
        time.sleep(0.08)
    emit({"method": "item/agentMessage/delta", "params": {"threadId": est.thread_id, "turnId": est.turn_id, "itemId": mid, "delta": RESPOSTA[corte:]}})
    emit({"method": "item/completed", "params": {"threadId": est.thread_id, "item": {"id": mid, "type": "agentMessage", "phase": "final_answer", "text": RESPOSTA}}})

    if CENARIO in ("aprovacao_comando", "duas_aprovacoes"):
        est.aguardando_aprovacao = True
        emit({"id": 99, "method": "item/commandExecution/requestApproval",
              "params": {"command": "/usr/bin/zsh -lc 'rm arquivo.txt'", "cwd": "/home/ana", "reason": "limpar"}})
        return
    if CENARIO == "request_user_input":
        est.aguardando_user_input = True
        est.user_input_id = 88
        emit({"id": 88, "method": "item/tool/requestUserInput", "params": {"questions": [{"id": "q1", "question": "Qual pasta?"}]}})
        return
    if CENARIO == "leitura_sem_aprov":
        emit({"method": "turn/completed", "params": {"threadId": est.thread_id, "turn": {"id": est.turn_id, "status": "completed"}}})
        return

    if CENARIO == "aprovacao_apos_completo":
        emitir_uso(est)
        emit({"method": "turn/completed", "params": {"threadId": est.thread_id, "turn": {"id": est.turn_id, "status": "completed"}}})
        est.aguardando_aprovacao = True
        emit({"id": 101, "method": "item/commandExecution/requestApproval",
              "params": {"command": "rm a.txt", "cwd": "/tmp", "reason": "depois do fim"}})
        return

    emitir_uso(est)
    emit({"method": "turn/completed", "params": {"threadId": est.thread_id, "turn": {"id": est.turn_id, "status": "completed"}}})


def main():
    if "app-server" not in sys.argv:
        sys.stderr.write("unrecognized subcommand\n")
        sys.exit(2)
    if CENARIO == "sem_app":
        sys.stderr.write("error: unrecognized subcommand 'app-server'\n")
        sys.exit(1)
    if CENARIO == "morre_handshake":
        sys.stderr.write("Please log in\n")
        sys.exit(1)

    registrar_ambiente()
    SPAWN_CONTADO["n"] += 1
    registrar({"spawn": SPAWN_CONTADO["n"]})

    est = Estado()
    while True:
        msg = ler()
        if msg is None:
            break
        if msg.get("method") == "initialized":
            continue
        if "id" in msg and msg.get("method"):
            mid = msg["method"]
            rid = msg["id"]
            prm = msg.get("params") or {}
            if mid == "initialize":
                if CENARIO == "morre_apos_init":
                    emit({"id": rid, "result": {"userAgent": "fake"}})
                    os._exit(5)
                emit({"id": rid, "result": {"userAgent": "fake", "codexHome": "/tmp"}})
            elif mid == "account/read":
                if CENARIO == "conta_sem_login":
                    emit({"id": rid, "result": {"account": {"type": "unknown"}}})
                elif CENARIO == "conta_erro":
                    emit({"id": rid, "error": {"code": -1, "message": "falhou"}})
                else:
                    emit({"id": rid, "result": {"account": {"type": "chatgpt", "email": "teste@example.com", "planType": "plus"}}})
                registrar({"account_read": True})
            elif mid == "account/rateLimits/read":
                if CENARIO == "conta_erro":
                    emit({"id": rid, "error": {"code": -1, "message": "falhou"}})
                else:
                    emit({"id": rid, "result": {"rateLimits": {
                        "planType": "plus",
                        "primary": {"usedPercent": 25, "windowDurationMins": 300, "resetsAt": 2000000000},
                        "secondary": {"usedPercent": 5, "windowDurationMins": 10080, "resetsAt": 2000100000},
                    }}})
                registrar({"rate_limits_read": True})
            elif mid == "thread/start":
                if prm.get("ephemeral") is False:
                    est.thread_id = str(uuid.uuid4())
                emit({"id": rid, "result": _resultado_thread(prm, est)})
                registrar({"thread_start": prm})
            elif mid == "thread/resume":
                if CENARIO == "resume_falha" or prm.get("threadId") == "id-invalido":
                    emit({"id": rid, "error": {"code": -32000, "message": "thread unknown"}})
                else:
                    est.thread_id = prm.get("threadId") or est.thread_id
                    emit({"id": rid, "result": _resultado_thread(prm, est)})
                registrar({"thread_resume": prm})
            elif mid == "thread/name/set":
                emit({"id": rid, "result": {}})
            elif mid == "turn/start":
                est.turn_id = str(uuid.uuid4())
                emit({"id": rid, "result": {"turnId": est.turn_id}})
                registrar({"turn_start": prm})
                rodar_turno(est, prm)
            elif mid == "turn/interrupt":
                emit({"id": rid, "result": {}})
                emit({"method": "turn/completed", "params": {"threadId": est.thread_id, "turn": {"id": est.turn_id, "status": "interrupted"}}})
            else:
                emit({"id": rid, "result": {}})
        elif "id" in msg and "result" in msg:
            if est.aguardando_user_input and msg.get("id") == est.user_input_id:
                registrar({"user_input": msg.get("result")})
                est.aguardando_user_input = False
                continue
            if est.aguardando_tool_call and msg.get("id") == 66:
                registrar({"tool_call": msg.get("result")})
                est.aguardando_tool_call = False
                emit({"method": "turn/completed", "params": {"threadId": est.thread_id, "turn": {"id": est.turn_id, "status": "completed"}}})
                continue
            if est.aguardando_aprovacao:
                registrar({"aprovacao": msg.get("result"), "aprovacao_id": msg.get("id")})
                if CENARIO == "duas_aprovacoes" and est.aprovacoes_dadas == 0:
                    est.aprovacoes_dadas = 1
                    emit({"id": 100, "method": "item/commandExecution/requestApproval", "params": {"command": "rm outro.txt", "reason": "limpar de novo"}})
                    continue
                est.aguardando_aprovacao = False
                emitir_uso(est)
                emit({"method": "turn/completed", "params": {"threadId": est.thread_id, "turn": {"id": est.turn_id, "status": "completed"}}})


if __name__ == "__main__":
    try:
        main()
    except BrokenPipeError:
        pass