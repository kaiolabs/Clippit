#!/usr/bin/env bash
# Tesseract falso para o teste de fumaça do GNOME (gnome-headless.sh).
#
# Confere que recebeu uma imagem PNG de verdade (a captura da região feita pelo Shell) e anota com que permissão
# ela chegou, para o teste conferir depois; responde sempre com o mesmo texto conhecido.
imagem="${1:-}"
if [ "${2:-}" = "stdout" ]; then
  if [ ! -s "$imagem" ] || [ "$(head -c 4 "$imagem" | tail -c 3)" != "PNG" ]; then
    echo "tesseract falso: isto não é uma imagem PNG: $imagem" >&2
    exit 1
  fi
  if [ -n "${XDG_RUNTIME_DIR:-}" ]; then
    mkdir -p "$XDG_RUNTIME_DIR/clippit-corretor"
    stat -c %a "$imagem" > "$XDG_RUNTIME_DIR/clippit-corretor/ocr-png-modo"
  fi
  printf '%s\n' 'TEXTO OCR TESTE D2'
  exit 0
fi
exit 1
