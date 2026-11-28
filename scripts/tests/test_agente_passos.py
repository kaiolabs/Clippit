import unittest

from clippit_ia.agente import passos


class ComandoLegivelTest(unittest.TestCase):
    def test_tira_o_shell_de_login_que_o_codex_poe_em_volta(self):
        casos = {
            "/usr/bin/zsh -lc 'uname -sr'": "uname -sr",
            "bash -lc \"cd /tmp && ls -la\"": "cd /tmp && ls -la",
            "/bin/sh -c 'echo \"oi mundo\"'": 'echo "oi mundo"',
            "dash -c 'printf oi > /tmp/a.txt'": "printf oi > /tmp/a.txt",
            "  /usr/bin/bash -lc 'ls'  ": "ls",
            "zsh -ic 'git status'": "git status",
        }
        for entrada, esperado in casos.items():
            with self.subTest(entrada=entrada):
                self.assertEqual(passos.comando_legivel(entrada), esperado)

    def test_o_script_de_varias_linhas_continua_inteiro(self):
        self.assertEqual(passos.comando_legivel("bash -lc 'a\nb && c'"), "a\nb && c")

    def test_o_que_nao_e_exatamente_shell_flag_script_fica_como_veio(self):
        casos = [
            "ls -la /tmp",
            "bash script.sh",
            "bash -lc 'a' extra",  # argumento sobrando: não é o embrulho
            "bash -x -c 'ls'",
            "python3 -c 'print(1)'",  # -c de outro programa
            "env FOO=1 bash -lc 'ls'",
            "bash -lc 'aspas abertas",  # shlex não entende: mostra o texto cru
            "bash -lc ''",  # embrulho vazio: não troca o comando por nada
        ]
        for entrada in casos:
            with self.subTest(entrada=entrada):
                self.assertEqual(passos.comando_legivel(entrada), entrada.strip())

    def test_vazio_ou_none(self):
        self.assertEqual(passos.comando_legivel(""), "")
        self.assertEqual(passos.comando_legivel(None), "")


if __name__ == "__main__":
    unittest.main()
