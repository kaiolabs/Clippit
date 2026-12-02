"""O Tesseract e o ImageMagick de mentira dos testes de OCR: respondem o que o teste mandou e anotam como foram
chamados. Só usam comandos internos do `sh` (o PATH do teste pode não ter mais nada)."""

import os
import stat
import tempfile

TESSERACT = """#!/bin/sh
printf '%s\\n' "$*" >> "$FAKE_DIR/tesseract.log"
if [ -f "$FAKE_DIR/erro.txt" ]; then
  while IFS= read -r linha || [ -n "$linha" ]; do printf '%s\\n' "$linha" >&2; done < "$FAKE_DIR/erro.txt"
  exit 1
fi
case " $* " in
  *" tsv "*) arquivo="$FAKE_DIR/saida.tsv" ;;
  *) arquivo="$FAKE_DIR/saida.txt" ;;
esac
while IFS= read -r linha || [ -n "$linha" ]; do printf '%s\\n' "$linha"; done < "$arquivo"
"""

CONVERT = """#!/bin/sh
printf '%s\\n' "$*" >> "$FAKE_DIR/convert.log"
case "$*" in
  *"info:"*) printf '%s' "$FAKE_INFO" ;;
  *)
    [ -n "$FAKE_CONVERT_FALHA" ] && exit 1
    for ultimo; do :; done
    printf '%s' "$FAKE_CONVERT_SAIDA" > "$ultimo" ;;
esac
"""


def tsv(palavras, pagina=(400, 200)):
    """O que o Tesseract escreve com `tsv`: a linha da página e uma linha por palavra.

    `palavras`: `(bloco, paragrafo, linha, esquerda, topo, largura, altura, confianca, texto)`."""
    cabecalho = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext"
    linhas = [cabecalho, "\t".join(["1", "1", "0", "0", "0", "0", "0", "0", str(pagina[0]), str(pagina[1]), "-1", ""])]
    for numero, (bloco, par, linha, esq, topo, larg, alt, conf, texto) in enumerate(palavras, 1):
        linhas.append("\t".join(["5", "1", str(bloco), str(par), str(linha), str(numero), str(esq), str(topo),
                                 str(larg), str(alt), str(conf), texto]))
    return "\n".join(linhas) + "\n"


class Programas:
    """Uma pasta `bin` com um `tesseract` falso (e, se quiser, um `convert` falso) e o ambiente que os usa.

    `texto` é o que o Tesseract escreve sem `tsv`; `saida_tsv`, com `tsv`; `info`, o que o `convert ... info:` diz
    ("0.9 200 100" = média de claridade, largura e altura); `erro`, a mensagem de um Tesseract que falha;
    `saida_convert`, o que o `convert` escreve no arquivo de saída; `convert_falha`, para ele sair com erro."""

    def __init__(self, texto="", saida_tsv="", info="0.9 200 100", com_convert=True, com_tesseract=True, erro=None,
                 saida_convert="", convert_falha=False):
        self._tmp = tempfile.TemporaryDirectory()
        self.pasta = self._tmp.name
        self.bin = os.path.join(self.pasta, "bin")
        os.makedirs(self.bin)
        if com_tesseract:
            self._escrever(os.path.join(self.bin, "tesseract"), TESSERACT)
        if com_convert:
            self._escrever(os.path.join(self.bin, "convert"), CONVERT)
        for nome, conteudo in (("saida.txt", texto), ("saida.tsv", saida_tsv)):
            with open(os.path.join(self.pasta, nome), "w", encoding="utf-8") as f:
                f.write(conteudo)
        if erro:
            with open(os.path.join(self.pasta, "erro.txt"), "w", encoding="utf-8") as f:
                f.write(erro)
        self.ambiente = {"PATH": self.bin, "FAKE_DIR": self.pasta, "FAKE_INFO": info,
                         "FAKE_CONVERT_SAIDA": saida_convert, "FAKE_CONVERT_FALHA": "1" if convert_falha else ""}

    @staticmethod
    def _escrever(caminho, conteudo):
        with open(caminho, "w", encoding="utf-8") as f:
            f.write(conteudo)
        os.chmod(caminho, os.stat(caminho).st_mode | stat.S_IXUSR)

    def chamadas(self, programa):
        """Os argumentos de cada chamada do programa falso, em ordem."""
        try:
            with open(os.path.join(self.pasta, f"{programa}.log"), encoding="utf-8") as f:
                return [linha.rstrip("\n") for linha in f]
        except FileNotFoundError:
            return []

    def limpar(self):
        self._tmp.cleanup()
