#!/usr/bin/env python3
"""pw-record de mentira para o teste de fumaça do GNOME (gnome-headless.sh): sem microfone.

Grava um WAV vazio (com as permissões padrão do processo, como o pw-record de verdade) e espera o SIGINT.

Se existir `<XDG_RUNTIME_DIR>/clippit-corretor/pw-record-teimoso`, finge o gravador travado: ignora SIGINT e SIGTERM
(só o SIGKILL encerra). Serve para provar que o ditado não fica preso esperando um gravador que não obedece.

É Python (e não shell) de propósito: um script shell herdaria o SIGINT ignorado de um Shell iniciado em segundo
plano e não conseguiria tratá-lo (`trap` não vale para sinal ignorado na entrada).
"""

import os
import signal
import sys
import time

WAV_VAZIO = (
    b"RIFF$\x00\x00\x00WAVEfmt \x10\x00\x00\x00\x01\x00\x01\x00\x80>\x00\x00\x00}\x00\x00\x02\x00\x10\x00"
    b"data\x00\x00\x00\x00"
)


def main(argv):
    arquivo = None
    i = 0
    while i < len(argv):
        if argv[i] in ("--rate", "--channels", "--format"):
            i += 2
            continue
        arquivo = argv[i]
        i += 1
    if not arquivo:
        return 1

    os.umask(0o022)
    os.makedirs(os.path.dirname(arquivo), mode=0o700, exist_ok=True)
    with open(arquivo, "wb") as f:
        f.write(WAV_VAZIO)

    teimoso = os.path.join(os.environ.get("XDG_RUNTIME_DIR", ""), "clippit-corretor", "pw-record-teimoso")
    if os.path.exists(teimoso):
        signal.signal(signal.SIGINT, signal.SIG_IGN)
        signal.signal(signal.SIGTERM, signal.SIG_IGN)
    else:
        signal.signal(signal.SIGINT, lambda *_: sys.exit(0))
        signal.signal(signal.SIGTERM, lambda *_: sys.exit(0))
    while True:
        time.sleep(3600)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
