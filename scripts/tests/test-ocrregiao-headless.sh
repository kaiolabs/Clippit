#!/usr/bin/env bash
# Teste ponta a ponta do OCR por região no Shell headless isolado.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
BASE="${1:-/tmp/gs-test/d2-ocr}"
EXT="$(cd "$ROOT/gnome-extension/clippit-corretor@clippit" && pwd)"
FAKE_BIN="$BASE/home/.local/bin"
"$ROOT/scripts/tests/gnome-headless.sh" stop "$BASE" >/dev/null 2>&1 || true
env HOME="$BASE/home" PATH="/usr/local/bin:/usr/bin:/bin" \
  "$ROOT/scripts/tests/gnome-headless.sh" start "$EXT" "$BASE"
mkdir -p "$FAKE_BIN" "$BASE/home/.config/clippit"
install -m 755 "$ROOT/scripts/tests/gnome/tesseract-falso.sh" "$FAKE_BIN/tesseract"
install -m 755 "$ROOT/scripts/tests/gnome/clippit-correct-falso.sh" "$FAKE_BIN/clippit-correct"
printf 'ocr_regiao = true\n' >"$BASE/home/.config/clippit/corretor.conf"
JS_ONE="$(node --input-type=module -e "
import {readFileSync} from 'node:fs';
const p = '${ROOT}/scripts/tests/gnome/ocr-regiao-eval.js';
const t = readFileSync(p, 'utf8').replace(/\\/\\/.*\$/gm, '').replace(/\\s+/g, ' ').trim();
process.stdout.write(t);
")"
EV="$(env HOME="$BASE/home" PATH="$FAKE_BIN:/usr/local/bin:/usr/bin:/bin" \
  "$ROOT/scripts/tests/gnome-headless.sh" eval "$JS_ONE" "$BASE" 2>&1 || true)"
if ! grep -q '"OK"' <<<"$EV"; then
  echo "ocr-regiao headless: $EV" >&2
  "$ROOT/scripts/tests/gnome-headless.sh" stop "$BASE" >/dev/null 2>&1 || true
  exit 1
fi
if rg -q 'JS ERROR|Gjs-CRITICAL' "$BASE/shell.log" 2>/dev/null; then
  echo "ocr-regiao: erros no shell.log" >&2
  rg 'JS ERROR|Gjs-CRITICAL' "$BASE/shell.log" | tail -8 >&2
  "$ROOT/scripts/tests/gnome-headless.sh" stop "$BASE" >/dev/null 2>&1 || true
  exit 1
fi
env HOME="$BASE/home" PATH="$FAKE_BIN:/usr/local/bin:/usr/bin:/bin" \
  "$ROOT/scripts/tests/gnome-headless.sh" smoke "$BASE"
echo "ocr-regiao headless: OK"
"$ROOT/scripts/tests/gnome-headless.sh" stop "$BASE"