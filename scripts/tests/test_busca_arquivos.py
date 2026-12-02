#!/usr/bin/env python3
"""Testes da busca de arquivos e pastas do lançador (`clippit-busca arquivos`, scripts/clippit_ia/arquivos_busca.py).

Tudo roda numa pasta pessoal falsa: HOME, XDG_* e PATH apontam para um diretório temporário, então nem o que a pessoa
tem de verdade nem o Tracker e o fd instalados na máquina entram no resultado. O Tracker e o fd são programinhas falsos
que gravam os argumentos que receberam e devolvem o que o teste mandou.
"""

import json
import os
import re
import shlex
import subprocess
import sys
import tempfile
import time
import unicodedata
import unittest
import urllib.parse
from pathlib import Path
from unittest import mock

SCRIPTS = Path(__file__).resolve().parents[1]
BUSCA = SCRIPTS / "clippit-busca"
if str(SCRIPTS) not in sys.path:
    sys.path.insert(0, str(SCRIPTS))

from clippit_ia import arquivos_busca as ab  # noqa: E402


def _uri(path):
    return "file://" + urllib.parse.quote(str(path))


def _executavel(pasta, nome, corpo):
    caminho = pasta / nome
    caminho.write_text("#!/bin/sh\n" + corpo, encoding="utf-8")
    caminho.chmod(0o755)
    return caminho


def _xbel(caminhos):
    """recently-used.xbel como o GTK escreve (& cru vira &amp;); o último da lista é o mais novo."""
    linhas = ['<?xml version="1.0" encoding="UTF-8"?>', '<xbel version="1.0">']
    for i, caminho in enumerate(caminhos, start=1):
        href = "file://" + urllib.parse.quote(str(caminho), safe="/&")
        href = href.replace("&", "&amp;")
        linhas.append(
            f'  <bookmark href="{href}" added="2026-01-{i:02d}T10:00:00Z" modified="2026-01-{i:02d}T10:00:00Z" '
            f'visited="2026-01-{i:02d}T10:00:00Z"><info/></bookmark>'
        )
    linhas.append("</xbel>")
    return "\n".join(linhas) + "\n"


class Cenario(unittest.TestCase):
    """Uma pasta pessoal falsa com projetos, documentos, um favorito fora dela e um ~/.oculta."""

    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        raiz = Path(self._tmp.name).resolve()
        self.raiz = raiz
        self.home = raiz / "home"
        self.fora = raiz / "Cloud Flow"  # favorito fora da pasta pessoal, com espaço no nome
        self.bin = raiz / "bin"
        self.config = self.home / ".config"
        self.dados = self.home / ".local" / "share"
        for p in (
            self.home / "Documentos" / "Relatórios",
            self.home / "Downloads",
            self.home / "projetos" / "clippit" / "src",
            self.home / "projetos" / "node_modules" / "clippit-lib",
            self.home / "clippit-docs",
            self.home / ".oculta" / "clippit-segredo",
            self.home / ".hidden-fav",
            self.fora / "clippit",
            self.bin,
            self.config / "gtk-3.0",
            self.dados,
        ):
            p.mkdir(parents=True)
        self.pdf = self.home / "Documentos" / "Relatório Anual.pdf"
        for f in (
            self.pdf,
            self.home / "Documentos" / "notas.txt",
            self.home / "projetos" / "clippit" / "README.md",
            self.fora / "clippit" / "Cargo.toml",
        ):
            f.write_text("x", encoding="utf-8")
        (self.config / "gtk-3.0" / "bookmarks").write_text(
            f"{_uri(self.fora)} Cloud Flow\n"
            f"{_uri(self.home / '.hidden-fav')}\n"
            "file:///nao/existe Fantasma\n"
            "sftp://servidor/pasta Remoto\n",
            encoding="utf-8",
        )
        (self.config / "user-dirs.dirs").write_text(
            '# comentário\nXDG_DESKTOP_DIR="$HOME"\nXDG_DOCUMENTS_DIR="$HOME/Documentos"\n'
            'XDG_DOWNLOAD_DIR="$HOME/Downloads"\nXDG_MUSIC_DIR="$HOME/Músicas que não existem"\n',
            encoding="utf-8",
        )
        self.ambiente = {
            "HOME": str(self.home),
            "XDG_CONFIG_HOME": str(self.config),
            "XDG_DATA_HOME": str(self.dados),
            "PATH": str(self.bin),
        }
        patcher = mock.patch.dict(os.environ, self.ambiente)
        patcher.start()
        self.addCleanup(patcher.stop)

    # ---- ajudantes ----
    def recentes(self, *caminhos):
        (self.dados / "recently-used.xbel").write_text(_xbel(caminhos), encoding="utf-8")

    def tracker(self, *caminhos, codigo=0):
        """tracker3 falso: grava os argumentos e devolve as URIs dadas."""
        log = self.bin / "tracker3.args"
        saida = "".join(f"printf '%s\\n' {shlex.quote(_uri(c))}\n" for c in caminhos)
        _executavel(self.bin, "tracker3", f'printf "%s\\n" "$@" > {shlex.quote(str(log))}\n{saida}exit {codigo}\n')
        return log

    def fd(self, *caminhos, codigo=0):
        """fd falso: grava os argumentos e devolve os caminhos dados (um com barra no fim, como o fd faz com pasta)."""
        log = self.bin / "fd.args"
        saida = "".join(f"printf '%s\\n' {shlex.quote(str(c))}\n" for c in caminhos)
        _executavel(self.bin, "fd", f'printf "%s\\n" "$@" > {shlex.quote(str(log))}\n{saida}exit {codigo}\n')
        return log

    def caminhos(self, achados):
        return [urllib.parse.unquote(a["uri"][len("file://"):]) for a in achados]


class TestFuncoesPuras(unittest.TestCase):
    def test_normalizar_tira_acento_e_caixa(self):
        self.assertEqual(ab.normalizar("Relatório AÇÃO Ünico"), "relatorio acao unico")
        self.assertEqual(ab.normalizar(None), "")
        self.assertEqual(ab.normalizar(""), "")

    def test_termos_so_deixa_passar_caracteres_seguros(self):
        for texto in ("Relatório 'Anual' \"x\" \\ ; { } ( ) ?", "' ) } UNION SELECT * --", "a'b\"c\\d"):
            for t in ab.termos(texto):
                self.assertRegex(t, r"^[\w.+#\-]+$", texto)
        self.assertEqual(ab.termos("Relatório Anual"), ["relatorio", "anual"])

    def test_termos_para_em_seis(self):
        self.assertEqual(len(ab.termos("a b c d e f g h i")), 6)

    def test_nivel_degraus(self):
        casos = [
            (["notas"], "notas", 100),
            (["notas"], "Notas", 100),
            (["notas"], "notas.txt", 90),
            (["notas"], "minhas notas.txt", 80),
            (["notas"], "anotacoes-notas.txt", 80),
            (["notas"], "xnotasx.txt", 60),
            (["notas"], "diario.txt", 0),
            (["relatorio"], "Relatório Anual.pdf", 90),
            (["anual", "relatorio"], "Relatório Anual.pdf", 80),
            (["anual", "inexistente"], "Relatório Anual.pdf", 0),
            (["relatorio", "anual"], "relatorio anual", 100),
            ([], "qualquer", 0),
        ]
        for ts, nome, esperado in casos:
            self.assertEqual(ab.nivel(ts, nome), esperado, (ts, nome))

    def test_padrao_do_fd_aceita_acento_e_nao_confunde_ponto(self):
        self.assertTrue(re.search(ab._padrao_fd("relatorio"), "Relatório Anual", re.IGNORECASE))
        self.assertTrue(re.search(ab._padrao_fd("clippit"), "ÇLIPPÍT", re.IGNORECASE))
        self.assertTrue(re.search(ab._padrao_fd("a.b"), "xa.by"))
        self.assertFalse(re.search(ab._padrao_fd("a.b"), "axb"))

    def test_classes_de_acento_so_tem_letras_inteiras(self):
        self.assertTrue(ab._CLASSES)
        for base, classe in ab._CLASSES.items():
            miolo = classe[1:-1]
            self.assertTrue(miolo.startswith(base), classe)
            self.assertFalse(any(unicodedata.combining(c) for c in miolo), f"ponto combinante solto em {base!r}")

    def test_raizes_nao_repetem_pasta_dentro_de_outra(self):
        with tempfile.TemporaryDirectory() as d:
            raiz = Path(d).resolve()
            home = raiz / "home"
            dentro = home / "projetos"
            fora = raiz / "Cloud Flow"
            for p in (dentro, fora):
                p.mkdir(parents=True)
            with mock.patch.dict(os.environ, {"HOME": str(home)}):
                self.assertEqual(ab._raizes_da_varredura([str(dentro), str(fora), str(raiz / "nao-existe")]), [str(home), str(fora)])
                self.assertEqual(ab._raizes_da_varredura([str(dentro)]), [str(home)])

    def test_varrer_respeita_prazo_e_limite(self):
        with tempfile.TemporaryDirectory() as d:
            raiz = Path(d)
            for i in range(10):
                (raiz / f"alvo-{i}").mkdir()
            self.assertEqual(ab._varrer([str(raiz)], ["alvo"], 10, time.monotonic() - 1), [])
            self.assertEqual(len(ab._varrer([str(raiz)], ["alvo"], 3, time.monotonic() + 5)), 3)

    def test_filhas_pula_ocultas_e_respeita_limite(self):
        with tempfile.TemporaryDirectory() as d:
            raiz = Path(d)
            for i in range(7):
                (raiz / f"p{i}").mkdir()
            (raiz / ".oculta").mkdir()
            (raiz / "arquivo.txt").write_text("x")
            todas = ab._filhas(str(raiz))
            self.assertEqual(sorted(os.path.basename(p) for p in todas), [f"p{i}" for i in range(7)])
            self.assertEqual(len(ab._filhas(str(raiz), limite=5)), 5)
            self.assertEqual(ab._filhas(str(raiz / "nao-existe")), [])

    def test_tracker_lento_e_morto_sem_travar(self):
        proc = subprocess.Popen(["sleep", "30"], stdout=subprocess.PIPE, text=True)
        t0 = time.monotonic()
        self.assertEqual(ab._tracker_ler(proc, tempo=0.2), [])
        self.assertLess(time.monotonic() - t0, 5)
        self.assertIsNotNone(proc.poll(), "o processo lento tinha de ser encerrado")
        self.assertEqual(ab._tracker_ler(None), [])

    def test_rodar_devolve_o_que_ja_saiu_quando_estoura_o_tempo(self):
        self.assertEqual(ab._rodar(["sh", "-c", "echo parcial; exec sleep 30"], 0.7), "parcial\n")
        self.assertIsNone(ab._rodar(["sh", "-c", "exit 3"], 5))
        self.assertIsNone(ab._rodar(["/nao/existe/programa"], 5))


class TestFontes(Cenario):
    def test_favoritos_decodifica_espaco_e_ignora_inexistente_e_remoto(self):
        self.assertEqual(ab.favoritos(), [str(self.fora), str(self.home / ".hidden-fav")])

    def test_pastas_do_usuario_expande_home_e_ignora_a_propria_home(self):
        self.assertEqual(ab.pastas_do_usuario(), [str(self.home / "Documentos"), str(self.home / "Downloads")])

    def test_sem_arquivos_de_configuracao_nada_quebra(self):
        (self.config / "gtk-3.0" / "bookmarks").unlink()
        (self.config / "user-dirs.dirs").unlink()
        self.assertEqual(ab.favoritos(), [])
        self.assertEqual(ab.pastas_do_usuario(), [])
        self.assertEqual(ab.recentes(), [])

    def test_recentes_do_mais_novo_ao_mais_velho_e_com_e_comercial(self):
        tom = self.home / "Documentos" / "Tom & Jerry.txt"
        self.recentes(self.home / "velho.txt", tom, self.pdf)
        self.assertEqual([c for c, _q in ab.recentes()], [str(self.pdf), str(tom), str(self.home / "velho.txt")])


class TestBuscarPastas(Cenario):
    def test_consulta_curta_ou_vazia_nao_devolve_nada(self):
        for consulta in ("", " ", "a", None, "  x ", "'", "--"):
            self.assertEqual(ab.buscar(consulta, pastas=True), [], repr(consulta))

    def test_pastas_do_primeiro_nivel_dos_favoritos_e_da_pasta_pessoal(self):
        achados = ab.buscar("clippit", pastas=True)
        self.assertEqual(self.caminhos(achados), [str(self.fora / "clippit"), str(self.home / "clippit-docs")])
        self.assertTrue(all(a["tipo"] == "pasta" for a in achados))
        # a exata (100) vem antes da que só começa com o nome (90)
        self.assertEqual(achados[0]["nome"], "clippit")
        self.assertEqual(achados[0]["pasta"], str(self.fora), "fora da pasta pessoal o caminho fica inteiro")
        self.assertEqual(achados[1]["pasta"], "~", "dentro da pasta pessoal aparece o til")

    def test_projeto_mais_fundo_so_na_busca_profunda(self):
        achados = ab.buscar("clippit", pastas=True)
        self.assertNotIn(str(self.home / "projetos" / "clippit"), self.caminhos(achados))

    def test_pasta_do_usuario_e_favorito(self):
        self.assertEqual(self.caminhos(ab.buscar("downloads", pastas=True)), [str(self.home / "Downloads")])
        self.assertEqual(self.caminhos(ab.buscar("cloud", pastas=True)), [str(self.fora)])

    def test_sem_pastas_so_arquivos(self):
        self.assertEqual(ab.buscar("clippit"), [])
        self.tracker(self.pdf, self.fora / "clippit")  # o Tracker devolve até pasta; sem --pastas ela não sai
        self.assertEqual(self.caminhos(ab.buscar("clippit")), [])

    def test_oculta_so_com_ponto_na_consulta_ou_se_a_pessoa_a_pos_nos_favoritos(self):
        segredo = self.home / ".segredo-rc"
        segredo.write_text("x")
        self.recentes(segredo, self.home / ".oculta" / "clippit-segredo")
        self.assertEqual(ab.buscar("segredo", pastas=True), [])
        self.assertEqual(self.caminhos(ab.buscar(".segredo", pastas=True)), [str(segredo)])
        self.assertEqual(self.caminhos(ab.buscar("hidden", pastas=True)), [str(self.home / ".hidden-fav")])

    def test_pasta_de_arquivo_recente_entra_marcada_como_recente(self):
        self.recentes(self.home / "projetos" / "clippit" / "README.md")
        achados = ab.buscar("clippit", pastas=True)
        pasta = next(a for a in achados if a["nome"] == "clippit" and a["pasta"] == "~/projetos")
        self.assertTrue(pasta["recente"])
        self.assertEqual(pasta["tipo"], "pasta")
        self.assertFalse(next(a for a in achados if a["pasta"] == str(self.fora))["recente"])

    def test_pasta_de_primeiro_nivel_que_tambem_e_recente_fica_marcada_e_sai_uma_vez(self):
        self.recentes(self.fora / "clippit" / "Cargo.toml")
        achados = ab.buscar("clippit", pastas=True)
        da_pasta = [a for a in achados if a["pasta"] == str(self.fora)]
        self.assertEqual(len(da_pasta), 1)
        self.assertTrue(da_pasta[0]["recente"])
        self.assertFalse(next(a for a in achados if a["nome"] == "clippit-docs")["recente"])

    def test_limite_de_pastas(self):
        for i in range(9):
            (self.home / f"obra-{i}").mkdir()
        self.assertEqual(len(ab.buscar("obra", pastas=True)), 5)
        self.assertEqual(len(ab.buscar("obra", pastas=True, limite_pastas=2)), 2)
        self.assertEqual(len(ab.buscar("obra", pastas=True, limite_pastas=20)), 9)


class TestBuscarArquivos(Cenario):
    def test_arquivo_do_tracker_com_acento_e_argumentos_seguros(self):
        log = self.tracker(self.pdf)
        achados = ab.buscar("relatorio")
        self.assertEqual(self.caminhos(achados), [str(self.pdf)])
        a = achados[0]
        self.assertEqual((a["nome"], a["pasta"], a["tipo"], a["recente"]), ("Relatório Anual.pdf", "~/Documentos", "arquivo", False))
        self.assertEqual(a["uri"], _uri(self.pdf))
        sparql = log.read_text(encoding="utf-8").splitlines()[-1]
        self.assertIn("CONTAINS(LCASE(tracker:unaccent(?n)), 'relatorio')", sparql)
        self.assertIn("--dbus-service", log.read_text(encoding="utf-8"))

    def test_sparql_exige_todas_as_palavras(self):
        log = self.tracker()
        ab.buscar("anual relatorio")
        sparql = log.read_text(encoding="utf-8").splitlines()[-1]
        self.assertIn("CONTAINS(LCASE(tracker:unaccent(?n)), 'anual') && CONTAINS(LCASE(tracker:unaccent(?n)), 'relatorio')", sparql)
        self.assertIn("ORDER BY DESC(nfo:fileLastModified(?f)) LIMIT 30", sparql)

    def test_o_sparql_nunca_leva_aspas_nem_barra_da_consulta(self):
        log = self.tracker()
        ab.buscar("rel' ) } DROP \\ \"x\" .pdf")
        sparql = log.read_text(encoding="utf-8").splitlines()[-1]
        # só as aspas simples que o próprio código põe em volta de cada palavra (2 por palavra)
        palavras = len(ab.termos("rel' ) } DROP \\ \"x\" .pdf"))
        self.assertEqual(sparql.count("'"), 2 * palavras, sparql)
        self.assertNotIn('"', sparql)
        self.assertNotIn("\\", sparql)

    def test_tracker_que_falha_ou_some_nao_derruba_a_busca(self):
        self.tracker(self.pdf, codigo=1)
        self.assertEqual(ab.buscar("relatorio"), [])
        self.assertEqual(self.caminhos(ab.buscar("clippit", pastas=True)),
                         [str(self.fora / "clippit"), str(self.home / "clippit-docs")])
        (self.bin / "tracker3").unlink()
        self.assertEqual(ab.buscar("relatorio"), [])

    def test_recente_nao_duplica_e_fica_marcado(self):
        self.recentes(self.pdf)
        self.tracker(self.pdf)
        achados = ab.buscar("relatorio")
        self.assertEqual(self.caminhos(achados), [str(self.pdf)])
        self.assertTrue(achados[0]["recente"])

    def test_recente_apagado_some(self):
        self.recentes(self.home / "Documentos" / "relatorio-apagado.pdf", self.pdf)
        self.assertEqual(self.caminhos(ab.buscar("relatorio")), [str(self.pdf)])

    def test_acento_e_caixa_valem_igual_na_consulta(self):
        self.recentes(self.pdf)
        for consulta in ("relatorio", "relatório", "RELATÓRIO", "Relatorio"):
            self.assertEqual(self.caminhos(ab.buscar(consulta)), [str(self.pdf)], consulta)

    def test_varias_palavras_em_qualquer_ordem(self):
        self.recentes(self.pdf)
        self.assertEqual(self.caminhos(ab.buscar("anual relatorio")), [str(self.pdf)])
        self.assertEqual(self.caminhos(ab.buscar("relatorio anual")), [str(self.pdf)])
        self.assertEqual(ab.buscar("anual inexistente"), [])

    def test_ordem_exato_prefixo_palavra_e_contem(self):
        nomes = ["xnotasx.txt", "anotacoes-notas.txt", "minhas notas.txt", "notas.txt", "notas"]
        pasta = self.home / "Documentos"
        for n in nomes:
            (pasta / n).write_text("x")
        self.recentes(*(pasta / n for n in nomes))
        # exato, prefixo, palavra (o nome mais curto primeiro no empate) e, por último, só contém
        self.assertEqual([a["nome"] for a in ab.buscar("notas")],
                         ["notas", "notas.txt", "minhas notas.txt", "anotacoes-notas.txt", "xnotasx.txt"])

    def test_uri_com_espaco_cerquilha_e_acento(self):
        arquivo = self.home / "Documentos" / "Fatura #1 março.pdf"
        arquivo.write_text("x")
        self.recentes(arquivo)
        achados = ab.buscar("fatura")
        self.assertEqual(achados[0]["uri"], _uri(arquivo))
        self.assertNotIn("#", achados[0]["uri"])
        self.assertEqual(urllib.parse.unquote(achados[0]["uri"][len("file://"):]), str(arquivo))
        self.assertEqual(achados[0]["nome"], "Fatura #1 março.pdf")

    def test_limite_de_arquivos(self):
        pasta = self.home / "Documentos"
        arquivos = [pasta / f"rel-{i:02d}.txt" for i in range(12)]
        for a in arquivos:
            a.write_text("x")
        self.recentes(*arquivos)
        self.assertEqual(len(ab.buscar("rel")), 8)
        self.assertEqual(len(ab.buscar("rel", limite_arquivos=3)), 3)
        self.assertEqual(len(ab.buscar("rel", limite_arquivos=30)), 12)

    def test_pastas_e_arquivos_no_mesmo_resultado_com_limites_separados(self):
        pasta = self.home / "Documentos"
        arquivos = [pasta / f"projeto-{i}.txt" for i in range(4)]
        for a in arquivos:
            a.write_text("x")
        for i in range(4):
            (self.home / f"projeto-pasta-{i}").mkdir()
        self.recentes(*arquivos)
        achados = ab.buscar("projeto", pastas=True, limite_arquivos=2, limite_pastas=3)
        self.assertEqual(sorted(a["tipo"] for a in achados), ["arquivo", "arquivo", "pasta", "pasta", "pasta"])


class TestBuscaProfunda(Cenario):
    def test_sem_fd_varre_em_largura_e_pula_node_modules_e_ocultas(self):
        achados = ab.buscar("clippit", pastas=True, profundo=True)
        achou = self.caminhos(achados)
        self.assertIn(str(self.home / "projetos" / "clippit"), achou)
        self.assertIn(str(self.fora / "clippit"), achou)
        self.assertNotIn(str(self.home / "projetos" / "node_modules" / "clippit-lib"), achou)
        self.assertFalse(any("/.oculta/" in c for c in achou))

    def test_profundo_acha_arquivo_fundo(self):
        fundo = self.home / "projetos" / "clippit" / "src" / "planilha-secreta.ods"
        fundo.write_text("x")
        self.assertEqual(self.caminhos(ab.buscar("planilha secreta", profundo=True)), [str(fundo)])
        self.assertEqual(ab.buscar("planilha secreta"), [])

    def test_profundo_so_devolve_o_que_a_busca_lenta_achou(self):
        fora_de_tudo = self.raiz / "outro" / "so-recente.txt"
        fora_de_tudo.parent.mkdir()
        fora_de_tudo.write_text("x")
        self.recentes(fora_de_tudo)
        self.assertEqual(self.caminhos(ab.buscar("so-recente")), [str(fora_de_tudo)])
        self.assertEqual(ab.buscar("so-recente", profundo=True), [])
        # o Tracker também fica de fora da busca profunda (ela só mostra o que a varredura achou)
        self.tracker(fora_de_tudo)
        self.assertEqual(self.caminhos(ab.buscar("so-recente")), [str(fora_de_tudo)])
        self.assertEqual(ab.buscar("so-recente", profundo=True), [])

    def test_profundo_usa_fd_quando_existe(self):
        log = self.fd(self.home / "projetos" / "clippit", str(self.fora / "clippit") + "/")
        achados = ab.buscar("clippit", pastas=True, profundo=True)
        self.assertEqual(self.caminhos(achados), [str(self.fora / "clippit"), str(self.home / "projetos" / "clippit")])
        args = log.read_text(encoding="utf-8").splitlines()
        self.assertIn("--ignore-case", args)
        self.assertIn("--max-depth", args)
        self.assertEqual(args[args.index("--max-results") + 1], "180")
        self.assertEqual(args[args.index("--threads") + 1], "2")
        for pasta_pesada in ("node_modules", ".git"):
            self.assertEqual(args[args.index(pasta_pesada) - 1], "--exclude")
        separador = args.index("--")
        self.assertTrue(re.search(args[separador + 1], "Clippit", re.IGNORECASE))
        self.assertEqual(set(args[separador + 2:]), {str(self.home), str(self.fora)})

    def test_fd_com_varias_palavras_busca_a_maior_e_o_resto_filtra_depois(self):
        log = self.fd(self.home / "Documentos" / "Relatório Anual.pdf", self.home / "Documentos" / "Relatório Mensal.pdf")
        achados = ab.buscar("anual relatorio", profundo=True)
        self.assertEqual(self.caminhos(achados), [str(self.pdf)])
        args = log.read_text(encoding="utf-8").splitlines()
        self.assertTrue(re.search(args[args.index("--") + 1], "RELATÓRIO", re.IGNORECASE))

    def test_fd_que_falha_cai_na_varredura(self):
        self.fd(self.home / "nada", codigo=2)
        achados = ab.buscar("clippit", pastas=True, profundo=True)
        self.assertIn(str(self.home / "projetos" / "clippit"), self.caminhos(achados))

    def test_fd_que_acha_arquivo_que_nao_existe_mais_nao_aparece(self):
        self.fd(self.home / "Documentos" / "fantasma.pdf", self.pdf)
        self.assertEqual(self.caminhos(ab.buscar("pdf", profundo=True)), [str(self.pdf)])


class TestLinhaDeComando(Cenario):
    def rodar(self, *args, env_extra=None):
        env = {**self.ambiente, "LANG": "C.UTF-8", **(env_extra or {})}
        r = subprocess.run([sys.executable, str(BUSCA), "arquivos", *args], capture_output=True, text=True, env=env,
                           timeout=60)
        self.assertEqual(r.returncode, 0, r.stderr)
        return json.loads(r.stdout)

    def test_sem_opcoes_so_arquivos_com_os_campos_que_o_chat_usa(self):
        self.tracker(self.pdf, self.fora / "clippit")
        achados = self.rodar("relatorio")
        self.assertEqual([a["nome"] for a in achados], ["Relatório Anual.pdf"])
        for chave in ("uri", "nome", "pasta"):  # o que a menção @ do chat lê
            self.assertIn(chave, achados[0])
        self.assertEqual(achados[0]["tipo"], "arquivo")

    def test_opcoes_podem_vir_em_qualquer_lugar_e_nao_entram_na_consulta(self):
        antes = self.rodar("--pastas", "clippit")
        depois = self.rodar("clippit", "--pastas")
        self.assertEqual(antes, depois)
        self.assertEqual([a["nome"] for a in antes], ["clippit", "clippit-docs"])
        self.assertTrue(all(a["tipo"] == "pasta" for a in antes))

    def test_profundo_pela_linha_de_comando(self):
        achados = self.rodar("clippit", "--pastas", "--profundo")
        self.assertIn(str(self.home / "projetos" / "clippit"), self.caminhos(achados))

    def test_consulta_vazia_ou_curta_devolve_lista_vazia(self):
        for args in ((), ("a",), ("--pastas",), ("--profundo",), ("--pastas", "--profundo")):
            self.assertEqual(self.rodar(*args), [], args)

    def test_palavras_soltas_viram_uma_consulta_so(self):
        self.recentes(self.pdf)
        self.assertEqual([a["nome"] for a in self.rodar("relatorio", "anual")], ["Relatório Anual.pdf"])


if __name__ == "__main__":
    unittest.main()
