import json
import os
import tempfile
import unittest

from clippit_ia import projetos
from clippit_ia.agente import acesso as agente_acesso


class ProjetosTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.home = os.path.join(self.tmp.name, "home")
        self.app = os.path.join(self.home, "app")
        self.app2 = os.path.join(self.home, "app2")
        os.makedirs(self.app)
        os.makedirs(self.app2)

    def _gravar(self, conteudo):
        caminho = projetos.caminho_arquivo(self.tmp.name)
        with open(caminho, "w", encoding="utf-8") as f:
            json.dump(conteudo, f)

    def test_carregar_tolerante(self):
        self.assertEqual(projetos.carregar(self.tmp.name, home=self.home), [])
        self._gravar({"projetos": "lixo"})
        self.assertEqual(projetos.carregar(self.tmp.name, home=self.home), [])

    def test_validacao_e_duplicado(self):
        self._gravar({
            "projetos": [
                {"caminho": self.app, "nome": "Meu App", "acesso": "automatico", "esforco": "high",
                 "modelo": "cli-codex:gpt-5", "instrucoes": "Olá\n\tok"},
                {"caminho": self.app, "nome": "dup"},
                {"caminho": "relativo"},
                {"caminho": "/nao-existe-xyz"},
            ]
        })
        lista = projetos.carregar(self.tmp.name, home=self.home)
        self.assertEqual(len(lista), 1)
        self.assertEqual(lista[0]["nome"], "Meu App")
        self.assertEqual(lista[0]["acesso"], "automatico")
        self.assertEqual(lista[0]["modelo"], "cli-codex:gpt-5")

    def test_proibidos_e_symlink(self):
        self.assertTrue(projetos.proibido(self.home, home=self.home))
        self.assertTrue(projetos.proibido("/etc", home=self.home))
        ssh = os.path.join(self.home, ".ssh")
        os.makedirs(ssh)
        dentro = os.path.join(ssh, "config")
        open(dentro, "w", encoding="utf-8").close()
        self.assertTrue(projetos.proibido(dentro, home=self.home))
        link = os.path.join(self.tmp.name, "link-proj")
        os.symlink(ssh, link)
        self._gravar({"projetos": [{"caminho": link}]})
        self.assertEqual(projetos.carregar(self.tmp.name, home=self.home), [])

    def test_resolver_explicito_e_prefixo(self):
        lista = [{"caminho": self.app, "nome": "a"}, {"caminho": self.app2, "nome": "b"}]
        arq = os.path.join(self.app, "src", "main.py")
        os.makedirs(os.path.dirname(arq))
        open(arq, "w", encoding="utf-8").close()
        faux = os.path.join(self.home, "app-extra")
        os.makedirs(faux)
        self.assertEqual(projetos.resolver(lista, explicito=arq, home=self.home)["nome"], "a")
        self.assertIsNone(projetos.resolver(lista, explicito=faux, home=self.home))
        self.assertIsNone(projetos.resolver(lista, anexos=[{"caminho": faux}], home=self.home))
        self.assertEqual(
            projetos.resolver(lista, anexos=[{"caminho": arq, "tipo": "arquivo"}], home=self.home)["nome"], "a")

    def test_maior_prefixo_sem_confundir_nome(self):
        proj = os.path.join(self.home, "proj")
        projeto = os.path.join(self.home, "projeto")
        os.makedirs(proj)
        os.makedirs(projeto)
        lista = [{"caminho": proj, "nome": "curto"}, {"caminho": projeto, "nome": "longo"}]
        dentro = os.path.join(projeto, "x.txt")
        open(dentro, "w", encoding="utf-8").close()
        self.assertEqual(
            projetos.resolver(lista, anexos=[{"caminho": dentro}], home=self.home)["nome"], "longo")

    def test_projetos_um_dentro_do_outro_vale_o_mais_especifico(self):
        pai = os.path.join(self.home, "mono")
        filho = os.path.join(pai, "pacotes", "web")
        os.makedirs(filho)
        arq = os.path.join(filho, "index.ts")
        open(arq, "w", encoding="utf-8").close()
        for ordem in ([{"caminho": pai, "nome": "mono"}, {"caminho": filho, "nome": "web"}],
                      [{"caminho": filho, "nome": "web"}, {"caminho": pai, "nome": "mono"}]):
            with self.subTest(primeiro=ordem[0]["nome"]):
                self.assertEqual(projetos.resolver(ordem, explicito=arq, home=self.home)["nome"], "web")
                self.assertEqual(
                    projetos.resolver(ordem, anexos=[{"caminho": arq}], home=self.home)["nome"], "web")
                self.assertEqual(projetos.resolver(ordem, explicito=pai, home=self.home)["nome"], "mono")

    def test_efetivo_acesso_nao_oferecido(self):
        proj = {"caminho": self.app, "nome": "a", "acesso": "total", "esforco": "low", "modelo": "m", "instrucoes": ""}
        oferecidos = agente_acesso.ids_oferecidos({"agente": {"formato": "codex-app-server",
                                                               "acessos": ["perguntar", "leitura"]}})
        eff = projetos.efetivo(proj, oferecidos)
        self.assertEqual(eff["acesso"], "")
        self.assertEqual(eff["cwd"], self.app)
        proj["acesso"] = "perguntar"
        self.assertEqual(projetos.efetivo(proj, oferecidos)["acesso"], "perguntar")


if __name__ == "__main__":
    unittest.main()