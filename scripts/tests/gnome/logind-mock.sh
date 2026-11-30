#!/usr/bin/env bash
# Barramento de sistema permissivo + mocks dbusmock (logind/upower/polkitd) para GNOME ≥47 em container.
# Uso: BASE=<pasta-base-do-gnome-headless> logind-mock.sh start|stop
set -euo pipefail

BASE="${BASE:?defina BASE}"

_template_exists() {
  python3 -c "import importlib.util, sys; sys.exit(0 if importlib.util.find_spec('dbusmock.templates.$1') else 1)" 2>/dev/null
}

_start() {
  if [ -f "$BASE/system-dbus.pid" ]; then
    # shellcheck disable=SC1090
    . "$BASE/system-env.sh" 2>/dev/null || true
    return 0
  fi
  if ! python3 -c 'import dbusmock' 2>/dev/null; then
    echo "logind-mock: instale python3-dbusmock" >&2
    return 1
  fi
  mkdir -p "$BASE/var/run/dbus"
  local sock="$BASE/var/run/dbus/system_bus_socket"
  rm -f "$sock"
  cat >"$BASE/system-dbus.conf" <<EOF
<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>system</type>
  <listen>unix:path=$sock</listen>
  <auth>EXTERNAL</auth>
  <policy context="default">
    <allow eavesdrop="true"/>
    <allow own="*"/>
    <allow send_destination="*" send_interface="*" send_member="*"/>
    <allow receive_sender="*" receive_interface="*" receive_member="*"/>
  </policy>
</busconfig>
EOF
  dbus-daemon --config-file="$BASE/system-dbus.conf" --nopidfile --fork --print-pid=1 >"$BASE/system-dbus.pid"
  export DBUS_SYSTEM_BUS_ADDRESS="unix:path=$sock"
  {
    echo "export DBUS_SYSTEM_BUS_ADDRESS='$DBUS_SYSTEM_BUS_ADDRESS'"
    echo "export XDG_SESSION_ID='3'"
    echo "export XDG_SEAT='seat0'"
    echo "export XDG_VTNR='1'"
    echo "export XDG_SESSION_TYPE='wayland'"
    echo "export XDG_CURRENT_DESKTOP='GNOME'"
    echo "export GSETTINGS_BACKEND='keyfile'"
    echo "export GTK_USE_PORTAL='0'"
    echo "export IBUS_DISABLE='1'"
    echo "export NO_AT_BRIDGE='1'"
    echo "export PYTHONUNBUFFERED='1'"
  } >"$BASE/system-env.sh"
  # shellcheck disable=SC1090
  . "$BASE/system-env.sh"
  : >"$BASE/logind-mock.pid"
  for tpl in logind upower; do
    if _template_exists "$tpl"; then
      nohup env DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SYSTEM_BUS_ADDRESS" \
        python3 -m dbusmock -s -t "$tpl" >>"$BASE/logind-mock.log" 2>&1 &
      echo $! >>"$BASE/logind-mock.pid"
    fi
  done
  # org.freedesktop.locale1 (localed): o libgnome-desktop do GNOME 47 (Fedora 41) cai com SIGSEGV ao pedir o teclado
  # padrão quando esse serviço não existe (pilha: on_got_localed_proxy_for_getting_default_input_sources, visto no CI
  # com o gdb). Não há template do localed no dbusmock: sobe um serviço vazio e põe as propriedades do teclado "us".
  nohup env DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SYSTEM_BUS_ADDRESS" \
    python3 -m dbusmock -s org.freedesktop.locale1 /org/freedesktop/locale1 org.freedesktop.locale1 \
    >>"$BASE/logind-mock.log" 2>&1 &
  echo $! >>"$BASE/logind-mock.pid"
  local ok=0
  for _ in $(seq 1 80); do
    sleep 0.1
    if gdbus call --system --dest org.freedesktop.login1 --object-path /org/freedesktop/login1 \
      --method org.freedesktop.DBus.Introspectable.Introspect >/dev/null 2>&1; then
      ok=1
      break
    fi
  done
  if [ "$ok" -ne 1 ]; then
    echo "logind-mock: org.freedesktop.login1 não respondeu" >&2
    tail -15 "$BASE/logind-mock.log" 2>/dev/null >&2 || true
    return 1
  fi
  ok=0
  for _ in $(seq 1 80); do
    sleep 0.1
    if gdbus call --system --dest org.freedesktop.locale1 --object-path /org/freedesktop/locale1 \
      --method org.freedesktop.DBus.Mock.AddProperties org.freedesktop.locale1 \
      "{'Locale': <['LANG=C.UTF-8']>, 'X11Layout': <'us'>, 'X11Model': <'pc105'>, 'X11Variant': <''>, 'X11Options': <''>, 'VConsoleKeymap': <'us'>, 'VConsoleKeymapToggle': <''>}" \
      >/dev/null 2>&1; then
      ok=1
      break
    fi
  done
  if [ "$ok" -ne 1 ]; then
    echo "logind-mock: org.freedesktop.locale1 não respondeu" >&2
    tail -15 "$BASE/logind-mock.log" 2>/dev/null >&2 || true
    return 1
  fi
}

_stop() {
  if [ -f "$BASE/logind-mock.pid" ]; then
    while read -r pid; do
      [ -n "$pid" ] && kill "$pid" 2>/dev/null || true
    done <"$BASE/logind-mock.pid"
  fi
  [ -f "$BASE/system-dbus.pid" ] && kill "$(cat "$BASE/system-dbus.pid")" 2>/dev/null || true
  rm -f "$BASE/logind-mock.pid" "$BASE/system-dbus.pid" "$BASE/system-env.sh"
}

case "${1:-}" in
  start) _start ;;
  stop) _stop ;;
  *) echo "uso: BASE=... $0 start|stop" >&2; exit 2 ;;
esac