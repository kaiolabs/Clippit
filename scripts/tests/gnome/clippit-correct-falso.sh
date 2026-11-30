#!/usr/bin/env bash
# clippit-correct de mentira para o teste de fumaça do GNOME (gnome-headless.sh).
#
# Só entende --perguntar: espera alguns segundos (a conversa fica "trabalhando"), depois responde.
# Qualquer outra chamada sai sem erro e sem texto. Nunca fala com IA nenhuma.
#
# Se o texto da pergunta tiver PRECISA_APROVAR, a resposta pede aprovação, como um agente faria.
BIN="$(cd "$(dirname "$0")" && pwd)"
case "${1:-}" in
  --transcrever)
    # Anota com que permissão o áudio chegou (o ditado precisa protegê-lo antes de entregar), em um arquivo que o
    # teste confere depois.
    mkdir -p "${XDG_RUNTIME_DIR:?}/clippit-corretor"
    stat -c %a "${2:?}" > "$XDG_RUNTIME_DIR/clippit-corretor/transcrever-modo"
    sleep 0.2
    printf '%s' 'texto ditado de teste'
    ;;
  --limpar-ditado)
    corpo="$(cat)"
    printf '%s' "$corpo"
    ;;
  --ocr-texto)
    exec "$BIN/tesseract" "$2" stdout -l por+eng
    ;;
  --perguntar)
    corpo="$(cat)"
    sleep 3
    if grep -q 'PRECISA_APROVAR' <<<"$corpo"; then
      printf '%s\n' '{"resposta":"Preciso da sua aprovação.","passos":[],"fontes":[],"aprovar":{"id":"falso-1","tipo":"permissao","titulo":"Rodar um teste","detalhe":"echo ola","opcoes":[{"id":"permitir","rotulo":"Permitir"},{"id":"negar","rotulo":"Negar"}]}}'
    else
      printf '%s\n' '{"resposta":"Pronto, terminei.","passos":[],"fontes":[]}'
    fi
    ;;
  *)
    exit 0
    ;;
esac
