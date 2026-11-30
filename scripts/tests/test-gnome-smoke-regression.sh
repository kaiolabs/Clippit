#!/usr/bin/env bash
# Prova que a fumaça headless detecta a regressão BOX_USA_ORIENTATION forçada (GNOME 46).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
H="$ROOT/scripts/tests/gnome-headless.sh"
SRC="$ROOT/gnome-extension/clippit-corretor@clippit"
BASE="/tmp/gs-test/a2b-regression"
EXT="$BASE/clippit-corretor@clippit"

rm -rf "$BASE"
mkdir -p "$EXT"
for f in extension.js metadata.json; do cp "$SRC/$f" "$EXT/"; done
ln -sfn "$SRC/icons" "$EXT/icons"
node "$ROOT/scripts/tests/gnome/patch-orientation-regression.mjs" "$SRC/core.js" "$EXT/core.js"

"$H" stop "$BASE" 2>/dev/null || true
ok=0
if "$H" start "$EXT" "$BASE" 2>/dev/null; then
  if "$H" smoke "$BASE" 2>/dev/null; then
    ok=1
  fi
fi
"$H" stop "$BASE" 2>/dev/null || true
rm -rf "$BASE"

if [ "$ok" -eq 1 ]; then
  echo 'test-gnome-smoke-regression: FALHOU — fumaça deveria reprovar orientation' >&2
  exit 1
fi
echo 'test-gnome-smoke-regression: OK (fumaça reprovou regressão)'