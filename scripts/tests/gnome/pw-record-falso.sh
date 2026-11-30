#!/usr/bin/env bash
# pw-record de mentira para testes headless do ditado global (gnome-headless.sh eval).
# Grava um WAV mínimo e fica ouvindo até SIGINT, como o pw-record de verdade.
set -euo pipefail
arquivo=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    --rate|--channels|--format)
      shift 2
      ;;
    *)
      arquivo="$1"
      shift
      ;;
  esac
done
[[ -n "$arquivo" ]] || exit 1
dir="$(dirname "$arquivo")"
mkdir -p "$dir"
chmod 700 "$dir" 2>/dev/null || true
# Cabeçalho WAV vazio (44 bytes) — basta para o fluxo de transcrição falso.
printf 'RIFF$\x00\x00\x00WAVEfmt \x10\x00\x00\x00\x01\x00\x01\x00\x80>\x00\x00\x00}\x00\x00\x02\x00\x10\x00data\x00\x00\x00\x00' >"$arquivo"
chmod 600 "$arquivo"
trap 'exit 0' INT TERM
while true; do sleep 3600; done