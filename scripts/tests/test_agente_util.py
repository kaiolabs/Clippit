"""Ajuda comum aos testes do agente (fakes, parâmetros)."""

from __future__ import annotations

import os
import sys

from clippit_ia.agente import ParametrosSessao

_DIR = os.path.dirname(__file__)
FAKE_CODEX = os.path.join(_DIR, "fakes", "fake_codex_app_server.py")
FAKE_CLAUDE = os.path.join(_DIR, "fakes", "fake_claude_stream.py")


def _env(cenario: str) -> dict:
    env = dict(os.environ)
    env["CLIPPIT_FAKE_CENARIO"] = cenario
    return env


def params_codex(cenario: str = "simple", **kw) -> ParametrosSessao:
    base = {
        "provedor": "cli-codex",
        "nome": "Codex",
        "formato": "codex-app-server",
        "programa": [sys.executable, FAKE_CODEX],
        "ambiente": _env(cenario),
        "dica_login": "codex login",
        "timeout_inatividade": 2.0,
        "timeout_total": 5.0,
    }
    base.update(kw)
    return ParametrosSessao(**base)


def params_claude(cenario: str = "simple", **kw) -> ParametrosSessao:
    base = {
        "provedor": "cli-claude",
        "nome": "Claude Code",
        "formato": "claude-controle",
        "programa": [sys.executable, FAKE_CLAUDE],
        "ambiente": _env(cenario),
        "dica_login": "claude auth login",
        "timeout_inatividade": 2.0,
        "timeout_total": 5.0,
        "acesso": "perguntar",
    }
    base.update(kw)
    return ParametrosSessao(**base)