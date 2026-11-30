#!/usr/bin/env -S python3 -I
"""Daemon falso do cofre para testes (socket abstrato, estado em memória)."""

from __future__ import annotations

import json
import os
import socket
import threading
import time
import uuid


def _resposta_estado(daemon) -> dict:
    itens = len(daemon.itens) if daemon.desbloqueado else None
    trava = None
    if daemon.desbloqueado and daemon.auto_lock_minutes > 0 and daemon.desbloqueado_em:
        restante = daemon.auto_lock_minutes * 60 - (time.time() - daemon.desbloqueado_em)
        trava = max(0, int(restante))
    return {
        "VaultStatusResponse": {
            "exists": daemon.existe,
            "unlocked": daemon.desbloqueado,
            "items": itens,
            "auto_lock_minutes": daemon.auto_lock_minutes,
            "locks_in_secs": trava,
        }
    }


def _erro(code: str, message: str) -> dict:
    return {"VaultError": {"code": code, "message": message}}


class DaemonCofreFalso:
    def __init__(self, caminho: str | None = None):
        self.caminho = caminho or f"/tmp/clippit-teste-cofre-{os.getpid()}-{uuid.uuid4().hex[:8]}.sock"
        self.existe = False
        self.desbloqueado = False
        self.senha = ""
        self.auto_lock_minutes = 5
        self.desbloqueado_em = None
        self.itens: dict[str, dict] = {}
        self._seq = 0
        self._servidor: socket.socket | None = None
        self._thread: threading.Thread | None = None
        self._parar = threading.Event()
        self.candidatos: list[dict] = []
        self._falhar_proximo_lock = False
        self._lixo_resposta = False
        self._atraso_leitura_s = 0.0
        # Todo pedido que chegou inteiro (os testes conferem que nada foi enviado a quem não devia).
        self.pedidos: list[object] = []

    def _novo_id(self) -> str:
        self._seq += 1
        return f"v{self._seq}"

    def _estado(self):
        return _resposta_estado(self)

    def _atender(self, pedido: object) -> object:
        if pedido == "VaultStatus":
            return self._estado()
        if pedido == "VaultLock":
            self.desbloqueado = False
            self.desbloqueado_em = None
            return self._estado()
        if pedido == "VaultList":
            if not self.existe:
                return _erro("no_vault", "Ainda não há cofre.")
            if not self.desbloqueado:
                return _erro("locked", "O cofre está travado.")
            meta = [
                {
                    "id": v["id"],
                    "label": v["label"],
                    "origin": v["origin"],
                    "created_ms": v["created_ms"],
                    "chars": len(v["text"]),
                }
                for v in self.itens.values()
            ]
            return {"VaultItems": {"items": meta}}
        if pedido == "VaultCandidates":
            return {"VaultCandidatesResponse": {"items": self.candidatos}}
        if isinstance(pedido, dict):
            if "VaultCreate" in pedido:
                p = pedido["VaultCreate"]["passphrase"]
                if self.existe:
                    return _erro("vault_exists", "O cofre já existe.")
                if len(p) < 8:
                    return _erro("weak_passphrase", "Senha fraca: use pelo menos 8 caracteres.")
                self.existe = True
                self.senha = p
                self.desbloqueado = True
                self.desbloqueado_em = time.time()
                return self._estado()
            if "VaultUnlock" in pedido:
                p = pedido["VaultUnlock"]["passphrase"]
                if not self.existe:
                    return _erro("no_vault", "Ainda não há cofre.")
                if self._falhar_proximo_lock:
                    self._falhar_proximo_lock = False
                    return _erro("rate_limited", "Muitas tentativas; aguarde.")
                if p != self.senha:
                    return _erro("wrong_passphrase", "Senha incorreta.")
                self.desbloqueado = True
                self.desbloqueado_em = time.time()
                return self._estado()
            if "VaultGet" in pedido:
                iid = pedido["VaultGet"]["id"]
                if not self.desbloqueado:
                    return _erro("locked", "O cofre está travado.")
                item = self.itens.get(iid)
                if not item:
                    return _erro("not_found", "Item não encontrado.")
                return {
                    "VaultItem": {
                        "id": iid,
                        "label": item["label"],
                        "text": item["text"],
                    }
                }
            if "VaultAddText" in pedido:
                if not self.desbloqueado:
                    return _erro("locked", "O cofre está travado.")
                body = pedido["VaultAddText"]
                texto = body.get("text", "")
                if len(texto.encode("utf-8")) > 128 * 1024:
                    return _erro("too_large", "Texto grande demais.")
                for item in self.itens.values():
                    if item["text"] == texto:
                        return {"VaultAdded": {"id": item["id"], "duplicate": True}}
                if len(self.itens) >= 500:
                    return _erro("vault_full", "Cofre cheio.")
                iid = self._novo_id()
                self.itens[iid] = {
                    "id": iid,
                    "label": body.get("label", ""),
                    "origin": body.get("origin", "manual"),
                    "text": texto,
                    "created_ms": int(time.time() * 1000),
                }
                return {"VaultAdded": {"id": iid, "duplicate": False}}
            if "VaultRemove" in pedido:
                iid = pedido["VaultRemove"]["id"]
                if not self.desbloqueado:
                    return _erro("locked", "O cofre está travado.")
                if iid not in self.itens:
                    return _erro("not_found", "Item não encontrado.")
                del self.itens[iid]
                return "VaultDone"
            if "VaultRename" in pedido:
                iid = pedido["VaultRename"]["id"]
                if not self.desbloqueado:
                    return _erro("locked", "O cofre está travado.")
                if iid not in self.itens:
                    return _erro("not_found", "Item não encontrado.")
                self.itens[iid]["label"] = pedido["VaultRename"]["label"]
                return "VaultDone"
            if "VaultChangePassphrase" in pedido:
                corpo = pedido["VaultChangePassphrase"]
                if corpo.get("current") != self.senha:
                    return _erro("wrong_passphrase", "Senha atual incorreta.")
                if len(corpo.get("new", "")) < 8:
                    return _erro("weak_passphrase", "Senha fraca.")
                self.senha = corpo["new"]
                return "VaultDone"
            if "VaultExport" in pedido:
                return "VaultDone"
            if "VaultImport" in pedido:
                return {"VaultImported": {"added": 1, "skipped": 0}}
        return _erro("bad_request", "Pedido desconhecido.")

    def _loop_cliente(self, conn: socket.socket) -> None:
        try:
            buf = b""
            while not buf.endswith(b"\n"):
                pedaco = conn.recv(65536)
                if not pedaco:
                    return
                buf += pedaco
            pedido = json.loads(buf.decode("utf-8").strip())
            self.pedidos.append(pedido)
            if self._lixo_resposta:
                conn.sendall(b"isto-nao-e-json\n")
                return
            resposta = self._atender(pedido)
            if self._atraso_leitura_s > 0:
                time.sleep(self._atraso_leitura_s)
            conn.sendall((json.dumps(resposta, ensure_ascii=False) + "\n").encode("utf-8"))
        except (BrokenPipeError, ConnectionResetError):
            # O cliente desistiu antes da resposta (é o que o teste de timeout provoca): não é erro do falso.
            pass
        finally:
            conn.close()

    def _servir(self) -> None:
        assert self._servidor is not None
        self._servidor.listen(8)
        while not self._parar.is_set():
            try:
                self._servidor.settimeout(0.5)
                conn, _ = self._servidor.accept()
            except TimeoutError:
                continue
            except OSError:
                break
            threading.Thread(target=self._loop_cliente, args=(conn,), daemon=True).start()

    def iniciar(self) -> str:
        self._servidor = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self._servidor.bind("\0" + self.caminho)
        self._parar.clear()
        self._thread = threading.Thread(target=self._servir, daemon=True)
        self._thread.start()
        return self.caminho

    def parar(self) -> None:
        self._parar.set()
        if self._servidor:
            try:
                self._servidor.close()
            except OSError:
                pass
        if self._thread:
            self._thread.join(timeout=2)