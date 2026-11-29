#!/usr/bin/env python3
"""Simula `codex exec --json` para o fluxo one-shot (fallback sem app-server)."""

from __future__ import annotations

import json
import os
import sys

OUT = os.environ.get("CLIPPIT_FAKE_OUT", "")


def main():
    prompt = sys.stdin.read()
    if OUT:
        with open(OUT, "a", encoding="utf-8") as f:
            f.write(json.dumps({"exec_prompt": prompt[:8000]}, ensure_ascii=False) + "\n")
    texto = "Resposta só com texto (one-shot)."
    for evento in (
        {"type": "thread.started", "thread_id": "t-fake"},
        {"type": "item.completed", "item": {"id": "m1", "type": "agent_message", "text": texto}},
        {"type": "turn.completed", "usage": {"input_tokens": 2, "output_tokens": 5}},
    ):
        print(json.dumps(evento, ensure_ascii=False), flush=True)


if __name__ == "__main__":
    main()