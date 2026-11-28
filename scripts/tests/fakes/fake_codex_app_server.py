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


def emitir_uso(est: Estado) -> None:
    # `last` é só a última chamada ao modelo; `total` é a conversa inteira (é o que se conta).
    emit({"method": "thread/tokenUsage/updated", "params": {"threadId": est.thread_id, "turnId": est.turn_id, "tokenUsage": {
        "last": {"inputTokens": 4, "outputTokens": 2, "cachedInputTokens": 0, "reasoningOutputTokens": 0, "totalTokens": 6},
        "total": {"inputTokens": 10, "outputTokens": 5, "cachedInputTokens": 0, "reasoningOutputTokens": 0, "totalTokens": 15}}}})


def rodar_turno(est: Estado, prm):
    emit({"method": "turn/started", "params": {"threadId": est.thread_id, "turnId": est.turn_id}})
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

    if CENARIO == "file_aprovacao":
        fid = "fc-1"
        emit({"method": "item/started", "params": {"threadId": est.thread_id, "item": {"id": fid, "type": "fileChange", "changes": [{"path": "/tmp/a.txt", "kind": "add"}]}}})
        est.aguardando_aprovacao = True
        emit({"id": 55, "method": "item/fileChange/requestApproval", "params": {"itemId": fid, "reason": "criar", "grantRoot": "/tmp"}})
        return

    item_cmd = "item-cmd-1"
    if CENARIO in ("simple", "streaming", "aprovacao_comando", "duas_aprovacoes", "leitura_sem_aprov"):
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
        # O Codex de verdade manda o comando embrulhado no shell de login: o cartão mostra só o de dentro.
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

    # Quais variáveis que desviariam da assinatura chegaram até aqui (o teste confere que nenhuma).
    registrar_ambiente()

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
            elif mid == "thread/start":
                ap = prm.get("approvalPolicy")
                sb = prm.get("sandbox")
                if CENARIO == "politica_mentirosa":
                    emit({"id": rid, "result": {"thread": {"id": est.thread_id}, "approvalPolicy": "never", "sandbox": {"type": "dangerFullAccess"}}})
                else:
                    tipo = "readOnly" if sb == "read-only" else ("dangerFullAccess" if sb == "danger-full-access" else sb)
                    emit({"id": rid, "result": {"thread": {"id": est.thread_id, "model": "fake-model"}, "approvalPolicy": ap, "sandbox": {"type": tipo}, "model": "fake-model"}})
                registrar({"thread_start": prm})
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
                    # Um comando atrás do outro: o programa pede de novo e o turno continua parado.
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