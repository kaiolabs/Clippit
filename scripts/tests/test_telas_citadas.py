"""As mensagens do backend que mandam a pessoa a uma tela das Configurações usam os nomes que o painel mostra.

Os nomes ficam em `dash.nav.*`, em crates/clippit-core/locales/dashboard/nav.pt.yml. Quando uma tela muda de nome ou de
lugar e uma mensagem continua citando o nome velho, a pessoa procura uma tela que não existe: foi o que aconteceu com
"Provedores de IA" na reforma do painel. Este teste lê os caminhos "Configurações → A → B" escritos em
`scripts/clippit_ia/` e em `scripts/clippit-correct` e confere cada nome contra o dicionário do painel.
"""

import os
import re
import unittest

RAIZ = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
NAV = os.path.join(RAIZ, "crates", "clippit-core", "locales", "dashboard", "nav.pt.yml")

# "Configurações → Inteligência artificial → Nuvem e assinaturas" (ou com "->"). O último nome termina no ponto, no
# fecha-parêntese, nas aspas ou no fim da linha.
_CAMINHO = re.compile(r"""Configurações\s*(?:→|->)\s*([^"'\n).]+)""")
_SETA = re.compile(r"\s*(?:→|->)\s*")


def _nomes_do_painel():
    with open(NAV, encoding="utf-8") as f:
        return set(re.findall(r'^\s+\w+:\s*"([^"]+)"\s*$', f.read(), re.M))


def _fontes():
    pasta = os.path.join(RAIZ, "scripts", "clippit_ia")
    for raiz, _, arquivos in os.walk(pasta):
        for nome in sorted(arquivos):
            if nome.endswith(".py"):
                yield os.path.join(raiz, nome)
    yield os.path.join(RAIZ, "scripts", "clippit-correct")


class TelasCitadasTest(unittest.TestCase):
    def test_nomes_de_tela_existem_no_painel(self):
        if not os.path.exists(NAV):
            self.skipTest("o código do painel não está junto")
        nomes = _nomes_do_painel()
        self.assertIn("Inteligência artificial", nomes)  # o dicionário foi lido de verdade
        achados = []
        for caminho in _fontes():
            with open(caminho, encoding="utf-8") as f:
                for n, linha in enumerate(f, 1):
                    for trecho in _CAMINHO.findall(linha):
                        achados.append((os.path.relpath(caminho, RAIZ), n, _SETA.split(trecho.strip())))
        self.assertGreaterEqual(len(achados), 10, "o teste deixou de achar as mensagens que citam uma tela")
        for arquivo, n, telas in achados:
            for tela in telas:
                self.assertIn(tela, nomes, f'{arquivo}:{n} cita a tela "{tela}", que o painel não tem')


if __name__ == "__main__":
    unittest.main()
