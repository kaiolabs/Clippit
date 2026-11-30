#!/usr/bin/env -S python3 -I
"""Testes da CLI clippit-cofre e do módulo cofre."""

import importlib.util
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

from tests.test_daemon_cofre_falso import DaemonCofreFalso

ROOT = Path(__file__).resolve().parents[1]
COFRE = ROOT / "clippit-cofre"


def rodar_cofre(env, args, entrada: bytes = b"") -> tuple[dict | list, str, int]:
    proc = subprocess.run(
        [sys.executable, "-I", str(COFRE), *args],
        input=entrada,
        capture_output=True,
        env=env,
        timeout=30,
    )
    saida = proc.stdout.decode("utf-8").strip()
    linhas = saida.splitlines()
    self_last = linhas[-1] if linhas else ""
    try:
        dados = json.loads(self_last)
    except json.JSONDecodeError:
        dados = {"_bruto": saida}
    return dados, proc.stderr.decode("utf-8"), proc.returncode


class TestCofreCli(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.daemon = DaemonCofreFalso()
        self.sock = self.daemon.iniciar()
        self.env = {
            **os.environ,
            "CLIPPIT_TESTE_ISOLADO": "1",
            "CLIPPIT_IPC_PATH": self.sock,
            "CLIPPIT_DATA_DIR": self.tmp.name,
            "XDG_DATA_HOME": self.tmp.name,
        }
        self.senha = "minha-senha-forte"

    def tearDown(self):
        self.daemon.parar()
        self.tmp.cleanup()

    def test_isolado_sem_ipc_recusa(self):
        env = {k: v for k, v in self.env.items() if k != "CLIPPIT_IPC_PATH"}
        dados, err, code = rodar_cofre(env, ["estado"])
        self.assertEqual(code, 0)
        self.assertEqual(dados["erro"]["codigo"], "bad_request")
        self.assertNotIn(self.senha, err)

    def test_daemon_demorou_resposta_io(self):
        from clippit_ia import cofre

        self.daemon._atraso_leitura_s = 0.3
        self.addCleanup(setattr, self.daemon, "_atraso_leitura_s", 0.0)
        with mock.patch.dict(
            os.environ, {"CLIPPIT_TESTE_ISOLADO": "1", "CLIPPIT_IPC_PATH": self.sock}
        ):
            with mock.patch.object(cofre, "_LER_S", 0.05):
                with self.assertRaises(cofre.ErroCli) as ctx:
                    cofre.enviar_ipc("VaultStatus")
        self.assertEqual(ctx.exception.codigo, "io")
        self.assertIn("demorou", ctx.exception.mensagem)

    def test_nao_manda_nada_ao_socket_de_outro_usuario(self):
        from clippit_ia import cofre

        # O nome do socket é abstrato: quem o ocupou antes do daemon não pode receber a senha. Não dá para subir
        # um servidor de outro usuário num teste, então o "eu" do cliente é que muda.
        with mock.patch.dict(
            os.environ, {"CLIPPIT_TESTE_ISOLADO": "1", "CLIPPIT_IPC_PATH": self.sock}
        ):
            with mock.patch.object(cofre.os, "geteuid", return_value=os.geteuid() + 1):
                with self.assertRaises(cofre.ErroCli) as ctx:
                    cofre.enviar_ipc({"VaultUnlock": {"passphrase": "senha-que-nao-pode-sair"}})
            self.assertIn("não enviei nada", ctx.exception.mensagem)
            # O socket verdadeiro (do mesmo usuário) segue atendendo, e só este pedido chegou até ele.
            cofre.enviar_ipc("VaultStatus")
        self.assertEqual(self.daemon.pedidos, ["VaultStatus"])

    def test_stdin_sem_fim_e_recusado_antes_de_encher_a_memoria(self):
        # Mais que o teto de senhas (64 KiB) e mais que o teto de texto (1 MiB): recusado sem falar com o daemon.
        dados, _, code = rodar_cofre(self.env, ["criar"], b"a" * ((64 << 10) + 1))
        self.assertEqual(code, 0)
        self.assertEqual(dados["erro"]["codigo"], "bad_request")
        self.assertIn("Senha grande demais", dados["erro"]["mensagem"])
        dados, _, _ = rodar_cofre(self.env, ["adicionar"], b"x" * ((1 << 20) + 1))
        self.assertEqual(dados["erro"]["codigo"], "bad_request")
        self.assertIn("1 MiB", dados["erro"]["mensagem"])
        self.assertEqual(self.daemon.pedidos, [])

    def test_texto_no_teto_de_1_mib_chega_ao_daemon(self):
        # Exatamente 1 MiB passa pela conferência da CLI (quem recusa é o limite de 128 KiB do cofre).
        rodar_cofre(self.env, ["criar"], (self.senha + "\n").encode())
        dados, _, _ = rodar_cofre(self.env, ["adicionar"], b"x" * (1 << 20))
        self.assertEqual(dados["erro"]["codigo"], "too_large")

    def test_daemon_offline(self):
        env = {**self.env, "CLIPPIT_IPC_PATH": f"/tmp/clippit-teste-morto-{os.getpid()}.sock"}
        dados, _, code = rodar_cofre(env, ["estado"])
        self.assertEqual(code, 0)
        self.assertEqual(dados["erro"]["codigo"], "daemon_offline")

    def test_criar_destravar_listar_obter(self):
        dados, _, code = rodar_cofre(self.env, ["criar"], (self.senha + "\n").encode())
        self.assertEqual(code, 0)
        self.assertTrue(dados["destravado"])
        texto_secreto = ("sk-" + "x" * 40).encode()
        add, _, _ = rodar_cofre(
            self.env,
            ["adicionar", "--rotulo", "API"],
            texto_secreto,
        )
        iid = add["id"]
        lista, _, _ = rodar_cofre(self.env, ["listar"])
        self.assertEqual(len(lista), 1)
        item, _, _ = rodar_cofre(self.env, ["obter", iid])
        self.assertEqual(item["texto"], texto_secreto.decode())

    def test_senha_nao_em_argv(self):
        segredo = "senha-" + "z" * 12
        proc = subprocess.Popen(
            [sys.executable, "-I", str(COFRE), "criar"],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            env=self.env,
        )
        out, err = proc.communicate((segredo + "\n").encode(), timeout=30)
        self.assertEqual(proc.returncode, 0)
        alvo = f"/proc/{proc.pid}/cmdline"
        if os.path.exists(alvo):
            with open(alvo, "rb") as f:
                cmdline = f.read().decode("utf-8", errors="replace")
            self.assertNotIn(segredo, cmdline)
        self.assertNotIn(segredo, err.decode())
        out = out.decode()
        out = json.loads(out.strip())
        self.assertNotIn(segredo, json.dumps(out))

    def test_stdin_vazio_cria(self):
        dados, _, code = rodar_cofre(self.env, ["criar"], b"")
        self.assertEqual(code, 0)
        self.assertEqual(dados["erro"]["codigo"], "bad_request")

    def test_locked_destravar_travar(self):
        rodar_cofre(self.env, ["criar"], (self.senha + "\n").encode())
        rodar_cofre(self.env, ["travar"])
        dados, _, _ = rodar_cofre(self.env, ["listar"])
        self.assertEqual(dados["erro"]["codigo"], "locked")
        dados, _, _ = rodar_cofre(self.env, ["destravar"], (self.senha + "\n").encode())
        self.assertTrue(dados["destravado"])

    def test_candidatos_relay(self):
        self.daemon.candidatos = [
            {
                "reference": "h99",
                "origin": "historico",
                "chars": 40,
                "preview": "sk••••",
                "reason": "parece chave de API",
            }
        ]
        lista, _, _ = rodar_cofre(self.env, ["candidatos"])
        self.assertEqual(lista[0]["ref"], "h99")
        self.assertEqual(lista[0]["motivo"], "parece chave de API")

    def test_resposta_grande_nao_trava(self):
        rodar_cofre(self.env, ["criar"], (self.senha + "\n").encode())
        self.daemon._lixo_resposta = True
        dados, _, _ = rodar_cofre(self.env, ["listar"])
        self.assertEqual(dados["erro"]["codigo"], "io")
        self.daemon._lixo_resposta = False

    def test_remover_renomear_trocar_senha(self):
        rodar_cofre(self.env, ["criar"], (self.senha + "\n").encode())
        add, _, _ = rodar_cofre(self.env, ["adicionar"], b"texto\n")
        iid = add["id"]
        ok, _, _ = rodar_cofre(self.env, ["renomear", iid, "rotulo-novo"])
        self.assertTrue(ok["ok"])
        ok, _, _ = rodar_cofre(self.env, ["trocar-senha"], (self.senha + "\nnova-senha-ok\n").encode())
        self.assertTrue(ok["ok"])
        ok, _, _ = rodar_cofre(self.env, ["remover", iid])
        self.assertTrue(ok["ok"])


class TestCofreMover(unittest.TestCase):
    def setUp(self):
        from tests.test_busca_historico import load_busca, schema_novo

        self.tmp = tempfile.TemporaryDirectory()
        self.data = self.tmp.name
        self.db = os.path.join(self.data, "history.db")
        # O ambiente do processo volta ao que era ao fim de cada teste (nada de apontar para pastas já apagadas).
        patcher = mock.patch.dict(os.environ, {"CLIPPIT_DATA_DIR": self.data})
        patcher.start()
        self.addCleanup(patcher.stop)
        schema_novo(self.db)
        self.busca = load_busca()
        self.busca.DATA = self.data
        self.busca.DB = self.db
        self.busca.FIXADOS = os.path.join(self.data, "fixados.json")
        self.busca.FIXADOS_DIR = os.path.join(self.data, "fixados")
        self.daemon = DaemonCofreFalso()
        self.sock = self.daemon.iniciar()
        self.env = {
            **os.environ,
            "CLIPPIT_TESTE_ISOLADO": "1",
            "CLIPPIT_IPC_PATH": self.sock,
            "CLIPPIT_DATA_DIR": self.data,
        }
        os.environ["CLIPPIT_TESTE_ISOLADO"] = "1"
        os.environ["CLIPPIT_IPC_PATH"] = self.sock
        self.senha = "senha-mover-ok"

    def tearDown(self):
        self.daemon.parar()
        self.tmp.cleanup()

    def _inserir_historico(self, texto: str) -> int:
        import sqlite3

        con = sqlite3.connect(self.db)
        con.execute(
            "INSERT INTO clipboard_history (content_type, content_text, timestamp) VALUES (?, ?, ?)",
            ("text", texto, "2020-01-01T00:00:00+00:00"),
        )
        eid = con.execute("SELECT last_insert_rowid()").fetchone()[0]
        con.commit()
        con.close()
        return eid

    def test_mover_historico_apaga(self):
        marcador = "MOVER-" + "m" * 30
        eid = self._inserir_historico(marcador)
        rodar_cofre(self.env, ["criar"], (self.senha + "\n").encode())
        dados, _, _ = rodar_cofre(self.env, ["mover", str(eid)])
        self.assertTrue(dados.get("apagado_do_historico"))
        self.assertFalse(self.busca.apagar(eid))

    def test_mover_source_not_removed_in_process(self):
        from clippit_ia import cofre

        marcador = "FALHA-" + "f" * 20
        eid = self._inserir_historico(marcador)
        rodar_cofre(self.env, ["criar"], (self.senha + "\n").encode())
        busca = self.busca

        def falha(_):
            return False

        busca.apagar = falha
        with mock.patch.object(cofre, "_carregar_busca", return_value=busca):
            with self.assertRaises(cofre.ErroCli) as ctx:
                cofre.cmd_mover(str(eid), "")
        self.assertEqual(ctx.exception.codigo, "source_not_removed")
        self.assertIn("id", ctx.exception.extra)

    def test_mover_nao_apaga_se_guardar_falhar(self):
        from clippit_ia import cofre

        texto = "NAOMOVER" + "a" * 20
        eid = self._inserir_historico(texto)
        rodar_cofre(self.env, ["criar"], (self.senha + "\n").encode())
        with mock.patch.object(
            cofre,
            "_adicionar_texto",
            side_effect=cofre.ErroCli("locked", "O cofre está travado."),
        ):
            with mock.patch.object(cofre, "_carregar_busca", return_value=self.busca):
                with self.assertRaises(cofre.ErroCli) as ctx:
                    cofre.cmd_mover(str(eid), "")
        self.assertEqual(ctx.exception.codigo, "locked")
        with self.busca._db() as c:
            n = c.execute("SELECT COUNT(*) FROM clipboard_history WHERE id=?", (eid,)).fetchone()[0]
        self.assertEqual(n, 1)

    def test_mover_apaga_todas_as_copias_do_mesmo_texto(self):
        segredo = "REPETE" + "b" * 25
        e1 = self._inserir_historico(segredo)
        e2 = self._inserir_historico(segredo)
        outro = self._inserir_historico("texto diferente que fica")
        rodar_cofre(self.env, ["criar"], (self.senha + "\n").encode())
        dados, _, _ = rodar_cofre(self.env, ["mover", str(e1)])
        self.assertTrue(dados.get("apagado_do_historico"))
        self.assertFalse(dados.get("duplicado"))
        self.assertEqual(dados.get("copias_apagadas"), 2)
        with self.busca._db() as c:
            ids = [r[0] for r in c.execute("SELECT id FROM clipboard_history ORDER BY id")]
        # As duas linhas iguais saíram; a diferente ficou.
        self.assertEqual(ids, [outro])
        # A segunda linha já não existe: mover de novo diz que não achou, e nada é guardado em dobro.
        dados, _, _ = rodar_cofre(self.env, ["mover", str(e2)])
        self.assertEqual(dados.get("erro", {}).get("codigo"), "not_found")
        lista, _, _ = rodar_cofre(self.env, ["listar"])
        self.assertEqual(len(lista), 1)

    def test_mover_fixado_leva_junto_a_linha_do_historico_de_onde_veio(self):
        segredo = "FIXADO" + "c" * 25
        eid = self._inserir_historico(segredo)
        vizinho = self._inserir_historico("vizinho que fica")
        self.busca._save_pins(
            [
                {"id": "p111", "tipo": "text", "texto": segredo, "origem_id": eid},
                {"id": "p222", "tipo": "text", "texto": "outro fixado que fica", "origem_id": vizinho},
                {"id": "p333", "tipo": "image", "texto": "", "imagem": "", "ocr": segredo},
            ]
        )
        rodar_cofre(self.env, ["criar"], (self.senha + "\n").encode())
        dados, _, _ = rodar_cofre(self.env, ["mover", "p111", "--rotulo", "Chave fixada"])
        self.assertTrue(dados.get("apagado_do_historico"), dados)
        self.assertEqual(dados.get("copias_apagadas"), 2)
        ids_fixados = [p["id"] for p in self.busca._pins()]
        self.assertEqual(ids_fixados, ["p222", "p333"])
        with self.busca._db() as c:
            ids = [r[0] for r in c.execute("SELECT id FROM clipboard_history ORDER BY id")]
        self.assertEqual(ids, [vizinho])
        lista, _, _ = rodar_cofre(self.env, ["listar"])
        self.assertEqual([x["rotulo"] for x in lista], ["Chave fixada"])
        self.assertEqual(lista[0]["origem"], "fixado")

    def test_mover_leva_junto_as_copias_que_so_diferem_nas_pontas(self):
        segredo = "PONTAS" + "g" * 25
        e1 = self._inserir_historico(segredo)
        e2 = self._inserir_historico(segredo + "\n")
        e3 = self._inserir_historico("  " + segredo + "\t ")
        no_meio = self._inserir_historico("uso " + segredo + " no meio de uma frase")
        self.busca._save_pins(
            [
                {"id": "p1", "tipo": "text", "texto": segredo + "\r\n", "origem_id": e2},
                {"id": "p2", "tipo": "text", "texto": "outro fixado que fica", "origem_id": no_meio},
            ]
        )
        rodar_cofre(self.env, ["criar"], (self.senha + "\n").encode())
        dados, _, _ = rodar_cofre(self.env, ["mover", str(e1)])
        self.assertTrue(dados.get("apagado_do_historico"), dados)
        # a escolhida, a com "\n", a com espaços e o fixado com "\r\n"; a frase que só CONTÉM o segredo fica
        self.assertEqual(dados.get("copias_apagadas"), 4)
        with self.busca._db() as c:
            ids = [r[0] for r in c.execute("SELECT id FROM clipboard_history ORDER BY id")]
        self.assertEqual(ids, [no_meio])
        self.assertEqual([p["id"] for p in self.busca._pins()], ["p2"])
        self.assertNotIn(e3, ids)

    def test_mover_texto_ja_no_cofre_nao_duplica_mas_apaga_as_copias(self):
        segredo = "JACOFRE" + "d" * 25
        rodar_cofre(self.env, ["criar"], (self.senha + "\n").encode())
        rodar_cofre(self.env, ["adicionar", "--rotulo", "Antigo"], segredo.encode())
        eid = self._inserir_historico(segredo)
        dados, _, _ = rodar_cofre(self.env, ["mover", str(eid)])
        self.assertTrue(dados.get("duplicado"))
        self.assertTrue(dados.get("apagado_do_historico"))
        with self.busca._db() as c:
            n = c.execute("SELECT COUNT(*) FROM clipboard_history").fetchone()[0]
        self.assertEqual(n, 0)
        lista, _, _ = rodar_cofre(self.env, ["listar"])
        self.assertEqual(len(lista), 1)

    def test_mover_uma_copia_que_nao_apaga_vira_source_not_removed(self):
        from clippit_ia import cofre

        segredo = "PARCIAL" + "e" * 25
        e1 = self._inserir_historico(segredo)
        e2 = self._inserir_historico(segredo)
        rodar_cofre(self.env, ["criar"], (self.senha + "\n").encode())
        busca = self.busca
        original = busca.apagar

        def apaga_so_a_primeira(id_):
            return original(id_) if str(id_) == str(e1) else False

        busca.apagar = apaga_so_a_primeira
        with mock.patch.object(cofre, "_carregar_busca", return_value=busca):
            with self.assertRaises(cofre.ErroCli) as ctx:
                cofre.cmd_mover(str(e1), "")
        self.assertEqual(ctx.exception.codigo, "source_not_removed")
        self.assertIn("id", ctx.exception.extra)
        with busca._db() as c:
            restantes = [r[0] for r in c.execute("SELECT id FROM clipboard_history")]
        self.assertEqual(restantes, [e2])

    def test_mover_imagem_bad_request(self):
        import sqlite3

        con = sqlite3.connect(self.db)
        con.execute(
            "INSERT INTO clipboard_history (content_type, content_text, timestamp) VALUES (?, ?, ?)",
            ("image", "", "2020-01-01T00:00:00+00:00"),
        )
        eid = con.execute("SELECT last_insert_rowid()").fetchone()[0]
        con.commit()
        con.close()
        rodar_cofre(self.env, ["criar"], (self.senha + "\n").encode())
        dados, _, _ = rodar_cofre(self.env, ["mover", f"h{eid}"])
        self.assertEqual(dados["erro"]["codigo"], "bad_request")