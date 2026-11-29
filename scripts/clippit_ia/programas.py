"""Achar os programas das assinaturas (Claude Code, Codex) onde eles realmente moram.

A sessão gráfica quase nunca tem `~/.local/bin`, nem o `bin` do nvm ou do bun, no PATH, e é lá que esses
programas ficam. O Codex de quem usa o Cursor nem está num `bin`: vem dentro da extensão do editor. Sem
isto o painel dizia "Instale o programa" para quem já tinha os dois. `localizar` procura nos lugares de
sempre e diz de onde o programa veio; `ambiente_de_execucao` dá ao programa um PATH em que o `node` e
os vizinhos dele também aparecem.
"""

from __future__ import annotations

import dataclasses
import glob
import os
import re
import signal
import subprocess
from typing import Optional

# Pastas (a partir da casa da pessoa) onde esses programas costumam ficar.
_PASTAS_DA_CASA = (
    ".local/bin",  # instalador oficial do Claude Code e do Codex
    ".npm-global/bin",
    ".bun/bin",
    ".volta/bin",
    ".n/bin",
    ".cargo/bin",
    ".local/share/pnpm",
    ".local/share/mise/shims",
    ".asdf/shims",
    ".claude/local",  # instalação local mais antiga do Claude Code
)
# Uma pasta por versão do node: a mais nova primeiro.
_VERSOES_DE_NODE = (
    ".nvm/versions/node/*/bin",
    ".local/share/fnm/node-versions/*/installation/bin",
    ".fnm/node-versions/*/installation/bin",
)
_PASTAS_DO_SISTEMA = (
    "/usr/local/bin",
    "/usr/bin",
    "/bin",
    "/snap/bin",
    "/home/linuxbrew/.linuxbrew/bin",
)
_TEMPO_VERSAO = 5.0
_RE_VERSAO = re.compile(r"\d+\.\d+\.\d+[0-9A-Za-z.+-]*")


@dataclasses.dataclass(frozen=True)
class Achado:
    caminho: str
    origem: str  # de onde veio, para a tela: "~/.local/bin", "extensão do Cursor"…


def _casa(home=None) -> str:
    return home or os.path.expanduser("~")


def abreviar(caminho: str, home=None) -> str:
    """`/home/ana/.local/bin` -> `~/.local/bin`."""
    casa = _casa(home).rstrip("/")
    if casa and (caminho == casa or caminho.startswith(casa + "/")):
        return "~" + caminho[len(casa):]
    return caminho


def _numeros(caminho: str) -> tuple:
    return tuple(int(n) for n in re.findall(r"\d+", caminho))


def _mais_novas_primeiro(padrao: str) -> list:
    return sorted(glob.glob(padrao), key=_numeros, reverse=True)


def pastas_de_busca(ambiente=None, home=None) -> list:
    """O PATH do processo, depois os lugares onde esses programas costumam ficar. Sem repetir."""
    casa = _casa(home)
    env = os.environ if ambiente is None else ambiente
    pastas = [p for p in (env.get("PATH") or "").split(os.pathsep) if p]
    pastas += [os.path.join(casa, p) for p in _PASTAS_DA_CASA]
    for padrao in _VERSOES_DE_NODE:
        pastas += _mais_novas_primeiro(os.path.join(casa, padrao))
    pastas += _PASTAS_DO_SISTEMA
    vistas, saida = set(), []
    for p in pastas:
        if p not in vistas:
            vistas.add(p)
            saida.append(p)
    return saida


def _executavel(caminho: str) -> bool:
    return os.path.isfile(caminho) and os.access(caminho, os.X_OK)


def _padrao_valido(padrao) -> bool:
    """O catálogo só procura dentro da casa da pessoa: nada de caminho absoluto ou `..`."""
    return (isinstance(padrao, str) and bool(padrao) and not os.path.isabs(padrao)
            and ".." not in padrao.split("/"))


def localizar(comando: str, procurar=(), *, ambiente=None, home=None) -> Optional[Achado]:
    """Onde está o programa `comando`, ou None. Ordem: PATH, pastas de sempre, e por último os programas
    que vêm dentro de outros (`procurar`: [{"glob": ".cursor/extensions/…/codex", "origem": "…"}])."""
    comando = (comando or "").strip()
    if not comando:
        return None
    casa = _casa(home)
    if "/" in comando:
        caminho = os.path.expanduser(comando)
        return Achado(caminho, "caminho informado") if _executavel(caminho) else None
    for pasta in pastas_de_busca(ambiente, casa):
        caminho = os.path.join(pasta, comando)
        if _executavel(caminho):
            return Achado(caminho, abreviar(pasta, casa))
    for item in procurar or ():
        padrao = item.get("glob") if isinstance(item, dict) else None
        if not _padrao_valido(padrao):
            continue
        for caminho in _mais_novas_primeiro(os.path.join(casa, padrao)):
            if _executavel(caminho):
                return Achado(caminho, str(item.get("origem") or abreviar(os.path.dirname(caminho), casa)))
    return None


def achar(provedor, *, ambiente=None, home=None) -> Optional[Achado]:
    """Onde está o programa de um provedor de linha de comando, ou None. Só o catálogo do Clippit pode
    mandar procurar dentro de extensões de editor: um provedor que a pessoa adicionou fica com o PATH e as
    pastas de sempre."""
    cli = provedor.cli or {}
    procurar = () if provedor.personalizado else (cli.get("procurar") or ())
    return localizar(cli.get("comando") or "", procurar, ambiente=ambiente, home=home)


def ambiente_de_execucao(caminho=None, ambiente=None, home=None) -> dict:
    """Cópia do ambiente com um PATH que acha o programa e o `node` dele (programas instalados pelo npm
    começam com `#!/usr/bin/env node`)."""
    env = dict(os.environ if ambiente is None else ambiente)
    pastas = ([os.path.dirname(caminho)] if caminho else []) + pastas_de_busca(env, home)
    vistas, saida = set(), []
    for p in pastas:
        if p and p not in vistas and os.path.isdir(p):
            vistas.add(p)
            saida.append(p)
    env["PATH"] = os.pathsep.join(saida)
    return env


def matar_grupo(proc: subprocess.Popen):
    """Encerra o programa e tudo que ele abriu (precisa de `start_new_session=True` no Popen)."""
    if proc.poll() is not None:
        return
    try:
        os.killpg(proc.pid, signal.SIGTERM)
    except ProcessLookupError:
        return
    try:
        proc.wait(timeout=3)
    except subprocess.TimeoutExpired:
        try:
            os.killpg(proc.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass


def versao(caminho: str, *, ambiente=None, executar=subprocess.run, timeout=_TEMPO_VERSAO) -> str:
    """"2.1.330" de `claude --version`, "0.171.0-alpha.13.2" de `codex --version`; "" se não respondeu."""
    try:
        r = executar([caminho, "--version"], capture_output=True, text=True, timeout=timeout,
                     stdin=subprocess.DEVNULL, env=ambiente_de_execucao(caminho, ambiente))
    except (OSError, subprocess.SubprocessError):
        return ""
    achou = _RE_VERSAO.search((r.stdout or "") + " " + (r.stderr or ""))
    return achou.group(0) if achou else ""
