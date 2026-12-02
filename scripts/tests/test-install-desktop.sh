#!/usr/bin/env bash
# Sem instalar nada: confere, com as funções do próprio install.sh, a linha Exec= dos arquivos .desktop (Desktop Entry
# spec: aspas quando há caractere especial, \ " ` $ escapados duas vezes, % vira %%) e os dois .desktop que o
# instalador gera (o painel e a captura de tela), que precisam sair com o caminho inteiro do programa: o GNOME sobe
# com um PATH sem ~/.local/bin e esconderia a entrada.
set -euo pipefail

AQUI="$(cd "$(dirname "$0")" && pwd)"
RAIZ="$(cd "$AQUI/../.." && pwd)"
T="$(mktemp -d /tmp/clippit-desktop-XXXXXX)"
trap 'rm -rf "$T"' EXIT

falhou() {
  echo "test-install-desktop: FALHOU — $1" >&2
  exit 1
}

# shellcheck disable=SC1090
source <(sed -n '/^desktop_exec() {/,/^}/p;/^desktop_entry() {/,/^}/p' "$RAIZ/scripts/install.sh")
declare -F desktop_exec >/dev/null || falhou "não achei desktop_exec no install.sh"
declare -F desktop_entry >/dev/null || falhou "não achei desktop_entry no install.sh"

confere() {
  local esperado="$1" caminho="$2" recebido
  recebido="$(desktop_exec "$caminho")"
  [ "$recebido" = "$esperado" ] || falhou "desktop_exec '$caminho': esperava [$esperado], veio [$recebido]"
}

confere '/home/ana/.local/bin/clippit-dashboard' '/home/ana/.local/bin/clippit-dashboard'
confere '/nix/store/abc-clippit/bin/clippit-captura' '/nix/store/abc-clippit/bin/clippit-captura'
confere '"/home/ana maria/.local/bin/clippit-captura"' '/home/ana maria/.local/bin/clippit-captura'
confere '"/home/100%%/bin/x"' '/home/100%/bin/x'
confere '"/home/a\\\\b/x"' '/home/a\b/x'
confere '"/home/a\\"b/x"' '/home/a"b/x'
confere '"/home/a\\$b/x"' '/home/a$b/x'

# Os dois arquivos, num HOME com espaço (o caso difícil) e num HOME comum.
for casa in "$T/casa com espaço" "$T/casa"; do
  BIN="$casa/.local/bin"
  mkdir -p "$casa"
  for par in clippit-dashboard:clippit.desktop clippit-captura:com.clippit.Captura.desktop; do
    programa="${par%%:*}"
    arquivo="${par##*:}"
    [ -f "$RAIZ/assets/$arquivo" ] || falhou "falta assets/$arquivo"
    desktop_entry "$programa" "$RAIZ/assets/$arquivo" "$casa/$arquivo"
    esperado="Exec=$(desktop_exec "$BIN/$programa")"
    grep -qxF "$esperado" "$casa/$arquivo" || falhou "$arquivo: Exec= errado ($(grep '^Exec=' "$casa/$arquivo"))"
    grep -qxF "TryExec=$BIN/$programa" "$casa/$arquivo" || falhou "$arquivo: TryExec= errado"
    [ "$(grep -c '^Exec=' "$casa/$arquivo")" = 1 ] || falhou "$arquivo: não é uma linha Exec= só"
    [ "$(stat -c %a "$casa/$arquivo")" = 644 ] || falhou "$arquivo: o modo não é 644"
    if command -v desktop-file-validate >/dev/null; then
      desktop-file-validate "$casa/$arquivo" >/dev/null || falhou "$arquivo não passa no desktop-file-validate"
    fi
  done
done

# A entrada da captura de tela não aparece no menu.
grep -qx 'NoDisplay=true' "$RAIZ/assets/com.clippit.Captura.desktop" || falhou "a entrada da captura de tela devia ser NoDisplay=true"

echo "test-install-desktop: OK"
