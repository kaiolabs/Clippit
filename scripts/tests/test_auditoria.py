"""Testes do registro de atividade (contrato C9)."""

import json
import os
import shutil
import stat
import tempfile
import threading
import time
import unittest
from unittest import mock

from clippit_ia import auditoria


class AuditoriaTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="c3-aud-")
        self.conf = os.path.join(self.tmp, "config", "clippit")
        os.makedirs(self.conf, exist_ok=True)
        self._env = {
            "CLIPPIT_DATA_DIR": self.tmp,
            "XDG_CONFIG_HOME": os.path.join(self.tmp, "config"),
        }
        self._prev = {k: os.environ.get(k) for k in self._env}
        os.environ.update(self._env)
        auditoria._CFG_CACHE.clear()

    def tearDown(self):
        for k, v in self._prev.items():
            if v is None:
                os.environ.pop(k, None)
            else:
                os.environ[k] = v
        auditoria._CFG_CACHE.clear()
        shutil.rmtree(self.tmp, ignore_errors=True)

    def _conf(self, **kv):
        with open(os.path.join(self.conf, "corretor.conf"), "w", encoding="utf-8") as f:
            for k, v in kv.items():
                f.write(f"{k} = {v}\n")

    def test_registrar_listar_limpar(self):
        eid = auditoria.registrar("chat", "volume", "Volume 50%", dados_dir=self.tmp)
        self.assertTrue(eid)
        itens = auditoria.listar(dados_dir=self.tmp)
        self.assertEqual(itens[0]["id"], eid)
        n = auditoria.limpar(dados_dir=self.tmp)
        self.assertEqual(n, 1)
        self.assertEqual(auditoria.listar(dados_dir=self.tmp), [])

    def test_permissoes(self):
        auditoria.registrar("chat", "nota", "Criou nota", dados_dir=self.tmp)
        d = os.path.join(self.tmp, "atividade")
        f = os.path.join(d, "registro.jsonl")
        self.assertEqual(stat.S_IMODE(os.stat(d).st_mode), 0o700)
        self.assertEqual(stat.S_IMODE(os.stat(f).st_mode), 0o600)

    def test_registro_desligado(self):
        self._conf(atividade_registro="false")
        auditoria._CFG_CACHE.clear()
        self.assertIsNone(auditoria.registrar("chat", "x", "y", dados_dir=self.tmp))
        self.assertFalse(os.path.exists(auditoria._arquivo_registro(self.tmp)))

    def test_retencao_dias(self):
        self._conf(atividade_dias="1")
        auditoria._CFG_CACHE.clear()
        path = auditoria._arquivo_registro(self.tmp)
        os.makedirs(os.path.dirname(path), mode=0o700, exist_ok=True)
        velho = int(time.time() * 1000) - 3 * 86_400_000
        with open(path, "w", encoding="utf-8") as f:
            f.write(json.dumps({"id": "aaa", "ts_ms": velho, "acao": "x", "resumo": "velho",
                                "ok": True, "desfeito": False, "desfazer": None}) + "\n")
        auditoria.registrar("chat", "novo", "agora", dados_dir=self.tmp)
        ids = {e["id"] for e in auditoria._ler_entradas(path)}
        self.assertNotIn("aaa", ids)

    def test_concorrencia(self):
        erros = []

        def worker():
            try:
                for _ in range(20):
                    auditoria.registrar("chat", "t", f"n{_}", dados_dir=self.tmp)
            except Exception as e:
                erros.append(e)

        threads = [threading.Thread(target=worker) for _ in range(4)]
        for t in threads:
            t.start()
        for t in threads:
            t.join()
        self.assertEqual(erros, [])
        self.assertGreaterEqual(len(auditoria.listar(200, dados_dir=self.tmp)), 20)

    def test_linha_corrompida(self):
        path = auditoria._arquivo_registro(self.tmp)
        os.makedirs(os.path.dirname(path), mode=0o700, exist_ok=True)
        with open(path, "w", encoding="utf-8") as f:
            f.write("{isto não é json\n")
            f.write(json.dumps({"id": "ok1", "ts_ms": 1, "acao": "a", "resumo": "b",
                                "ok": True, "desfeito": False, "desfazer": None}) + "\n")
        self.assertEqual(auditoria.listar(dados_dir=self.tmp)[0]["id"], "ok1")

    def test_redacao_segredos(self):
        marcador = "xyz" + "secret" + "marker"
        senha = "sen" + "ha" + "=" + "abc"
        eid = auditoria.registrar("chat", "comando", f"rodou {senha} e {marcador}", dados_dir=self.tmp)
        ent = auditoria.listar(dados_dir=self.tmp)[0]
        self.assertNotIn("abc", ent["resumo"])
        self.assertIn("…", ent["resumo"])
        self.assertEqual(eid, ent["id"])

    def test_desfazer_mover_feliz(self):
        base = os.path.join(self.tmp, "mv")
        src_dir = os.path.join(base, "src")
        dst_dir = os.path.join(base, "dst")
        os.makedirs(src_dir, mode=0o700)
        os.makedirs(dst_dir, mode=0o700)
        orig = os.path.join(src_dir, "a.txt")
        dest = os.path.join(dst_dir, "a.txt")
        with open(orig, "w", encoding="utf-8") as f:
            f.write("oi")
        st = os.stat(orig)
        os.rename(orig, dest)
        eid = auditoria.registrar(
            "chat", "mover_arquivos", "moveu",
            desfazer={"tipo": "mover", "pares": [[dest, orig, st.st_size, st.st_mtime]]},
            dados_dir=self.tmp,
        )
        r = auditoria.desfazer(eid, dados_dir=self.tmp)
        self.assertTrue(r["ok"], r["mensagem"])
        self.assertTrue(os.path.exists(orig))
        self.assertFalse(os.path.exists(dest))

    def test_desfazer_destino_alterado(self):
        base = os.path.join(self.tmp, "mv2")
        orig = os.path.join(base, "src", "b.txt")
        dest = os.path.join(base, "dst", "b.txt")
        os.makedirs(os.path.dirname(orig), exist_ok=True)
        os.makedirs(os.path.dirname(dest), exist_ok=True)
        with open(orig, "w") as f:
            f.write("x")
        st = os.stat(orig)
        os.rename(orig, dest)
        with open(dest, "a") as f:
            f.write("y")
        eid = auditoria.registrar(
            "chat", "mover", "x",
            desfazer={"tipo": "mover", "pares": [[dest, orig, st.st_size, st.st_mtime]]},
            dados_dir=self.tmp,
        )
        r = auditoria.desfazer(eid, dados_dir=self.tmp)
        self.assertFalse(r["ok"])

    def test_desfazer_origem_ocupada(self):
        base = os.path.join(self.tmp, "mv3")
        orig = os.path.join(base, "a.txt")
        dest = os.path.join(base, "sub", "a.txt")
        os.makedirs(os.path.dirname(dest), exist_ok=True)
        with open(orig, "w") as f:
            f.write("1")
        st = os.stat(orig)
        os.rename(orig, dest)
        with open(orig, "w") as f:
            f.write("outro")
        eid = auditoria.registrar(
            "chat", "mover", "x",
            desfazer={"tipo": "mover", "pares": [[dest, orig, st.st_size, st.st_mtime]]},
            dados_dir=self.tmp,
        )
        r = auditoria.desfazer(eid, dados_dir=self.tmp)
        self.assertFalse(r["ok"])
        self.assertIn("ocupada", r["mensagem"])

    def test_desfazer_duas_vezes(self):
        base = os.path.join(self.tmp, "mv4")
        os.makedirs(base, exist_ok=True)
        orig = os.path.join(base, "a.txt")
        dest = os.path.join(base, "b.txt")
        with open(orig, "w") as f:
            f.write("z")
        st = os.stat(orig)
        os.rename(orig, dest)
        eid = auditoria.registrar(
            "chat", "mover", "x",
            desfazer={"tipo": "mover", "pares": [[dest, orig, st.st_size, st.st_mtime]]},
            dados_dir=self.tmp,
        )
        self.assertTrue(auditoria.desfazer(eid, dados_dir=self.tmp)["ok"])
        r2 = auditoria.desfazer(eid, dados_dir=self.tmp)
        self.assertTrue(r2["ok"])
        self.assertIn("Já estava", r2["mensagem"])

    def test_desfazer_recria_pasta(self):
        base = os.path.join(self.tmp, "mv5")
        orig = os.path.join(base, "deep", "a.txt")
        dest = os.path.join(base, "out", "a.txt")
        os.makedirs(os.path.dirname(orig), exist_ok=True)
        os.makedirs(os.path.dirname(dest), exist_ok=True)
        with open(orig, "w") as f:
            f.write("q")
        st = os.stat(orig)
        os.rename(orig, dest)
        os.removedirs(os.path.dirname(orig))
        eid = auditoria.registrar(
            "chat", "mover", "x",
            desfazer={"tipo": "mover", "pares": [[dest, orig, st.st_size, st.st_mtime]]},
            dados_dir=self.tmp,
        )
        r = auditoria.desfazer(eid, dados_dir=self.tmp)
        self.assertTrue(r["ok"])
        self.assertTrue(os.path.isdir(os.path.dirname(orig)))

    def test_desfazer_nota(self):
        notas = os.path.join(self.tmp, "notas.json")
        with open(notas, "w", encoding="utf-8") as f:
            json.dump([{"id": 7, "quando": 1, "texto": "x"}], f)
        eid = auditoria.registrar("chat", "nota", "n", desfazer={"tipo": "nota", "id": "7"}, dados_dir=self.tmp)
        self.assertTrue(auditoria.desfazer(eid, dados_dir=self.tmp)["ok"])
        with open(notas, encoding="utf-8") as f:
            self.assertEqual(json.load(f), [])

    def _comandos_do_desfazer(self, meta):
        """Roda o desfazer com o subprocess trocado e devolve (resposta, comandos chamados)."""
        eid = auditoria.registrar("chat", meta["tipo"], "x", desfazer=meta, dados_dir=self.tmp)
        with mock.patch("subprocess.run") as run:
            r = auditoria.desfazer(eid, dados_dir=self.tmp)
        return eid, r, [c.args[0] for c in run.call_args_list]

    def test_desfazer_volume_restaura_o_valor_anterior(self):
        eid, r, cmds = self._comandos_do_desfazer({"tipo": "volume", "valor": "40%"})
        self.assertTrue(r["ok"])
        self.assertIn(["wpctl", "set-volume", "-l", "1.0", "@DEFAULT_AUDIO_SINK@", "40%"], cmds)
        self.assertIn(["wpctl", "set-mute", "@DEFAULT_AUDIO_SINK@", "0"], cmds)
        # depois de desfeito, não roda de novo
        with mock.patch("subprocess.run") as run:
            self.assertTrue(auditoria.desfazer(eid, dados_dir=self.tmp)["ok"])
        run.assert_not_called()

    def test_desfazer_volume_que_estava_mudo_so_muta(self):
        _, r, cmds = self._comandos_do_desfazer({"tipo": "volume", "valor": "30% (mudo)"})
        self.assertTrue(r["ok"])
        self.assertEqual(cmds, [["wpctl", "set-mute", "@DEFAULT_AUDIO_SINK@", "1"]])

    def test_desfazer_volume_desconhecido_nao_finge_que_desfez(self):
        eid, r, cmds = self._comandos_do_desfazer({"tipo": "volume", "valor": "?"})
        self.assertFalse(r["ok"])
        self.assertEqual(cmds, [])
        # continua desfazível: a entrada não foi marcada como desfeita
        self.assertFalse(auditoria.listar(dados_dir=self.tmp)[0]["desfeito"])

    def test_desfazer_brilho_e_energia(self):
        _, r, cmds = self._comandos_do_desfazer({"tipo": "brilho", "valor": 70})
        self.assertTrue(r["ok"])
        self.assertEqual(cmds, [["brightnessctl", "set", "70%"]])
        _, r, cmds = self._comandos_do_desfazer({"tipo": "energia", "perfil": "power-saver"})
        self.assertTrue(r["ok"])
        self.assertEqual(cmds, [["powerprofilesctl", "set", "power-saver"]])

    def test_registrar_nunca_levanta(self):
        with mock.patch("clippit_ia.auditoria._com_trava", side_effect=OSError("falhou")):
            self.assertIsNone(auditoria.registrar("chat", "x", "y", dados_dir=self.tmp))


if __name__ == "__main__":
    unittest.main()