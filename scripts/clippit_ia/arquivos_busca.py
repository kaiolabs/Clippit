"""Busca de arquivos e pastas do lançador do Clippit (`clippit-busca arquivos`).

O Tracker (a indexação do GNOME) só olha Documentos, Imagens, Músicas, Vídeos, Área de trabalho e a raiz da pasta pessoal,
e pula repositórios git: um projeto em /mnt/..., ou uma pasta chamada "clippit", não aparece nele. Por isso a busca soma:

  1. pastas que a pessoa já usa: favoritos do Arquivos, pastas do usuário (Documentos, Downloads…), o primeiro nível da
     pasta pessoal e das pastas favoritas (é onde ficam os projetos) e as pastas dos arquivos abertos há pouco;
  2. arquivos abertos há pouco (recently-used.xbel);
  3. o índice do Tracker, com acento ignorado ("relatorio" acha "Relatório");
  4. só com `profundo`: uma busca por nome (fd, ou uma varredura limitada) nas pastas favoritas e na pasta pessoal, que
     acha o que índice nenhum conhece. É a mais lenta, então o lançador chama numa segunda vez e mostra quando chega.

Tudo é comparado sem acento nem maiúscula. Nada aqui lê o conteúdo dos arquivos, só nomes e caminhos.
"""

import os
import re
import shutil
import subprocess
import time
import unicodedata
import urllib.parse

# Pastas que não valem a varredura limitada (a de fd já respeita .gitignore e pula as ocultas).
_NAO_ENTRAR = {"node_modules", "__pycache__", "venv", "site-packages", "target"}
_PALAVRAS = re.compile(r"[\s\-_.()\[\]]+")
_TERMO = re.compile(r"[\w.+#\-]+")
_RECENTE = re.compile(r'<bookmark href="([^"]+)" added="[^"]*" modified="([^"]*)"')


def normalizar(texto):
    """Sem acento, em minúsculas: "Relatório" → "relatorio"."""
    decomposto = unicodedata.normalize("NFD", str(texto or ""))
    return "".join(c for c in decomposto if not unicodedata.combining(c)).lower()


def termos(consulta):
    """As palavras da consulta, normalizadas. Só letras, números e . + # -: aspas e barras nunca passam."""
    return _TERMO.findall(normalizar(consulta))[:6]


def nivel(ts, nome):
    """De 0 a 100 o quanto o nome combina com todas as palavras de `ts` (0 = alguma palavra não aparece)."""
    n = normalizar(nome)
    q = " ".join(ts)
    if not ts:
        return 0
    if n == q:
        return 100
    if n.startswith(q):
        return 90
    if not all(t in n for t in ts):
        return 0
    palavras = [p for p in _PALAVRAS.split(n) if p]
    if all(any(p.startswith(t) for p in palavras) for t in ts):
        return 80
    return 60


def _home():
    return os.path.expanduser("~")


def _para_pasta(path):
    """O caminho de uma pasta como o lançador mostra: ~ no lugar da pasta pessoal."""
    home = _home()
    return "~" + path[len(home):] if path == home or path.startswith(home + os.sep) else path


def _de_uri(uri):
    if not uri.startswith("file://"):
        return ""
    return urllib.parse.unquote(uri[len("file://"):])


def _oculto(path):
    return any(p.startswith(".") for p in path.split(os.sep) if p)


def _config_dir():
    return os.environ.get("XDG_CONFIG_HOME") or os.path.join(_home(), ".config")


def _data_dir():
    return os.environ.get("XDG_DATA_HOME") or os.path.join(_home(), ".local", "share")


def favoritos():
    """Pastas dos favoritos do Arquivos (barra lateral), na ordem em que estão lá."""
    saida = []
    for arquivo in (os.path.join(_config_dir(), "gtk-3.0", "bookmarks"), os.path.join(_home(), ".gtk-bookmarks")):
        try:
            with open(arquivo, encoding="utf-8", errors="replace") as f:
                linhas = f.read().splitlines()
        except OSError:
            continue
        for linha in linhas:
            path = _de_uri(linha.split(" ", 1)[0].strip())
            if path and path not in saida and os.path.isdir(path):
                saida.append(path)
    return saida


def pastas_do_usuario():
    """Documentos, Downloads, Imagens… com o nome que têm na língua da pessoa (user-dirs.dirs)."""
    home = _home()
    saida = []
    try:
        with open(os.path.join(_config_dir(), "user-dirs.dirs"), encoding="utf-8", errors="replace") as f:
            linhas = f.read().splitlines()
    except OSError:
        linhas = []
    for linha in linhas:
        m = re.match(r'\s*XDG_\w+_DIR="([^"]+)"', linha)
        if not m:
            continue
        path = m.group(1).replace("$HOME", home)
        if path != home and os.path.isdir(path) and path not in saida:
            saida.append(path)
    return saida


def _filhas(path, limite=400):
    """As subpastas diretas (sem as ocultas)."""
    saida = []
    try:
        with os.scandir(path) as it:
            for e in it:
                if len(saida) >= limite:
                    break
                try:
                    if not e.name.startswith(".") and e.is_dir():
                        saida.append(e.path)
                except OSError:
                    continue
    except OSError:
        pass
    return saida


def recentes():
    """Arquivos e pastas abertos há pouco, do mais novo para o mais velho: [(caminho, modificado)]."""
    try:
        with open(os.path.join(_data_dir(), "recently-used.xbel"), encoding="utf-8", errors="replace") as f:
            texto = f.read()
    except OSError:
        return []
    itens = []
    for href, modificado in _RECENTE.findall(texto):
        path = _de_uri(href.replace("&amp;", "&").replace("&apos;", "'").replace("&quot;", '"'))
        if path:
            itens.append((path, modificado))
    itens.sort(key=lambda x: x[1], reverse=True)
    return itens


def _rodar(argv, timeout):
    """A saída de um comando, ou None se ele não existe ou falhou. Se estourar o tempo, o que já saiu vale."""
    try:
        done = subprocess.run(argv, capture_output=True, text=True, timeout=timeout, errors="replace")
    except subprocess.TimeoutExpired as e:
        saiu = e.stdout or ""
        return saiu.decode(errors="replace") if isinstance(saiu, bytes) else saiu
    except OSError:
        return None
    return done.stdout if done.returncode == 0 else None


def _tracker_iniciar(ts, limite):
    """Começa a consulta ao Tracker sem esperar: ela roda enquanto a busca lê favoritos e recentes."""
    filtro = " && ".join(f"CONTAINS(LCASE(tracker:unaccent(?n)), '{t}')" for t in ts)
    sparql = (
        "SELECT DISTINCT ?url WHERE { ?f nie:url ?url ; nfo:fileName ?n . "
        f"FILTER({filtro}) }} ORDER BY DESC(nfo:fileLastModified(?f)) LIMIT {limite}"
    )
    try:
        return subprocess.Popen(
            ["tracker3", "sparql", "--dbus-service", "org.freedesktop.Tracker3.Miner.Files", "-q", sparql],
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            text=True,
            errors="replace",
        )
    except OSError:
        return None


def _tracker_ler(proc, tempo=4):
    """Caminhos que o Tracker conhece com todas as palavras no nome (sem acento), os mais novos primeiro."""
    if proc is None:
        return []
    try:
        saida, _ = proc.communicate(timeout=tempo)
    except subprocess.TimeoutExpired:
        proc.kill()
        proc.communicate()
        return []
    if proc.returncode != 0:
        return []
    return [_de_uri(linha.strip()) for linha in saida.splitlines() if linha.strip().startswith("file://")]


def _classe_sem_acento():
    """letra → "[aàáâ…]": para o fd achar "Relatório" com "relatorio" (ele diferencia acento)."""
    variantes = {}
    for cp in list(range(0xC0, 0x250)):
        c = chr(cp)
        base = normalizar(c)
        if len(base) == 1 and base.isalpha() and base != c.lower():
            # Só letras de um caractere: "İ".lower() é "i" + ponto combinante, e o ponto solto não pode virar variante.
            variantes.setdefault(base, set()).update(x for x in (c.lower(), c.upper()) if len(x) == 1)
    return {b: "[" + b + "".join(sorted(v)) + "]" for b, v in variantes.items()}


_CLASSES = _classe_sem_acento()


def _padrao_fd(termo):
    return "".join(_CLASSES.get(c, re.escape(c)) for c in termo)


def _raizes_da_varredura(favs):
    """A pasta pessoal e os favoritos que ficam fora dela, sem repetir pasta que já está dentro de outra."""
    todas = sorted({_home(), *favs}, key=len)
    raizes = []
    for p in todas:
        if not any(p == r or p.startswith(r + os.sep) for r in raizes):
            raizes.append(p)
    return [r for r in raizes if os.path.isdir(r)]


def _varrer(raizes, ts, limite, prazo):
    """Sem fd: varredura em largura (o que está perto da raiz primeiro) até o prazo. Devolve caminhos."""
    achados = []
    fila = [(r, 0) for r in raizes]
    i = 0
    while i < len(fila) and len(achados) < limite and time.monotonic() < prazo:
        pasta, fundo = fila[i]
        i += 1
        try:
            with os.scandir(pasta) as it:
                for e in it:
                    if len(achados) >= limite:
                        break
                    if e.name.startswith("."):
                        continue
                    if nivel(ts, e.name):
                        achados.append(e.path)
                    try:
                        if fundo < 5 and e.name not in _NAO_ENTRAR and e.is_dir(follow_symlinks=False):
                            fila.append((e.path, fundo + 1))
                    except OSError:
                        continue
        except OSError:
            continue
    return achados


def profunda(ts, limite=60, tempo=2.0):
    """Busca por nome nas pastas favoritas e na pasta pessoal. Usa fd quando tem (fdfind no Debian/Ubuntu)."""
    raizes = _raizes_da_varredura(favoritos())
    if not raizes or not ts:
        return []
    fd = shutil.which("fd") or shutil.which("fdfind")
    if fd:
        maior = max(ts, key=len)  # o fd casa uma expressão só; as outras palavras o filtro de fora confere
        saida = _rodar(
            [fd, "--ignore-case", "--max-depth", "6", "--max-results", str(limite * 3), "--threads", "2",
             "--exclude", "node_modules", "--exclude", ".git", "--", _padrao_fd(maior), *raizes],
            tempo,
        )
        if saida is not None:
            return [p.rstrip("/") for p in saida.splitlines() if p.strip()]
    return _varrer(raizes, ts, limite * 3, time.monotonic() + tempo)


def _candidato(path, origem, bonus, recente=False):
    return {"path": path, "origem": origem, "bonus": bonus, "recente": recente}


def _juntar(ts, pastas, profundo, consulta, somar):
    """Põe nos candidatos tudo o que não depende do Tracker."""
    if profundo:
        for p in profunda(ts):
            somar(p, "profundo", 0)
        return
    if pastas:
        favs = favoritos()
        usuario = pastas_do_usuario()
        for p in favs:
            somar(p, "favorito", 6, explicito=True)
        for p in usuario:
            somar(p, "usuario", 5, explicito=True)
        for base in (_home(), *favs, *usuario):
            for p in _filhas(base):
                somar(p, "filha", 3)
    for path, _quando in recentes():
        if nivel(ts, os.path.basename(path.rstrip("/"))):
            somar(path, "recente", 4, recente=True)
        if pastas:
            pai = os.path.dirname(path)
            if pai and nivel(ts, os.path.basename(pai)):
                somar(pai, "recente", 2, recente=True)


def buscar(consulta, pastas=False, profundo=False, limite_arquivos=8, limite_pastas=5):
    """Arquivos (e, com `pastas`, pastas) cujo nome combina com a consulta, os melhores primeiro.

    Cada item: {"uri", "nome", "pasta" (onde está), "tipo": "arquivo" | "pasta", "recente": bool}. Sem `pastas` só
    saem arquivos (é o que a menção @ do chat anexa). Com `profundo` só roda a busca lenta e devolve o que ela achou.
    """
    ts = termos(consulta)
    if not ts or sum(len(t) for t in ts) < 2:
        return []
    achados = {}
    com_ponto = consulta.strip().startswith(".")

    def somar(path, origem, bonus, recente=False, explicito=False):
        # Pasta oculta só entra se a pessoa digitou ".algo" ou se ela mesma a pôs nos favoritos.
        if not path or (_oculto(path) and not (com_ponto or explicito)):
            return
        antigo = achados.get(path)
        if antigo is None or bonus > antigo["bonus"]:
            achados[path] = _candidato(path, origem, bonus, recente or bool(antigo and antigo["recente"]))
        elif recente:
            antigo["recente"] = True

    tracker = None if profundo else _tracker_iniciar(ts, 30)
    try:
        _juntar(ts, pastas, profundo, consulta, somar)
    finally:
        # Mesmo se algo acima falhar, o processo do Tracker não fica para trás.
        achados_tracker = _tracker_ler(tracker, 4)
    for path in achados_tracker:
        somar(path, "tracker", 1)

    pontuados = []
    for c in achados.values():
        nome = os.path.basename(c["path"].rstrip("/"))
        n = nivel(ts, nome)
        if n and os.path.exists(c["path"]):
            e_pasta = os.path.isdir(c["path"])
            # Perto da raiz e curto primeiro, para o desempate não depender da ordem em que o disco respondeu.
            pontuados.append((n * 10 + c["bonus"], -c["path"].count(os.sep), -len(nome), e_pasta, c))
    pontuados.sort(key=lambda x: x[:3], reverse=True)

    saida = []
    contagem = {True: 0, False: 0}
    for _p, _f, _l, e_pasta, c in pontuados:
        if e_pasta and not pastas:
            continue
        if contagem[e_pasta] >= (limite_pastas if e_pasta else limite_arquivos):
            continue
        contagem[e_pasta] += 1
        path = c["path"].rstrip("/") or c["path"]
        saida.append(
            {
                "uri": "file://" + urllib.parse.quote(path),
                "nome": os.path.basename(path),
                "pasta": _para_pasta(os.path.dirname(path)),
                "tipo": "pasta" if e_pasta else "arquivo",
                "recente": c["recente"],
            }
        )
    return saida
