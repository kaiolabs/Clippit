"""Os modelos e os níveis de esforço que o próprio programa oficial oferece (Claude Code, Codex).

Uma lista escrita à mão envelhece no dia em que sai um modelo novo. Por isso o Clippit pergunta ao
programa que a pessoa já tem instalado, do mesmo jeito que ele mostra a lista no menu dele:
  - Claude Code: o pedido `initialize` do modo `stream-json` (a resposta traz os modelos e, para cada um,
    os níveis de esforço que aceita). Nenhum prompt chega ao modelo: não gasta a cota da assinatura.
  - Codex: `codex debug models`, o catálogo que ele guarda para a conta (offline, `--bundled`).
A resposta do Claude Code traz também dados da conta; só a lista de modelos é lida e o resto é descartado
na hora (nunca vai para o painel, para o cache ou para o log).
"""

from __future__ import annotations

import json
import os
import re
import select
import subprocess
import tempfile
import time

from .. import programas
from ..base import modelo_info

_LIMITE_SAIDA = 8 * 1024 * 1024  # bytes: o catálogo do Codex tem uns 300 KB; passou disso, não é o que se espera
_ID_PEDIDO = "clippit-modelos"

# O id vai para `--model`/`-m`: letras, números e . _ : / [ ] -, começando por letra ou número (nunca uma
# opção como `-x`). Os do Claude Code incluem coisas como `opus[1m]`; os do Codex, `gpt-5.6-terra`.
ID_MODELO = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._:/\[\]-]{0,119}$")

# Os modelos que o catálogo do Clippit sugere quando a lista de verdade não pôde ser pedida.
NOMES_SUGERIDOS = {
    "padrao": "Padrão da assinatura",
    "opus": "Opus (mais recente)",
    "sonnet": "Sonnet (mais recente)",
    "fable": "Fable (mais recente)",
    "haiku": "Haiku (mais recente)",
}


class SondaFalhou(Exception):
    """O programa não respondeu o que se esperava. `str(erro)` é só para o log, nunca para a tela."""


def _fechar(*fluxos):
    for fluxo in fluxos:
        if fluxo:
            try:
                fluxo.close()
            except OSError:
                pass


# ---- Claude Code

def _modelos_da_linha(linha: bytes):
    """Os modelos de uma linha do stream-json, se ela é a resposta ao `initialize`; senão None."""
    try:
        dados = json.loads(linha)
    except ValueError:
        return None
    if not isinstance(dados, dict) or dados.get("type") != "control_response":
        return None
    resposta = dados.get("response")
    if not isinstance(resposta, dict) or resposta.get("request_id") not in (None, _ID_PEDIDO):
        return None
    if resposta.get("subtype") == "error":
        raise SondaFalhou("o programa recusou o pedido initialize")
    interno = resposta.get("response")
    modelos = interno.get("models") if isinstance(interno, dict) else None
    if not isinstance(modelos, list):
        raise SondaFalhou("a resposta do initialize não tem a lista de modelos")
    return modelos


def _esperar_modelos(proc, timeout: float):
    """Lê a saída do programa até a resposta ao `initialize`. Lê o descritor direto (sem o buffer de texto
    do Python): duas linhas que chegam juntas não podem deixar a segunda esquecida enquanto o `select` espera."""
    fim = time.monotonic() + timeout
    fd = proc.stdout.fileno()
    pendente = b""
    while True:
        restante = fim - time.monotonic()
        if restante <= 0:
            raise SondaFalhou("demorou demais")
        prontos, _, _ = select.select([fd], [], [], min(restante, 0.5))
        if not prontos:
            if proc.poll() is not None:
                raise SondaFalhou("o programa saiu sem responder")
            continue
        try:
            pedaco = os.read(fd, 65536)
        except OSError as e:
            raise SondaFalhou(f"erro lendo a saída: {e.strerror or e}") from None
        pendente += pedaco
        if len(pendente) > _LIMITE_SAIDA:
            raise SondaFalhou("resposta grande demais")
        linhas = pendente.split(b"\n")
        pendente = linhas.pop()
        if not pedaco:
            linhas.append(pendente)  # fim da saída: o que sobrou também pode ser uma linha inteira
        for linha in linhas:
            modelos = _modelos_da_linha(linha)
            if modelos is not None:
                return modelos
        if not pedaco:
            raise SondaFalhou("o programa saiu sem responder")


def ler_claude(caminho: str, args, env: dict, timeout: float) -> list:
    """Pergunta ao Claude Code quais modelos a conta oferece (`control_request` `initialize`)."""
    pedido = json.dumps({"type": "control_request", "request_id": _ID_PEDIDO,
                         "request": {"subtype": "initialize"}}) + "\n"
    with tempfile.TemporaryDirectory() as tmpdir:
        try:
            proc = subprocess.Popen(
                [caminho, *args], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                cwd=tmpdir, env=env, bufsize=0, start_new_session=True)
        except OSError as e:
            raise SondaFalhou(f"não abriu: {e.strerror or e}") from None
        try:
            try:
                proc.stdin.write(pedido.encode("utf-8"))
                proc.stdin.flush()
            except OSError:
                pass  # saiu antes de ler o pedido: a espera abaixo percebe
            return _esperar_modelos(proc, timeout)
        finally:
            _fechar(proc.stdin, proc.stdout)
            programas.matar_grupo(proc)


def modelos_claude(brutos) -> list:
    """`modelo_info` de cada modelo que o Claude Code listou, na ordem dele (o padrão primeiro)."""
    saida = []
    for m in brutos or []:
        if not isinstance(m, dict):
            continue
        valor = str(m.get("value") or "").strip()
        eh_padrao = valor == "default"
        if not valor or not (eh_padrao or ID_MODELO.match(valor)):
            continue
        nome_dele = str(m.get("displayName") or "").strip()
        if eh_padrao:
            nome = NOMES_SUGERIDOS["padrao"]
        elif nome_dele and not valor.startswith("claude-"):
            nome = f"{nome_dele} (mais recente)"  # `opus`, `sonnet`...: acompanham a versão mais nova da família
        else:
            nome = nome_dele or valor
        niveis = m.get("supportedEffortLevels") if m.get("supportsEffort") else []
        saida.append(modelo_info(
            "padrao" if eh_padrao else valor, nome=nome, descricao=m.get("description"),
            esforcos=niveis if isinstance(niveis, list) else []))
    return saida


# ---- Codex

def _modelos_da_saida(saida: bytes) -> list:
    if not saida or len(saida) > _LIMITE_SAIDA:
        return []
    try:
        dados = json.loads(saida.decode("utf-8", "replace"))
    except ValueError:
        return []
    modelos = dados.get("models") if isinstance(dados, dict) else None
    return modelos if isinstance(modelos, list) else []


def ler_codex(caminho: str, args, env: dict, timeout: float) -> list:
    """O catálogo de modelos do Codex. Sem rede (ou se a consulta falhar), o que veio embutido nele."""
    for extra in ((), ("--bundled",)):
        with tempfile.TemporaryDirectory() as tmpdir:
            try:
                proc = subprocess.run(
                    [caminho, *args, *extra], capture_output=True, timeout=timeout, env=env, cwd=tmpdir,
                    stdin=subprocess.DEVNULL)
            except (subprocess.SubprocessError, OSError):
                continue
        modelos = _modelos_da_saida(proc.stdout)
        if modelos:
            return modelos
    raise SondaFalhou("o catálogo de modelos veio vazio ou ilegível")


def _niveis(m: dict) -> list:
    lista = m.get("supported_reasoning_levels")
    return [n.get("effort") for n in lista if isinstance(n, dict)] if isinstance(lista, list) else []


def _prioridade(m: dict) -> int:
    p = m.get("priority")
    return p if isinstance(p, int) and not isinstance(p, bool) else 10**6


def modelos_codex(brutos) -> list:
    """`modelo_info` dos modelos que o Codex mostra no menu dele (os escondidos ficam de fora), do mais
    importante para o menos, com o "padrão da assinatura" na frente."""
    visiveis = []
    for m in brutos or []:
        if not isinstance(m, dict):
            continue
        slug = str(m.get("slug") or "").strip()
        if ID_MODELO.match(slug) and (m.get("visibility") or "list") == "list":
            visiveis.append(m)
    visiveis.sort(key=_prioridade)  # estável: o empate fica na ordem do catálogo

    # O padrão não diz qual é o modelo: só vale o nível que todos aceitam.
    comuns = _niveis(visiveis[0]) if visiveis else []
    for m in visiveis[1:]:
        aceitos = _niveis(m)
        comuns = [n for n in comuns if n in aceitos]

    saida = [modelo_info("padrao", nome=NOMES_SUGERIDOS["padrao"],
                         descricao="O modelo que o Codex escolhe para a sua conta.", esforcos=comuns)]
    for m in visiveis:
        slug = str(m["slug"]).strip()
        saida.append(modelo_info(
            slug, nome=str(m.get("display_name") or "").strip() or slug, descricao=m.get("description"),
            esforcos=_niveis(m), esforco_padrao=m.get("default_reasoning_level")))
    return saida


# Formato da `sonda` do catálogo -> (quem pergunta ao programa, quem transforma a resposta em modelos).
SONDAS = {
    "claude-initialize": (ler_claude, modelos_claude),
    "codex-modelos": (ler_codex, modelos_codex),
}
