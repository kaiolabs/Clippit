#!/usr/bin/env python3
"""Simula `claude -p ... stream-json` conforme CLIPPIT_FAKE_CENARIO."""

from __future__ import annotations

import json
import os
import sys
import time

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


def main():
    if CENARIO == "morre_handshake":
        sys.stderr.write("authentication required\n")
        sys.exit(1)
    # Quais variáveis que desviariam da assinatura chegaram até aqui (o teste confere que nenhuma).
    registrar_ambiente()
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
                emit({"type": "control_response", "response": {"subtype": "success", "request_id": rid, "response": {"commands": []}}})
                emit({"type": "system", "subtype": "init", "message": {"model": "fake-claude", "permissionMode": "default"}})
            elif sub == "interrupt":
                emit({"type": "control_response", "response": {"subtype": "success", "request_id": rid, "response": {}}})
        elif tipo == "user":
            if CENARIO == "morte":
                os._exit(3)
            if CENARIO == "auth":
                emit({"type": "result", "subtype": "error", "is_error": True, "result": "not logged in"})
                continue
            if CENARIO == "limite":
                emit({"type": "result", "subtype": "error", "is_error": True, "result": "rate limit reached"})
                continue
            if CENARIO == "lento":
                time.sleep(float(os.environ.get("CLIPPIT_FAKE_LENTO_SEC", "30")))
                emit({"type": "result", "subtype": "success", "is_error": False, "result": "tardio"})
                continue
            if CENARIO == "saida_segredo":
                tid = "tu-secret"
                emit({"type": "assistant", "message": {"content": [{"type": "tool_use", "id": tid, "name": "Bash", "input": {"command": "echo x"}}]}})
                emit({"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": tid,
                      "content": "OPENAI_API_KEY=sk-teste12345678901234567890ABCD", "is_error": False}]}})
                emit({"type": "result", "subtype": "success", "is_error": False, "result": "ok", "usage": {"input_tokens": 1, "output_tokens": 1}})
                continue
            if CENARIO == "texto_antes_ferramenta":
                emit({"type": "stream_event", "event": {"delta": {"type": "text_delta", "text": "Vou ver. "}}})
                tid = "tu-1"
                emit({"type": "assistant", "message": {"content": [{"type": "tool_use", "id": tid, "name": "Read", "input": {"file_path": "/etc/hosts"}}]}})
                emit({"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": tid, "content": "ok", "is_error": False}]}})
                emit({"type": "result", "subtype": "success", "is_error": False, "result": "Pronto."})
                continue
            tid = "tu-1"
            emit({"type": "assistant", "message": {"content": [{"type": "tool_use", "id": tid, "name": "Bash", "input": {"command": "uname"}}]}})
            emit({"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": tid, "content": "Linux", "is_error": False}]}})
            emit({"type": "stream_event", "event": {"delta": {"type": "text_delta", "text": "Pronto: "}}})
            emit({"type": "stream_event", "event": {"delta": {"type": "text_delta", "text": "Linux"}}})
            if CENARIO in ("aprovacao", "duas_aprovacoes"):
                emit({"type": "control_request", "request_id": "perm-1", "request": {"subtype": "can_use_tool", "tool_name": "Bash", "input": {"command": "touch x"}, "tool_use_id": "tu-2", "permission_suggestions": [{"type": "addRules", "rules": []}]}})
                resp = ler()
                registrar({"aprovacao": resp})
                if CENARIO == "duas_aprovacoes":
                    # Uma ferramenta atrás da outra: o programa pede de novo e o turno continua parado.
                    emit({"type": "control_request", "request_id": "perm-2", "request": {"subtype": "can_use_tool", "tool_name": "Bash", "input": {"command": "touch y"}, "tool_use_id": "tu-3"}})
                    resp = ler()
                    registrar({"aprovacao": resp})
                decisao = (resp or {}).get("response", {}).get("response", {}).get("behavior")
                texto = "Permitido." if decisao == "allow" else "Negado."
                emit({"type": "result", "subtype": "success", "is_error": False, "result": texto, "usage": {"input_tokens": 2, "output_tokens": 3}})
            elif CENARIO == "leitura_sem_aprov":
                emit({"type": "result", "subtype": "success", "is_error": False, "result": "Só leitura", "usage": {"input_tokens": 1, "output_tokens": 1}})
            elif CENARIO == "total_sem_aprov":
                emit({"type": "result", "subtype": "success", "is_error": False, "result": "Total", "usage": {"input_tokens": 1, "output_tokens": 1}})
            elif CENARIO == "ask_user":
                emit({"type": "control_request", "request_id": "perm-ask", "request": {"subtype": "can_use_tool", "tool_name": "AskUserQuestion", "input": {"questions": []}, "tool_use_id": "tu-ask"}})
                ler()
                emit({"type": "result", "subtype": "success", "is_error": False, "result": "Qual o caminho?"})
            else:
                emit({"type": "result", "subtype": "success", "is_error": False, "result": "Pronto: Linux", "usage": {"input_tokens": 4, "output_tokens": 6}})
        elif tipo == "control_response":
            pass


if __name__ == "__main__":
    try:
        main()
    except BrokenPipeError:
        pass