"""Abre o programa do agente (Codex, Claude Code) num emulador de terminal."""

from __future__ import annotations

import os
import re
import shlex
import shutil
import subprocess
from typing import Callable, Optional

from .. import erros

# O script é fixo: a pergunta do usuário nunca entra aqui (só no argv após o programa). Tem de rodar em `sh` puro
# (dash no Debian e no Ubuntu): `$1` é o nome para a mensagem, `$2` a pasta onde o programa começa (um terminal que
# já estava aberto ignora o `cwd` de quem o chamou) e o resto (`"$@"`) é o programa e os argumentos.
_SCRIPT_ERRO = (
    'nome=$1; pasta=$2; shift 2; case $pasta in /*) cd "$pasta" 2>/dev/null;; esac; "$@"; s=$?; '
    'if [ "$s" -ne 0 ]; then '
    'printf "\\n%s saiu com erro (%s).\\nAperte Enter para fechar." "$nome" "$s"; '
    'read _; fi; exit "$s"'
)
_NOME_DE_VARIAVEL = re.compile(r"[A-Za-z_][A-Za-z0-9_]*")

_LIMITE_PERGUNTA = 8000

_LISTA_TERMINAIS = (
    "ptyxis",
    "kgx",
    "gnome-terminal",
    "konsole",
    "xfce4-terminal",
    "tilix",
    "alacritty",
    "kitty",
    "foot",
    "wezterm",
    "xterm",
    "x-terminal-emulator",
)

_XDG = "xdg-terminal-exec"

# Terminais cuja sintaxe confirmamos com --help neste ambiente: gnome-terminal (-- …), alacritty (-e …).
# Demais: documentação do projeto / convenções habituais (ptyxis --, kgx -e string, konsole -e, etc.).

_CONHECIDOS_E_FLAG = frozenset({
    "konsole", "alacritty", "xterm", "x-terminal-emulator",
})
_CONHECIDOS_E_STRING = frozenset({"kgx", "tilix"})
_CONHECIDOS_DOUBLE_DASH = frozenset({"gnome-terminal", "ptyxis"})
_CONHECIDOS_X_FLAG = frozenset({"xfce4-terminal"})
_CONHECIDOS_DIRETO = frozenset({_XDG, "kitty", "foot"})
_CONHECIDOS_WEZTERM = frozenset({"wezterm"})


def _procurar_padrao(nome: str, env: dict) -> Optional[str]:
    path = env.get("PATH") or os.defpath
    return shutil.which(nome, path=path)


def _lancar_padrao(argv: list, env: dict, cwd: str) -> None:
    subprocess.Popen(
        argv,
        env=env,
        cwd=cwd,
        start_new_session=True,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )


def _normalizar_pergunta(pergunta: str) -> str:
    if not pergunta:
        return ""
    pergunta = pergunta.replace("\0", "")
    if len(pergunta) > _LIMITE_PERGUNTA:
        pergunta = pergunta[:_LIMITE_PERGUNTA]
    return pergunta


def _argv_programa(programa: list, pergunta: str) -> list:
    if not programa:
        raise erros.ErroConfiguracao("O agente não tem o caminho do programa.")
    executavel = programa[0]
    argv = [executavel]
    if pergunta:
        if pergunta.startswith("-"):
            argv.append("--")
        argv.append(pergunta)
    return argv


def _argv_embrulho(programa_argv: list, nome: str, pasta: str = "", remover: tuple = ()) -> list:
    """`sh -c SCRIPT sh NOME PASTA [env -u VAR …] PROGRAMA ARGS`. O `env -u` tira de dentro do terminal o que ele
    herdou da sessão (um terminal já aberto não herda o nosso ambiente, e a chave de API trocaria a assinatura)."""
    sem = ["env", *(item for var in remover for item in ("-u", var))] if remover else []
    return ["sh", "-c", _SCRIPT_ERRO, "sh", nome, pasta, *sem, *programa_argv]


def _argv_de_string_unica(terminal: str, inner: list) -> list:
    return [terminal, "-e", shlex.join(inner)]


def _argv_terminal(terminal: str, inner: list) -> list:
    """Monta o argv do emulador. `inner` já é o comando embrulhado (sh -c …)."""
    base = os.path.basename(terminal)
    # TERMINAL desconhecido: convenção -e cmd args (documentado no docstring de abrir).
    if base not in (
        _CONHECIDOS_E_FLAG | _CONHECIDOS_E_STRING | _CONHECIDOS_DOUBLE_DASH
        | _CONHECIDOS_X_FLAG | _CONHECIDOS_DIRETO | _CONHECIDOS_WEZTERM
    ):
        return [terminal, "-e", *inner]
    if base in _CONHECIDOS_DIRETO and base != _XDG:
        return [terminal, *inner]
    if base == _XDG:
        return [terminal, *inner]
    if base in _CONHECIDOS_WEZTERM:
        return [terminal, "start", "--", *inner]
    if base in _CONHECIDOS_DOUBLE_DASH:
        return [terminal, "--", *inner]
    if base in _CONHECIDOS_E_STRING:
        return _argv_de_string_unica(terminal, inner)
    if base in _CONHECIDOS_X_FLAG:
        return [terminal, "-x", *inner]
    # -e cmd args
    return [terminal, "-e", *inner]


def _terminal_gsettings(procurar: Callable[[str, dict], Optional[str]], env: dict) -> Optional[str]:
    if not procurar("gsettings", env):
        return None
    try:
        proc = subprocess.run(
            ["gsettings", "get", "org.gnome.desktop.default-applications.terminal", "exec"],
            capture_output=True,
            text=True,
            env=env,
            timeout=5,
        )
    except (OSError, subprocess.SubprocessError):
        return None
    if proc.returncode != 0:
        return None
    bruto = (proc.stdout or "").strip()
    if len(bruto) >= 2 and bruto[0] == bruto[-1] == "'":
        bruto = bruto[1:-1]
    return bruto or None


def _escolher_terminal(env: dict, procurar: Callable[[str, dict], Optional[str]]) -> str:
    caminho = procurar(_XDG, env)
    if caminho:
        return caminho
    custom = (env.get("TERMINAL") or "").strip()
    if custom:
        achado = procurar(custom, env) or (custom if os.path.isfile(custom) and os.access(custom, os.X_OK) else None)
        if achado:
            return achado
    padrao = _terminal_gsettings(procurar, env)
    if padrao:
        achado = procurar(padrao, env) or (padrao if os.path.isfile(padrao) and os.access(padrao, os.X_OK) else None)
        if achado:
            return achado
    for nome in _LISTA_TERMINAIS:
        achado = procurar(nome, env)
        if achado:
            return achado
    raise erros.ErroConfiguracao(
        "Não encontrei um emulador de terminal no PATH. Instale gnome-terminal, kitty, alacritty ou outro, "
        "ou defina a variável TERMINAL."
    )


def _ambiente_efetivo(agente, ambiente: Optional[dict]) -> dict:
    base = dict(getattr(agente, "ambiente", None) or {})
    if ambiente:
        base.update(ambiente)
    return base


def abrir(
    agente,
    pergunta: str,
    *,
    cwd: str = "",
    ambiente: Optional[dict] = None,
    lancar=None,
    procurar=None,
) -> dict:
    """Abre o programa do agente (`agente.programa`) numa janela de terminal, com `pergunta` como a primeira
    mensagem (`codex "pergunta"`, `claude "pergunta"`: os dois aceitam o prompt inicial como argumento). Devolve
    `{"terminal": "gnome-terminal", "argv": [...]}` ou levanta `erros.ErroConfiguracao` em português
    (nenhum terminal encontrado / não consegui abrir).

    A pergunta é sempre um único elemento de argv (nunca interpolada em shell). Terminais que exigem uma string
    (`kgx`, `tilix`) usam `shlex.join`. Se `TERMINAL` apontar para um emulador fora da lista conhecida,
    tenta a convenção `-e cmd args`.
    """
    env = _ambiente_efetivo(agente, ambiente)
    procurar = procurar or _procurar_padrao
    lancar = lancar or _lancar_padrao
    diretorio = cwd or env.get("HOME") or os.path.expanduser("~")
    nome = getattr(agente, "nome", None) or os.path.basename((agente.programa or ["programa"])[0])
    programa = list(agente.programa or [])
    texto = _normalizar_pergunta(pergunta)
    # Só nomes que são variáveis de verdade: o valor vai direto no argv do `env`, e um nome com `=` ou `-` o enganaria.
    remover = tuple(sorted({v for v in (getattr(agente, "remover_env", None) or ()) if _NOME_DE_VARIAVEL.fullmatch(v)}))
    interno = _argv_embrulho(_argv_programa(programa, texto), nome, diretorio, remover)
    terminal_caminho = _escolher_terminal(env, procurar)
    argv = _argv_terminal(terminal_caminho, interno)
    try:
        lancar(argv, env, diretorio)
    except OSError as exc:
        raise erros.ErroConfiguracao(f"Não consegui abrir o terminal: {exc}") from exc
    return {"terminal": os.path.basename(terminal_caminho), "argv": argv}