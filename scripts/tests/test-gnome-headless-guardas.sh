#!/usr/bin/env bash
# Guardas do harness gnome-headless que não precisam subir um GNOME Shell (nenhum processo é criado):
#   - a base trocada por um link depois de validada não pode ser apagada pelo `rm -rf` do start;
#   - o start precisa ter a rede de segurança dos sinais (Ctrl+C na espera do Shell derruba a base).
set -euo pipefail

AQUI="$(cd "$(dirname "$0")" && pwd)"
H="$AQUI/gnome-headless.sh"
T="$(mktemp -d /tmp/gs-guardas-XXXXXX)"
trap 'rm -rf "$T"' EXIT

falhou() {
  echo "test-gnome-headless-guardas: FALHOU — $1" >&2
  exit 1
}

mkdir -p "$T/real/inst" "$T/outro"
echo precioso >"$T/outro/arquivo"
ln -s "$T/outro" "$T/link"
ln -s "$T/outro" "$T/real/atalho"

# Caminho comum (nada é link), existente ou ainda por criar: vale.
bash "$H" _base-confere "$T/real/inst" || falhou "recusou uma base comum que existe"
bash "$H" _base-confere "$T/real/nova/inst" || falhou "recusou uma base comum que ainda não existe"

# Um prefixo que virou link para outra pasta: o caminho de verdade é outro, não vale.
if bash "$H" _base-confere "$T/link/inst" 2>/dev/null; then
  falhou "aceitou uma base cujo prefixo é um link para outra pasta"
fi
# A própria base sendo um link também não vale.
if bash "$H" _base-confere "$T/real/atalho" 2>/dev/null; then
  falhou "aceitou uma base que é um link"
fi
[ -f "$T/outro/arquivo" ] || falhou "o teste apagou o arquivo da pasta de fora"

# O start derruba a base se receber Ctrl+C/kill enquanto espera o Shell (senão ele fica vivo até o vigia vencer).
grep -Eq "^[[:space:]]*trap '.*_stop .*' INT TERM" "$H" || falhou "o start não tem mais o trap de INT/TERM que chama _stop"

echo "test-gnome-headless-guardas: OK"
