#!/usr/bin/env python3
"""Simula `codex app-server` conforme o cenário em CLIPPIT_FAKE_CENARIO."""

from __future__ import annotations

import json
import os
import sys
import time
import uuid

CENARIO = os.environ.get("CLIPPIT_FAKE_CENARIO", "simple")


def emit(obj):
    sys.stdout.write(json.dumps(obj, ensure_ascii=False) + "\n")
    sys.stdout.flush()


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


def rodar_turno(est: Estado, prm):
    emit({"method": "turn/started", "params": {"threadId": est.thread_id, "turnId": est.turn_id}})

    if CENARIO == "morte":
        os._exit(1)

    if CENARIO == "auth":
        emit({"method": "error", "params": {"error": {"message": "not logged in"}, "willRetry": False}})
        emit(
            {
                "method": "turn/completed",
                "params": {"threadId": est.thread_id, "turn": {"id": est.turn_id, "status": "failed"}},
            }
        )
        return

    item_cmd = "item-cmd-1"
    if CENARIO in ("simple", "streaming", "aprovacao_comando"):
        emit(
            {
                "method": "item/started",
                "params": {
                    "threadId": est.thread_id,
                    "item": {"id": item_cmd, "type": "commandExecution", "command": "echo ola"},
                },
            }
        )
        emit(
            {
                "method": "item/completed",
                "params": {
                    "threadId": est.thread_id,
                    "item": {
                        "id": item_cmd,
                        "type": "commandExecution",
                        "exitCode": 0,
                        "aggregatedOutput": "ola\n",
                    },
                },
            }
        )

    emit({"method": "item/agentMessage/delta", "params": {"threadId": est.thread_id, "delta": "Olá, ", "phase": "final"}})
    if CENARIO == "streaming":
        time.sleep(0.08)
    emit({"method": "item/agentMessage/delta", "params": {"threadId": est.thread_id, "delta": "mundo!", "phase": "final"}})

    if CENARIO == "aprovacao_comando":
        est.aguardando_aprovacao = True
        emit(
            {
                "id": 99,
                "method": "item/commandExecution/requestApproval",
                "params": {"command": "rm arquivo.txt", "reason": "limpar"},
            }
        )
        return

    if CENARIO == "request_user_input":
        emit(
            {
                "id": 88,
                "method": "item/tool/requestUserInput",
                "params": {"questions": [{"question": "Qual pasta?"}]},
            }
        )
        return

    emit(
        {
            "method": "thread/tokenUsage/updated",
            "params": {
                "threadId": est.thread_id,
                "tokenUsage": {"last": {"inputTokens": 10, "outputTokens": 5}},
            },
        }
    )

    emit(
        {
            "method": "turn/completed",
            "params": {"threadId": est.thread_id, "turn": {"id": est.turn_id, "status": "completed"}},
        }
    )


def main():
    if "app-server" not in sys.argv:
        sys.stderr.write("unrecognized subcommand\n")
        sys.exit(2)
    if CENARIO == "sem_app":
        sys.stderr.write("error: unrecognized subcommand\n")
        sys.exit(1)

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
                emit({"id": rid, "result": {"userAgent": "fake", "codexHome": "/tmp"}})
            elif mid == "thread/start":
                ap = prm.get("approvalPolicy")
                sb = prm.get("sandbox")
                if CENARIO == "politica_mentirosa":
                    emit(
                        {
                            "id": rid,
                            "result": {
                                "thread": {"id": est.thread_id, "model": "fake"},
                                "approvalPolicy": "never",
                                "sandbox": {"type": "dangerFullAccess"},
                            },
                        }
                    )
                else:
                    tipo = "readOnly" if sb == "read-only" else ("dangerFullAccess" if sb == "danger-full-access" else sb)
                    emit(
                        {
                            "id": rid,
                            "result": {
                                "thread": {"id": est.thread_id, "model": "fake-model"},
                                "approvalPolicy": ap,
                                "sandbox": {"type": tipo},
                                "approvalsReviewer": prm.get("approvalsReviewer", "user"),
                                "model": "fake-model",
                            },
                        }
                    )
            elif mid == "turn/start":
                est.turn_id = str(uuid.uuid4())
                emit({"id": rid, "result": {"turnId": est.turn_id}})
                rodar_turno(est, prm)
            elif mid == "turn/interrupt":
                emit({"id": rid, "result": {}})
                emit(
                    {
                        "method": "turn/completed",
                        "params": {"threadId": est.thread_id, "turn": {"id": est.turn_id, "status": "interrupted"}},
                    }
                )
            else:
                emit({"id": rid, "result": {}})
        elif "id" in msg and "result" in msg and est.aguardando_aprovacao:
            est.aguardando_aprovacao = False
            decision = (msg.get("result") or {}).get("decision", "")
            emit(
                {
                    "method": "item/agentMessage/delta",
                    "params": {"threadId": est.thread_id, "delta": f" ({decision})", "phase": "final"},
                }
            )
            emit(
                {
                    "method": "turn/completed",
                    "params": {"threadId": est.thread_id, "turn": {"id": est.turn_id, "status": "completed"}},
                }
            )


if __name__ == "__main__":
    try:
        main()
    except BrokenPipeError:
        pass