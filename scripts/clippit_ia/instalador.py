"""Instalar e entrar nos programas das assinaturas (Claude Code, Codex), só quando a pessoa pede.

O Clippit nunca instala nada sozinho: o painel mostra o comando e só chama isto depois do clique em
"Instalar". Aqui o script oficial é baixado do endereço fixo do catálogo e executado com `sh`/`bash`
(sem shell no meio e sem variáveis de segredo no ambiente). Cada passo sai como uma linha JSON, no mesmo
formato do "Entrar com…" dos provedores:

    {"estado": "baixando"}
    {"estado": "instalando", "linha": "…"}   ou   {"estado": "instalando", "progresso": 42}
    {"estado": "aguardando"}  {"estado": "navegador", "url": "…"}            (só no login)
    {"estado": "ok", …}   ou   {"estado": "erro", "erro": "…"}
"""

from __future__ import annotations

import codecs
import collections
import json
import os
import re
import select
import shlex
import shutil
import subprocess
import tempfile
import time
import urllib.parse
from types import SimpleNamespace
from typing import Optional

from . import erros, programas, rede
from .adaptadores.cli import ambiente_cli

_TEMPO_INSTALACAO = 900.0  # segundos: baixar e instalar
_TEMPO_LOGIN = 300.0  # segundos: a pessoa precisa terminar no navegador
_TEMPO_DOWNLOAD = 30.0
_SCRIPT_MAXIMO = 512 << 10  # bytes (o do Codex tem ~45 KB)
_LINHA_MAXIMA = 200  # caracteres de uma linha que vai para a tela
_LINHAS_GUARDADAS = 8
_INTERVALO_LINHAS = 0.15  # segundos entre duas linhas enviadas ao painel
_INTERPRETADORES = ("sh", "bash")
_SITE = SimpleNamespace(id=None, nome="o site do instalador")

_ANSI = re.compile(r"\x1b(?:\[[0-?]*[ -/]*[@-~]|\][^\x07\x1b]*(?:\x07|\x1b\\)|[@-Z\\-_])")
_CONTROLE = re.compile(r"[\x00-\x08\x0b-\x1f\x7f]")
_PROGRESSO = re.compile(r"^[#=>\-\s.]*(\d{1,3})(?:[.,]\d+)?\s*%$")  # a barra do curl: "####  42,0%"
_URL = re.compile(r"https://[^\s\"'<>]+")
# Variáveis com cara de segredo não vão para um script que veio da internet. É higiene, não garantia: o
# script roda como a própria pessoa. A garantia é ela ver o comando antes, o endereço fixo e https do
# catálogo e o instalador ser só `sh`/`bash`.
_SEGREDO_NO_NOME = re.compile(r"KEY|TOKEN|SECRET|PASSW|CREDENTIAL|COOKIE|SEGREDO|SENHA|CHAVE|AUTH_SOCK", re.I)


def _emitir_padrao(evento: dict) -> None:
    print(json.dumps(evento, ensure_ascii=False), flush=True)


def _erro(emitir, mensagem: str) -> dict:
    evento = {"estado": "erro", "erro": mensagem}
    emitir(evento)
    return evento


def _nome_do_programa(provedor) -> str:
    return provedor.nome.split("(")[0].strip() or provedor.nome


def receita(provedor) -> Optional[dict]:
    """O que o painel pode oferecer para instalar o programa: {"script", "interpretador", "env", "docs",
    "comando"}, onde `comando` é o texto que a pessoa lê antes de aprovar. None se o provedor não é um
    programa, se foi adicionado pela pessoa (só o catálogo do Clippit manda baixar e rodar um script) ou se
    a receita está incompleta."""
    if provedor.protocolo != "cli" or provedor.personalizado:
        return None
    bruta = (provedor.cli or {}).get("instalar")
    if not isinstance(bruta, dict):
        return None
    script, interpretador = bruta.get("script"), bruta.get("interpretador")
    partes = urllib.parse.urlsplit(script) if isinstance(script, str) else None
    if partes is None or partes.scheme != "https" or not partes.hostname or interpretador not in _INTERPRETADORES:
        return None
    env = bruta.get("env")
    docs = bruta.get("docs")
    return {
        "script": script,
        "interpretador": interpretador,
        "env": {str(k): str(v) for k, v in env.items()} if isinstance(env, dict) else {},
        "docs": docs if isinstance(docs, str) and docs.startswith("https://") else "",
        "comando": f"curl -fsSL {script} | {interpretador}",
    }


def _baixar(url: str) -> bytes:
    """O script do instalador. Só https, tamanho limitado, e tem de parecer um script (não uma página de erro)."""
    resp = rede.abrir(url, metodo="GET", cabecalhos={"Accept": "text/plain, */*"}, timeout=_TEMPO_DOWNLOAD,
                      provedor=_SITE, publico=True)
    corpo = rede.ler_bytes(resp, _SCRIPT_MAXIMO, provedor=_SITE)
    if not corpo.startswith(b"#!"):
        raise erros.ErroConteudo("O endereço do instalador não devolveu um script; não executei nada.")
    return corpo


def _ambiente_da_instalacao(receita_: dict, ambiente=None, home=None) -> dict:
    """O ambiente do instalador: sem segredos, sem cores e com `~/.local/bin` no PATH. Este é o ambiente do
    painel, que quase nunca tem essa pasta no PATH; sem ela o instalador entenderia que o programa ficaria
    fora do PATH e acrescentaria linhas ao `.bashrc`/`.profile` da pessoa, que ela não pediu."""
    env = programas.ambiente_de_execucao(None, ambiente, home)
    for nome in [n for n in env if _SEGREDO_NO_NOME.search(n)]:
        del env[nome]
    env.update(receita_["env"])
    local_bin = os.path.join(home or os.path.expanduser("~"), ".local", "bin")
    pastas = [p for p in env["PATH"].split(os.pathsep) if p and p != local_bin]
    env["PATH"] = os.pathsep.join([local_bin, *pastas])
    env["NO_COLOR"] = "1"
    env["TERM"] = "dumb"
    return env


def _limpar(texto: str) -> str:
    """Uma linha que pode ir para a tela: sem cores, sem caracteres de controle, sem chaves, curta."""
    texto = _CONTROLE.sub(" ", _ANSI.sub("", texto)).replace("\t", " ").strip()
    return rede.redigir(texto)[:_LINHA_MAXIMA]


class _NaoIniciou(Exception):
    """O sistema não deixou abrir o programa (não existe, sem permissão…)."""


def _rodar(argv, env, cwd, por_linha, tempo_limite, abrir_processo=subprocess.Popen):
    """Roda sem terminal (entrada vazia), entrega cada linha limpa a `por_linha` e devolve (código, estourou
    o tempo). Se `por_linha` falhar (o painel fechou) ou o tempo acabar, encerra o programa e tudo o que
    ele abriu. `\\r` também separa linhas: é assim que as barras de progresso se atualizam."""
    try:
        proc = abrir_processo(argv, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                              cwd=cwd, env=env, bufsize=0, start_new_session=True)
    except OSError as e:
        raise _NaoIniciou(e.strerror or str(e)) from None
    fd = proc.stdout.fileno()
    decodificador = codecs.getincrementaldecoder("utf-8")(errors="replace")
    resto = ""
    estourou = False
    fim = time.monotonic() + tempo_limite

    def entregar(pedacos):
        for pedaco in pedacos:
            texto = _limpar(pedaco)
            if texto:
                por_linha(texto)

    try:
        while True:
            restante = fim - time.monotonic()
            if restante <= 0:
                estourou = True
                break
            if not select.select([fd], [], [], min(0.5, restante))[0]:
                if proc.poll() is not None:  # saiu e não há mais nada a ler (um neto pode segurar o cano)
                    break
                continue
            dados = os.read(fd, 4096)
            if not dados:
                break
            resto += decodificador.decode(dados)
            *completas, resto = re.split(r"[\r\n]", resto)
            if len(resto) > 4 * _LINHA_MAXIMA:  # uma "linha" sem fim: entrega o que deu
                completas.append(resto)
                resto = ""
            entregar(completas)
        entregar([resto + decodificador.decode(b"", final=True)])
    except BaseException:
        programas.matar_grupo(proc)
        raise
    finally:
        proc.stdout.close()
    if estourou:
        programas.matar_grupo(proc)
    try:
        codigo = proc.wait(timeout=5)
    except subprocess.TimeoutExpired:
        programas.matar_grupo(proc)
        codigo = proc.wait()
    return codigo, estourou


class _Andamento:
    """O que o instalador imprime, no ritmo que a tela aguenta: o progresso do download (só quando muda) e
    uma linha de texto no máximo a cada `_INTERVALO_LINHAS`. Guarda as últimas linhas para explicar uma falha."""

    def __init__(self, emitir):
        self.emitir = emitir
        self.ultimas = collections.deque(maxlen=_LINHAS_GUARDADAS)
        self._ultima_emissao = 0.0
        self._progresso = -1

    def linha(self, texto: str):
        barra = _PROGRESSO.match(texto)
        if barra:
            pct = min(int(barra.group(1)), 100)
            if pct != self._progresso:
                self._progresso = pct
                self.emitir({"estado": "instalando", "progresso": pct})
            return
        self.ultimas.append(texto)
        agora = time.monotonic()
        if agora - self._ultima_emissao >= _INTERVALO_LINHAS:
            self._ultima_emissao = agora
            self.emitir({"estado": "instalando", "linha": texto})

    def ultima(self) -> str:
        return self.ultimas[-1] if self.ultimas else ""


def _achado_para_evento(achado, env=None) -> dict:
    return {"estado": "ok", "caminho": achado.caminho, "origem": achado.origem,
            "versao": programas.versao(achado.caminho, ambiente=env)}


def instalar(cliente, provedor_id, emitir=None, *, baixar=None, ambiente=None, home=None,
             tempo_limite=_TEMPO_INSTALACAO, abrir_processo=subprocess.Popen) -> dict:
    """Baixa e executa o instalador oficial do programa. Devolve o último evento (ok ou erro).
    Quem chama já mostrou o comando e recebeu o OK da pessoa."""
    emitir = emitir or _emitir_padrao
    baixar = baixar or _baixar
    provedor = cliente.registro.obter(provedor_id)
    if provedor is None or provedor.protocolo != "cli":
        return _erro(emitir, f"'{provedor_id}' não é um programa que dê para instalar.")
    app = _nome_do_programa(provedor)
    cli = provedor.cli or {}

    achado = programas.achar(provedor, ambiente=ambiente, home=home)
    if achado is not None:
        evento = _achado_para_evento(achado)
        evento["ja_instalado"] = True
        emitir(evento)
        return evento

    receita_ = receita(provedor)
    if receita_ is None:
        return _erro(emitir, f"O Clippit não sabe instalar o {app} sozinho. Instale pelo site oficial e volte aqui.")

    emitir({"estado": "baixando"})
    try:
        script = baixar(receita_["script"])
    except erros.ErroProvedor as e:
        return _erro(emitir, e.mensagem)

    env = _ambiente_da_instalacao(receita_, ambiente, home)
    interpretador = shutil.which(receita_["interpretador"], path=env["PATH"])
    if interpretador is None:
        return _erro(emitir, f"Não achei o `{receita_['interpretador']}` neste computador para rodar o instalador.")

    andamento = _Andamento(emitir)
    with tempfile.TemporaryDirectory(prefix="clippit-instalar-") as tmp:
        caminho_script = os.path.join(tmp, "instalar.sh")
        with open(caminho_script, "wb") as f:
            f.write(script)
        try:
            codigo, estourou = _rodar([interpretador, caminho_script], env, tmp, andamento.linha,
                                      tempo_limite, abrir_processo)
        except _NaoIniciou as e:
            return _erro(emitir, f"Não consegui executar o instalador: {e}.")

    if estourou:
        return _erro(emitir, f"O instalador do {app} demorou demais e foi interrompido.")
    if codigo != 0:
        detalhe = f": {andamento.ultima()}" if andamento.ultima() else "."
        return _erro(emitir, f"O instalador do {app} falhou (código {codigo}){detalhe}")

    achado = programas.achar(provedor, ambiente=env, home=home)
    if achado is None:
        return _erro(emitir, f"O instalador terminou, mas não achei o {app} depois dele. "
                             f"Abra um terminal novo e rode `{cli.get('comando')} --version`.")
    evento = _achado_para_evento(achado, env)
    emitir(evento)
    return evento


def _argv_de_entrada(cli: dict) -> Optional[list]:
    """["claude", "auth", "login"] de `cli.entrar`, só se começa pelo próprio programa; senão None."""
    try:
        partes = shlex.split(cli.get("entrar") or "")
    except ValueError:
        return None
    return partes if partes and partes[0] == cli.get("comando") else None


def entrar(cliente, provedor_id, emitir=None, *, ambiente=None, home=None, tempo_limite=_TEMPO_LOGIN,
           abrir_processo=subprocess.Popen) -> dict:
    """Roda o login do próprio programa (`claude auth login`, `codex login`): ele abre o navegador, recebe a
    autorização e guarda o login onde guarda sempre. O Clippit só espera acabar e confere o resultado; nunca
    vê o token. Devolve o último evento (ok ou erro)."""
    emitir = emitir or _emitir_padrao
    provedor = cliente.registro.obter(provedor_id)
    if provedor is None or provedor.protocolo != "cli":
        return _erro(emitir, f"'{provedor_id}' não é um programa de linha de comando.")
    app = _nome_do_programa(provedor)
    cli = provedor.cli or {}

    achado = programas.achar(provedor, ambiente=ambiente, home=home)
    if achado is None:
        return _erro(emitir, f"O {app} ainda não está instalado. Instale-o primeiro.")
    partes = _argv_de_entrada(cli)
    if partes is None:
        return _erro(emitir, f"O catálogo não diz como entrar no {app}. Rode o login dele no terminal.")

    ultimas = collections.deque(maxlen=_LINHAS_GUARDADAS)
    url_avisada = False

    def ao_ler(texto):
        """O programa já abre o navegador sozinho; a URL é para quando ele não conseguir."""
        nonlocal url_avisada
        ultimas.append(texto)
        achou = None if url_avisada else _URL.search(texto)
        if achou:
            url_avisada = True
            emitir({"estado": "navegador", "url": achou.group(0).rstrip(".,;)")})

    emitir({"estado": "aguardando"})
    env = ambiente_cli(cli, achado.caminho, ambiente, home)
    with tempfile.TemporaryDirectory(prefix="clippit-entrar-") as tmp:
        try:
            _, estourou = _rodar([achado.caminho, *partes[1:]], env, tmp, ao_ler, tempo_limite, abrir_processo)
        except _NaoIniciou as e:
            return _erro(emitir, f"Não consegui abrir o {app}: {e}.")
    if estourou:
        return _erro(emitir, f"Demorou demais para concluir o login no {app}. Tente de novo.")

    status = cliente.criar_adaptador(provedor).status() or {}
    if status.get("logado"):
        evento = {"estado": "ok", "conta": status.get("conta") or ""}
        emitir(evento)
        return evento
    detalhe = f" ({ultimas[-1]})" if ultimas else ""
    return _erro(emitir, f"O login no {app} não foi concluído{detalhe}. Tente de novo ou rode "
                         f"`{cli.get('entrar')}` no terminal.")
