#!/usr/bin/env python3
"""Simula `claude -p ... stream-json` conforme CLIPPIT_FAKE_CENARIO."""

from __future__ import annotations

import json
import os
import sys
import time

CENARIO = os.environ.get("CLIPPIT_FAKE_CENARIO", "simple")


def emit(obj):
    sys.stdout.write(json.dumps(obj, ensure_ascii=False) + "\n")
    sys.stdout.flush()


def ler():
    linha = sys.stdin.readline()
    if not linha:
        return None
    return json.loads(linha)


def main():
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
                emit(
                    {
                        "type": "control_response",
                        "response": {
                            "subtype": "success",
                            "request_id": rid,
                            "response": {"commands": []},
                        },
                    }
                )
                emit(
                    {
                        "type": "system",
                        "subtype": "init",
                        "message": {"model": "fake-claude", "permissionMode": "default"},
                    }
                )
            elif sub == "interrupt":
                emit(
                    {
                        "type": "control_response",
                        "response": {"subtype": "success", "request_id": rid, "response": {}},
                    }
                )
        elif tipo == "user":
            if CENARIO == "morte":
                sys.exit(3)
            if CENARIO == "auth":
                emit(
                    {
                        "type": "result",
                        "subtype": "error",
                        "is_error": True,
                        "result": "authentication required",
                    }
                )
                continue
            tid = "tu-1"
            emit(
                {
                    "type": "assistant",
                    "message": {
                        "content": [
                            {"type": "tool_use", "id": tid, "name": "Bash", "input": {"command": "uname"}}
                        ]
                    },
                }
            )
            time.sleep(0.03)
            emit(
                {
                    "type": "user",
                    "message": {
                        "content": [
                            {"type": "tool_result", "tool_use_id": tid, "content": "Linux", "is_error": False}
                        ]
                    },
                }
            )
            emit({"type": "stream_event", "event": {"delta": {"type": "text_delta", "text": "Pronto: "}}})
            emit({"type": "stream_event", "event": {"delta": {"type": "text_delta", "text": "Linux"}}})
            if CENARIO == "aprovacao":
                emit(
                    {
                        "type": "control_request",
                        "request_id": "perm-1",
                        "request": {
                            "subtype": "can_use_tool",
                            "tool_name": "Bash",
                            "input": {"command": "touch x"},
                            "tool_use_id": "tu-2",
                            "permission_suggestions": [{"type": "addRules", "rules": []}],
                        },
                    }
                )
                resp = ler()
                decisao = (resp or {}).get("response", {}).get("response", {}).get("behavior")
                if decisao != "allow":
                    emit(
                        {
                            "type": "result",
                            "subtype": "success",
                            "is_error": False,
                            "result": "Negado.",
                            "usage": {"input_tokens": 1, "output_tokens": 1},
                        }
                    )
                else:
                    emit(
                        {
                            "type": "result",
                            "subtype": "success",
                            "is_error": False,
                            "result": "Permitido.",
                            "usage": {"input_tokens": 2, "output_tokens": 3},
                        }
                    )
            else:
                emit(
                    {
                        "type": "result",
                        "subtype": "success",
                        "is_error": False,
                        "result": "Pronto: Linux",
                        "usage": {"input_tokens": 4, "output_tokens": 6},
                    }
                )
        elif tipo == "control_response":
            pass


if __name__ == "__main__":
    try:
        main()
    except BrokenPipeError:
        pass