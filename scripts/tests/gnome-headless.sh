#!/usr/bin/env bash
# Harness GNOME Shell headless isolado para testes de fumaça da extensão Clippit.
# Não encosta na sessão do usuário (barramento D-Bus, XDG_* e gnome-shell próprios).
#
# Uso:
#   gnome-headless.sh start <pasta-extensao> [base]
#   gnome-headless.sh smoke [base]
#   gnome-headless.sh eval '<js>' [base]
#   gnome-headless.sh stop [base]
#
# Variáveis: GNOME_SHELL_BIN, SMOKE_WAIT_SEC (padrão 60)
set -euo pipefail

GNOME_SHELL_BIN="${GNOME_SHELL_BIN:-gnome-shell}"
SMOKE_WAIT_SEC="${SMOKE_WAIT_SEC:-60}"
DEFAULT_BASE="${GNOME_HEADLESS_BASE:-/tmp/gs-test/inst}"

_shell_version_major() {
  "$GNOME_SHELL_BIN" --version 2>/dev/null | sed -n 's/.* \([0-9][0-9]*\)\..*/\1/p' | head -1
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
    unset WAYLAND_DISPLAY DISPLAY XDG_SESSION_ID XDG_SEAT XDG_VTNR
    local SAIDA DBUS_SESSION_BUS_ADDRESS DBUS_SESSION_BUS_PID
    SAIDA="$(dbus-daemon --session --fork --print-address=1 --print-pid=1)"
    DBUS_SESSION_BUS_ADDRESS="$(echo "$SAIDA" | sed -n 1p)"
    DBUS_SESSION_BUS_PID="$(echo "$SAIDA" | sed -n 2p)"
    export DBUS_SESSION_BUS_ADDRESS
    echo "export DBUS_SESSION_BUS_ADDRESS='$DBUS_SESSION_BUS_ADDRESS' DBUS_SESSION_BUS_PID=$DBUS_SESSION_BUS_PID" > "$BASE/env.sh"
    echo "$major" > "$BASE/shell-major.txt"
    setsid nohup "$GNOME_SHELL_BIN" --wayland --headless --no-x11 --unsafe-mode --virtual-monitor 1280x800 > "$BASE/shell.log" 2>&1 &
    echo $! > "$BASE/shell.pid"
  )
  local i
  for i in $(seq 1 120); do
    sleep 0.5
    if grep -q "core carregado" "$BASE/shell.log" 2>/dev/null; then
      echo "shell pronto (GNOME ${major}, log: $BASE/shell.log)"
      return 0
    fi
    if grep -qE 'JS ERROR.*clippit|Gjs-CRITICAL.*clippit' "$BASE/shell.log" 2>/dev/null; then
      echo "shell quebrou ao carregar a extensão:" >&2
      tail -40 "$BASE/shell.log" >&2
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
  if grep -qE 'JS ERROR.*clippit|Gjs-CRITICAL.*clippit' "$log"; then
    echo "smoke: erros JS da extensão" >&2
    grep -iE 'JS ERROR|Gjs-CRITICAL' "$log" | grep -i clippit >&2 || true
    exit 1
  fi
  local ext_state
  ext_state="$(_eval 'Main.extensionManager._extensions.get("clippit-corretor@clippit")?.state' "$BASE" 2>&1 || true)"
  if ! grep -qE "'(true|1)'" <<<"$ext_state"; then
    echo "smoke: extensão não ENABLED ($ext_state)" >&2
    exit 1
  fi
  sleep 1
  local dbus_out
  dbus_out="$(XDG_RUNTIME_DIR="$BASE/runtime" gdbus call --session --dest com.clippit.Lancador --object-path /com/clippit/Lancador \
    --method com.clippit.Lancador.Abrir historico 2>&1 || true)"
  if grep -qiE 'error|não existe|not found|GDBus.Error' <<<"$dbus_out"; then
    sleep 1
    dbus_out="$(XDG_RUNTIME_DIR="$BASE/runtime" gdbus call --session --dest com.clippit.Lancador --object-path /com/clippit/Lancador \
      --method com.clippit.Lancador.Abrir historico 2>&1 || true)"
  fi
  if grep -qiE 'GDBus.Error.*UnknownMethod|ServiceUnknown|not found' <<<"$dbus_out"; then
    echo "smoke: D-Bus Lancador falhou: $dbus_out" >&2
    exit 1
  fi
  sleep 0.8
  if grep -qE 'JS ERROR.*clippit|Gjs-CRITICAL.*clippit' "$log"; then
    echo "smoke: erros após abrir lançador" >&2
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
  sleep 0.5
}

_cmd "$@"