#!/usr/bin/env python3
"""Testa Swift ↔ Rust sem ler clipboard ou dados reais; usa apenas stdlib."""

import argparse
import json
import os
from pathlib import Path
import socket
import stat
import subprocess
import sys
import tempfile
import time


def check(condition, message):
    if not condition:
        raise AssertionError(message)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--daemon", type=Path, required=True)
    parser.add_argument("--probe", type=Path, required=True)
    args = parser.parse_args()
    daemon = args.daemon.resolve(strict=True)
    probe = args.probe.resolve(strict=True)
    # sockaddr_un só comporta 103 bytes no Darwin: TMPDIR pode ser longo demais.
    with tempfile.TemporaryDirectory(prefix="clippit-macos-", dir="/tmp") as root:
        root = Path(root)
        data = root / "data"
        config = root / "config"
        runtime = root / "ipc"
        path = runtime / "daemon.sock"
        check(len(os.fsencode(path)) < 104, "caminho do teste excede sockaddr_un")
        env = dict(
            os.environ,
            CLIPPIT_DATA_DIR=str(data),
            CLIPPIT_CONFIG_DIR=str(config),
            CLIPPIT_IPC_PATH=str(path),
            CLIPPIT_APRENDIZADO=str(root / "aprendizado"),
        )

        def run_probe(*arguments):
            return subprocess.run(
                [str(probe), *arguments], env=env, text=True,
                capture_output=True, timeout=15,
            )

        def request(message):
            with socket.socket(socket.AF_UNIX) as client:
                client.settimeout(5)
                client.connect(str(path))
                client.sendall((json.dumps(message) + "\n").encode())
                return json.loads(client.makefile("rb").readline())

        def start():
            process = subprocess.Popen(
                [str(daemon)], env=env,
                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
            )
            try:
                deadline = time.monotonic() + 10
                while time.monotonic() < deadline:
                    check(process.poll() is None, "daemon encerrou durante inicialização")
                    if path.exists():
                        result = run_probe("--ping")
                        if result.returncode == 0:
                            return process
                    time.sleep(0.05)
                raise AssertionError("daemon não ficou pronto")
            except BaseException:
                process.kill()
                process.wait(timeout=5)
                raise

        process = start()
        try:
            check(run_probe("--ping").stdout.strip() == "daemon ready", "Ping falhou")
            check(run_probe("--history").stdout.strip() == "items: 0", "histórico inicial não está vazio")
            check(stat.S_IMODE(runtime.stat().st_mode) == 0o700, "pasta IPC não é privada")
            check(stat.S_IMODE(path.stat().st_mode) == 0o600, "socket não é privado")
            check(stat.S_IMODE(data.stat().st_mode) == 0o700, "pasta de dados não é privada")
            check((config / "config.toml").is_file(), "configuração saiu do diretório isolado")
            with socket.socket(socket.AF_UNIX) as client:
                client.settimeout(5)
                client.connect(str(path))
                client.sendall(b"not JSON\n")
                response = json.loads(client.makefile("rb").readline())
                check(response == {"Error": {"message": "invalid request"}}, "JSON inválido não foi recusado")
            second = subprocess.run(
                [str(daemon)], env=env, capture_output=True, timeout=10,
            )
            check(second.returncode != 0, "segunda instância ocupou mesmo socket")
            check(run_probe("--ping").returncode == 0, "segunda instância interrompeu primeira")
            snapshot = {
                "text": "Fixture macOS — não contém dados reais",
                "source_app": "com.example.Editor", "sensitive": False, "own": False,
            }
            capture = request({"CaptureClipboard": {"capture": snapshot}})["CaptureResult"]
            check(capture["status"] == "saved", "ingestão não gravou cópia")
            duplicate = request({"CaptureClipboard": {"capture": snapshot}})["CaptureResult"]
            check(duplicate["status"] == "duplicate", "ingestão duplicou cópia")
            for protected in [
                dict(snapshot, sensitive=True),
                dict(snapshot, own=True),
                dict(snapshot, source_app="com.bitwarden.desktop"),
                dict(snapshot, text="sk-012345678901234567890123"),
            ]:
                ignored = request({"CaptureClipboard": {"capture": protected}})["CaptureResult"]
                check(ignored["status"] == "ignored", "cópia sensível passou pelos filtros")
            invalid = request({"CaptureClipboard": {"capture": dict(snapshot, image_path="/private/not-for-capture")}})
            check(invalid == {"Error": {"message": "invalid request"}}, "caminho arbitrário não foi recusado")
            check(run_probe("--history").stdout.strip() == "items: 1", "Swift não leu fixture real do SQLite")
            item = request({"GetEntryData": {"id": capture["id"]}})["EntryDataResponse"]["entry"]
            check(item["content_text"] == snapshot["text"], "conteúdo recuperado divergiu")
            check(request({"DeleteHistoryItem": {"id": capture["id"]}}) == "Ok", "exclusão falhou")
            check(run_probe("--history").stdout.strip() == "items: 0", "exclusão não removeu item")
            check(request({"CaptureClipboard": {"capture": snapshot}})["CaptureResult"]["status"] == "saved", "recaptura explícita falhou")
            process.kill()
            process.wait(timeout=5)
            process = start()
            check(run_probe("--history").stdout.strip() == "items: 1", "reinício perdeu dados")
        finally:
            if process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait(timeout=5)
        check(run_probe("--ping").returncode != 0, "daemon desligado devia ser reportado")
        check(not (config / "corretor.conf").exists(), "backend IA não deveria iniciar")
    print("macOS smoke: Swift ↔ Rust, ingestão/filtros/exclusão, permissões, instância única e reinício OK")


if __name__ == "__main__":
    if sys.platform != "darwin":
        raise SystemExit("Este teste exige macOS.")
    main()
