#!/usr/bin/env bash
# Harness GNOME Shell headless isolado para testes de fumaça da extensão Clippit.
#
# Uso:
#   gnome-headless.sh start <pasta-extensao> [base]
#   gnome-headless.sh smoke [base]
#   gnome-headless.sh eval '<js>' [base]
#   gnome-headless.sh stop [base]
#
# Variáveis:
#   GNOME_SHELL_BIN, SMOKE_WAIT_SEC (padrão 60)
#   GNOME_HEADLESS_LOGIND_MOCK=1 — sobe mock logind (containers GNOME ≥47)
#   GNOME_HEADLESS_BASE — base padrão se omitida
set -euo pipefail

GNOME_SHELL_BIN="${GNOME_SHELL_BIN:-gnome-shell}"
SMOKE_WAIT_SEC="${SMOKE_WAIT_SEC:-60}"
DEFAULT_BASE="${GNOME_HEADLESS_BASE:-/tmp/gs-test/inst}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
LOGIND_MOCK="$ROOT/scripts/tests/gnome/logind-mock.sh"

_shell_version_major() {
  "$GNOME_SHELL_BIN" --version 2>/dev/null | sed -n 's/.* \([0-9][0-9]*\)\..*/\1/p' | head -1
}

_read_smoke_js() {
  node --input-type=module -e "
    import {readFileSync} from 'node:fs';
    const p = '${ROOT}/scripts/tests/gnome/smoke-eval.js';
    const t = readFileSync(p, 'utf8').replace(/\\/\\/.*\$/gm, '').replace(/\\s+/g, ' ').trim();
    process.stdout.write(t);
  "
}

_log_failures() {
  local log="$1" label="${2:-log}"
  local bad=0
  if grep -qE 'JS ERROR|Gjs-CRITICAL' "$log" 2>/dev/null; then
    echo "smoke: $label — JS ERROR / Gjs-CRITICAL no shell.log:" >&2
    grep -E 'JS ERROR|Gjs-CRITICAL' "$log" | tail -12 >&2
    bad=1
  fi
  if grep -qiE 'No property ' "$log" 2>/dev/null; then
    echo "smoke: $label — No property no shell.log:" >&2
    grep -i 'No property' "$log" | tail -8 >&2
    bad=1
  fi
  if grep -qiE 'clippit.*falhou|falha ao carregar core' "$log" 2>/dev/null; then
    echo "smoke: $label — falha da extensão no log:" >&2
    grep -iE 'clippit.*falhou|falha ao carregar core' "$log" | tail -5 >&2
    bad=1
  fi
  return "$bad"
}

_cmd() {
  local cmd="${1:-}"
  case "$cmd" in
    start)
      local EXT="${2:?pasta da extensão}"
      local BASE="${3:-$DEFAULT_BASE}"
      _start "$EXT" "$BASE"
      ;;
    smoke)
      local BASE="${2:-$DEFAULT_BASE}"
      _smoke "$BASE"
      ;;
    eval)
      local JS="${2:?js}"
      local BASE="${3:-$DEFAULT_BASE}"
      _eval "$JS" "$BASE"
      ;;
    stop)
      local BASE="${2:-$DEFAULT_BASE}"
      _stop "$BASE"
      ;;
    *)
      echo "uso: $0 start|smoke|eval|stop ..." >&2
      exit 2
      ;;
  esac
}

_start() {
  local EXT="$1" BASE="$2"
  "$0" stop "$BASE" >/dev/null 2>&1 || true
  rm -rf "$BASE"
  mkdir -p "$BASE/runtime" "$BASE/data/gnome-shell/extensions" "$BASE/config/glib-2.0/settings" "$BASE/cache"
  chmod 700 "$BASE/runtime"
  ln -sfn "$(realpath "$EXT")" "$BASE/data/gnome-shell/extensions/clippit-corretor@clippit"
  local major
  major="$(_shell_version_major)"
  major="${major:-?}"
  if [ "${GNOME_HEADLESS_LOGIND_MOCK:-}" = 1 ] || { [ "$major" != '?' ] && [ "$major" -ge 47 ]; }; then
    BASE="$BASE" bash "$LOGIND_MOCK" start
  fi
  cat > "$BASE/config/glib-2.0/settings/keyfile" <<'KF'
[org/gnome/shell]
enabled-extensions=['clippit-corretor@clippit']
disable-user-extensions=false
disable-extension-version-validation=true
welcome-dialog-last-shown-version='99'
KF
  (
    export XDG_RUNTIME_DIR="$BASE/runtime" XDG_DATA_HOME="$BASE/data" XDG_CONFIG_HOME="$BASE/config" XDG_CACHE_HOME="$BASE/cache"
    export XDG_DATA_DIRS=/usr/local/share:/usr/share GSETTINGS_BACKEND=keyfile
    if [ -f "$BASE/system-env.sh" ]; then
      # shellcheck disable=SC1090
      . "$BASE/system-env.sh"
    else
      unset XDG_SESSION_ID XDG_SEAT XDG_VTNR XDG_SESSION_TYPE XDG_CURRENT_DESKTOP
    fi
    unset WAYLAND_DISPLAY DISPLAY
    if [ -n "${DBUS_SYSTEM_BUS_ADDRESS:-}" ]; then
      export DBUS_SYSTEM_BUS_ADDRESS
    else
      unset DBUS_SYSTEM_BUS_ADDRESS
    fi
    local SAIDA DBUS_SESSION_BUS_ADDRESS DBUS_SESSION_BUS_PID
    SAIDA="$(dbus-daemon --session --fork --print-address=1 --print-pid=1)"
    DBUS_SESSION_BUS_ADDRESS="$(echo "$SAIDA" | sed -n 1p)"
    DBUS_SESSION_BUS_PID="$(echo "$SAIDA" | sed -n 2p)"
    export DBUS_SESSION_BUS_ADDRESS
    echo "export DBUS_SESSION_BUS_ADDRESS='$DBUS_SESSION_BUS_ADDRESS' DBUS_SESSION_BUS_PID=$DBUS_SESSION_BUS_PID" > "$BASE/env.sh"
    [ -f "$BASE/system-env.sh" ] && cat "$BASE/system-env.sh" >> "$BASE/env.sh"
    echo "$major" > "$BASE/shell-major.txt"
    setsid nohup stdbuf -oL -eL "$GNOME_SHELL_BIN" --wayland --headless --no-x11 --unsafe-mode --virtual-monitor 1280x800 > "$BASE/shell.log" 2>&1 &
    echo $! > "$BASE/shell.pid"
  )
  local i
  local wait_loops=120
  if [ "$major" != '?' ] && [ "$major" -ge 47 ] 2>/dev/null; then
    wait_loops=360
  fi
  for i in $(seq 1 "$wait_loops"); do
    sleep 0.5
    if grep -q "core carregado" "$BASE/shell.log" 2>/dev/null; then
      _log_failures "$BASE/shell.log" "ao carregar" || return 1
      echo "shell pronto (GNOME ${major}, log: $BASE/shell.log)"
      return 0
    fi
    if grep -qi 'No property' "$BASE/shell.log" 2>/dev/null; then
      echo "shell: propriedade inválida (veja log):" >&2
      grep -i 'No property' "$BASE/shell.log" | tail -5 >&2
      return 1
    fi
    if grep -qE 'falha ao carregar core|JS ERROR.*clippit|Gjs-CRITICAL.*clippit' "$BASE/shell.log" 2>/dev/null; then
      echo "shell quebrou ao carregar a extensão:" >&2
      tail -35 "$BASE/shell.log" >&2
      return 1
    fi
  done
  echo "shell NÃO ficou pronto; fim do log:" >&2
  tail -30 "$BASE/shell.log" >&2
  return 1
}

_eval() {
  local JS="$1" BASE="$2"
  # shellcheck disable=SC1090
  . "$BASE/env.sh"
  XDG_RUNTIME_DIR="$BASE/runtime" gdbus call --session --dest org.gnome.Shell --object-path /org/gnome/Shell \
    --method org.gnome.Shell.Eval "$JS"
}

_smoke() {
  local BASE="$1" log="$BASE/shell.log"
  if [ ! -f "$BASE/env.sh" ]; then
    echo "smoke: rode start antes (base $BASE)" >&2
    exit 1
  fi
  local i
  for i in $(seq 1 "$((SMOKE_WAIT_SEC * 2))"); do
    sleep 0.5
    grep -q "core carregado" "$log" 2>/dev/null && break
  done
  if ! grep -q "core carregado" "$log"; then
    echo "smoke: core não carregou" >&2
    tail -25 "$log" >&2
    exit 1
  fi
  _log_failures "$log" "pré-exercício" || exit 1
  local log_mark
  log_mark="$(wc -l < "$log")"
  local smoke_js
  smoke_js="$(_read_smoke_js)"
  local ev
  ev="$(_eval "$smoke_js" "$BASE" 2>&1 || true)"
  if ! grep -q '"OK"' <<<"$ev"; then
    echo "smoke: exercício do lançador/indicador falhou: $ev" >&2
    tail -20 "$log" >&2
    exit 1
  fi
  sleep 0.5
  tail -n +"$log_mark" "$log" >"$BASE/smoke-tail.log"
  _log_failures "$BASE/smoke-tail.log" "pós-exercício" || exit 1
  local pausa="$BASE/runtime/clippit/captura-pausada"
  if [ -f "$pausa" ]; then
    echo "smoke: captura-pausada ainda existe após retomar ($pausa)" >&2
    exit 1
  fi
  echo "smoke: OK (GNOME $(cat "$BASE/shell-major.txt" 2>/dev/null || echo '?'), base=$BASE)"
}

_stop() {
  local BASE="$1"
  [ -f "$BASE/shell.pid" ] && kill "$(cat "$BASE/shell.pid")" 2>/dev/null || true
  if [ -f "$BASE/env.sh" ]; then
    # shellcheck disable=SC1090
    . "$BASE/env.sh"
    [ -n "${DBUS_SESSION_BUS_PID:-}" ] && kill "$DBUS_SESSION_BUS_PID" 2>/dev/null || true
  fi
  BASE="$BASE" bash "$LOGIND_MOCK" stop 2>/dev/null || true
  sleep 0.5
}

_cmd "$@"