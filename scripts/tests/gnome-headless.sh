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
#   GNOME_HEADLESS_LC_ALL — locale do harness e do Shell (padrão C.UTF-8)
set -euo pipefail

# Locale fixo: o log do Shell sai na codificação do ambiente e, num container sem locale (Fedora no CI), as letras
# acentuadas viram "?" no log: um grep por "região" ou "não" nunca acharia. GNOME_HEADLESS_LC_ALL=C reproduz isso.
export LC_ALL="${GNOME_HEADLESS_LC_ALL:-C.UTF-8}"

GNOME_SHELL_BIN="${GNOME_SHELL_BIN:-gnome-shell}"
SMOKE_WAIT_SEC="${SMOKE_WAIT_SEC:-60}"
DEFAULT_BASE="${GNOME_HEADLESS_BASE:-/tmp/gs-test/inst}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
LOGIND_MOCK="$ROOT/scripts/tests/gnome/logind-mock.sh"

_shell_version_major() {
  "$GNOME_SHELL_BIN" --version 2>/dev/null | sed -n 's/.* \([0-9][0-9]*\)\..*/\1/p' | head -1
}

# Lê um JS de scripts/tests/gnome/ e devolve numa linha só (sem comentários), pronto para o Shell.Eval.
_ler_js() {
  node --input-type=module -e "
    import {readFileSync} from 'node:fs';
    const p = '${ROOT}/scripts/tests/gnome/$1';
    const t = readFileSync(p, 'utf8').replace(/\\/\\/.*\$/gm, '').replace(/\\s+/g, ' ').trim();
    process.stdout.write(t);
  "
}

_read_smoke_js() {
  _ler_js smoke-eval.js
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
  # HOME só do teste, com um clippit-correct falso: o Shell nunca acha as ferramentas reais da pessoa.
  mkdir -p "$BASE/home/.local/bin"
  install -m 755 "$ROOT/scripts/tests/gnome/clippit-correct-falso.sh" "$BASE/home/.local/bin/clippit-correct"
  # Microfone e Tesseract de mentira (o ditado global e o OCR por região chamam pw-record e tesseract pelo PATH).
  install -m 755 "$ROOT/scripts/tests/gnome/pw-record-falso.py" "$BASE/home/.local/bin/pw-record"
  install -m 755 "$ROOT/scripts/tests/gnome/tesseract-falso.sh" "$BASE/home/.local/bin/tesseract"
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
    export HOME="$BASE/home"
    export XDG_RUNTIME_DIR="$BASE/runtime" XDG_DATA_HOME="$BASE/data" XDG_CONFIG_HOME="$BASE/config" XDG_CACHE_HOME="$BASE/cache"
    export XDG_DATA_DIRS=/usr/local/share:/usr/share GSETTINGS_BACKEND=keyfile
    export PATH="$BASE/home/.local/bin:$PATH"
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

# Agente em segundo plano: manda uma pergunta, FECHA o lançador com a IA trabalhando e confere que a conversa foi
# salva, o aviso saiu e nada quebrou; depois um turno que pede aprovação (indicador "precisa de você").
_turno_fundo() {
  local BASE="$1" log="$BASE/shell.log"
  local conv_dir="$BASE/data/clippit/conversas"
  local mark ev i js
  mark="$(wc -l < "$log")"
  js="$(_ler_js turno-fundo-enviar.js | sed 's/__PERGUNTA__/Pergunta do teste/')"
  ev="$(_eval "$js" "$BASE" 2>&1 || true)"
  if ! grep -q '"OK"' <<<"$ev"; then
    echo "smoke: turno em segundo plano não começou: $ev" >&2
    return 1
  fi
  for i in $(seq 1 60); do
    sleep 0.5
    grep -qs 'Pronto, terminei' "$conv_dir"/*.json && break
  done
  if ! grep -qs 'Pronto, terminei' "$conv_dir"/*.json; then
    echo "smoke: a conversa não foi salva com o lançador fechado (pasta $conv_dir)" >&2
    tail -n +"$mark" "$log" | tail -15 >&2
    return 1
  fi
  sleep 0.5
  tail -n +"$mark" "$log" >"$BASE/turno-tail.log"
  _log_failures "$BASE/turno-tail.log" "turno em segundo plano" || return 1
  if ! grep -q 'agentes: aviso terminou' "$BASE/turno-tail.log"; then
    echo "smoke: faltou o aviso de que o agente terminou (lançador fechado)" >&2
    return 1
  fi

  mark="$(wc -l < "$log")"
  js="$(_ler_js turno-fundo-enviar.js | sed 's/__PERGUNTA__/PRECISA_APROVAR/')"
  ev="$(_eval "$js" "$BASE" 2>&1 || true)"
  if ! grep -q '"OK"' <<<"$ev"; then
    echo "smoke: turno que pede aprovação não começou: $ev" >&2
    return 1
  fi
  for i in $(seq 1 60); do
    sleep 0.5
    grep -qs 'Preciso da sua aprova' "$conv_dir"/*.json && break
  done
  if ! grep -qs 'Preciso da sua aprova' "$conv_dir"/*.json; then
    echo "smoke: a conversa que pede aprovação não foi salva" >&2
    return 1
  fi
  sleep 0.5
  ev="$(_eval "$(_ler_js turno-fundo-estado.js)" "$BASE" 2>&1 || true)"
  if ! grep -q '"OK"' <<<"$ev"; then
    echo "smoke: estado depois do pedido de aprovação: $ev" >&2
    tail -n +"$mark" "$log" | tail -15 >&2
    return 1
  fi
  tail -n +"$mark" "$log" >"$BASE/turno-tail.log"
  _log_failures "$BASE/turno-tail.log" "turno com aprovação" || return 1
  grep -q 'agentes: aviso precisa' "$BASE/turno-tail.log" || {
    echo "smoke: faltou o aviso de aprovação pendente" >&2
    return 1
  }
}

# Troca a configuração do teste (o corretor.conf do HOME isolado). A extensão confere o arquivo sozinha.
_conf() {
  local BASE="$1"
  shift
  mkdir -p "$BASE/config/clippit"
  printf '%s\n' "$@" > "$BASE/config/clippit/corretor.conf"
}

# Espera (até ~8 s) o ditado e o OCR reservarem/soltarem as teclas do sistema: "ditado=N ocr=N".
_esperar_atalhos() {
  local BASE="$1" quer="$2" i ev
  for i in $(seq 1 16); do
    ev="$(_eval "$(_ler_js ditado-atalhos.js)" "$BASE" 2>&1 || true)"
    grep -q "$quer" <<<"$ev" && return 0
    sleep 0.5
  done
  echo "smoke: teclas do ditado/OCR não ficaram como esperado ($quer): $ev" >&2
  return 1
}

# Roda um script JS no Shell e exige "OK".
_exigir_ok() {
  local BASE="$1" arquivo="$2" sed_expr="${3:-}" js ev
  js="$(_ler_js "$arquivo")"
  [ -n "$sed_expr" ] && js="$(printf '%s' "$js" | sed "$sed_expr")"
  ev="$(_eval "$js" "$BASE" 2>&1 || true)"
  if ! grep -q '"OK"' <<<"$ev"; then
    echo "smoke: $arquivo falhou: $ev" >&2
    return 1
  fi
}

# Espera uma linha aparecer no shell.log depois da marca (linha) dada.
# Primeira linha do log que ainda não existe (`tail -n +N` começa NA linha N, por isso o +1).
_marca() {
  echo $(( $(wc -l < "$1") + 1 ))
}
_esperar_log() {
  local log="$1" mark="$2" padrao="$3" tentativas="${4:-40}" i
  for i in $(seq 1 "$tentativas"); do
    tail -n +"$mark" "$log" | grep -q "$padrao" && return 0
    sleep 0.5
  done
  echo "smoke: faltou no log: $padrao" >&2
  tail -n +"$mark" "$log" | tail -12 >&2
  return 1
}

# Ditado global e OCR por região, com pw-record, clippit-correct e tesseract falsos (sem microfone, sem IA).
_ditado_ocr() {
  local BASE="$1" log="$BASE/shell.log"
  local anexos="$BASE/runtime/clippit-corretor/anexos" conv_dir="$BASE/data/clippit/conversas"
  local mark0 mark i
  mark0="$(_marca "$log")"

  # Desligados por padrão: nenhuma tecla do sistema reservada (o atalho não pode roubar a tecla de outros programas).
  rm -f "$BASE/config/clippit/corretor.conf"
  _esperar_atalhos "$BASE" 'ditado=0 ocr=0' || return 1

  _conf "$BASE" 'ditado_global = true' 'ocr_regiao = true' 'ditado_modo = texto'
  _esperar_atalhos "$BASE" 'ditado=1 ocr=1' || return 1

  # Ditado que cola no campo em foco.
  mark="$(_marca "$log")"
  _exigir_ok "$BASE" ditado-iniciar.js || return 1
  for i in $(seq 1 10); do
    ls "$anexos"/voz-*.wav >/dev/null 2>&1 && break
    sleep 0.3
  done
  ls "$anexos"/voz-*.wav >/dev/null 2>&1 || { echo "smoke: o gravador falso não criou o áudio" >&2; return 1; }
  [ "$(stat -c %a "$anexos")" = 700 ] || { echo "smoke: a pasta do áudio do ditado não está com modo 0700" >&2; return 1; }
  rm -f "$BASE/runtime/clippit-corretor/transcrever-modo"
  _exigir_ok "$BASE" ditado-parar.js 's/__MODO__/texto/' || return 1
  _esperar_log "$log" "$mark" 'ditado: texto colado' || return 1
  [ "$(cat "$BASE/runtime/clippit-corretor/transcrever-modo" 2>/dev/null)" = 600 ] \
    || { echo "smoke: o áudio chegou à transcrição sem o modo 0600" >&2; return 1; }
  _exigir_ok "$BASE" ditado-estado.js || return 1
  ls "$anexos"/voz-*.wav >/dev/null 2>&1 && { echo "smoke: o áudio do ditado não foi apagado" >&2; return 1; }

  # Ditado cancelado (Esc): nada é transcrito e o áudio some.
  mark="$(_marca "$log")"
  _exigir_ok "$BASE" ditado-iniciar.js || return 1
  sleep 0.5
  _exigir_ok "$BASE" ditado-cancelar.js || return 1
  _esperar_log "$log" "$mark" 'ditado: cancelado' || return 1
  for i in $(seq 1 10); do
    ls "$anexos"/voz-*.wav >/dev/null 2>&1 || break
    sleep 0.3
  done
  ls "$anexos"/voz-*.wav >/dev/null 2>&1 && { echo "smoke: o áudio do ditado cancelado não foi apagado" >&2; return 1; }
  _exigir_ok "$BASE" ditado-estado.js || return 1

  # Gravador travado (ignora SIGINT): o ditado não pode ficar preso; encerra o gravador à força e apaga o áudio.
  mkdir -p "$BASE/runtime/clippit-corretor"
  : > "$BASE/runtime/clippit-corretor/pw-record-teimoso"
  mark="$(_marca "$log")"
  _exigir_ok "$BASE" ditado-iniciar.js || return 1
  sleep 0.5
  _exigir_ok "$BASE" ditado-cancelar.js || return 1
  _esperar_log "$log" "$mark" 'ditado: o gravador n[^ ]* obedeceu ao SIGINT' 30 || return 1
  rm -f "$BASE/runtime/clippit-corretor/pw-record-teimoso"
  _esperar_log "$log" "$mark" 'ditado: cancelado' || return 1
  for i in $(seq 1 10); do
    ls "$anexos"/voz-*.wav >/dev/null 2>&1 || break
    sleep 0.3
  done
  ls "$anexos"/voz-*.wav >/dev/null 2>&1 && { echo "smoke: o áudio do gravador travado não foi apagado" >&2; return 1; }
  pgrep -f "$BASE/home/.local/bin/pw-record" >/dev/null && { echo "smoke: sobrou um pw-record falso rodando" >&2; return 1; }
  _exigir_ok "$BASE" ditado-estado.js || return 1

  # Ditar para a IA: a fala vira a pergunta do chat e a conversa é salva.
  mark="$(_marca "$log")"
  _exigir_ok "$BASE" ditado-iniciar.js || return 1
  sleep 0.5
  _exigir_ok "$BASE" ditado-parar.js 's/__MODO__/ia/' || return 1
  _esperar_log "$log" "$mark" 'ditado: enviado para a IA' || return 1
  for i in $(seq 1 40); do
    grep -qs 'texto ditado de teste' "$conv_dir"/*.json && break
    sleep 0.5
  done
  grep -qs 'texto ditado de teste' "$conv_dir"/*.json || { echo "smoke: a fala não virou pergunta no chat (pasta $conv_dir)" >&2; return 1; }
  _exigir_ok "$BASE" ditado-estado.js || return 1
  for i in $(seq 1 20); do
    grep -qs 'Pronto, terminei' "$conv_dir"/*.json && break
    sleep 0.5
  done
  _exigir_ok "$BASE" lancador-fechar.js || return 1

  # OCR por região de ponta a ponta: arrasta o mouse sobre a tela, a região é fotografada e lida, o texto vai para
  # a área de transferência e a imagem some.
  mark="$(_marca "$log")"
  rm -f "$BASE/runtime/clippit-corretor/ocr-png-modo"
  _exigir_ok "$BASE" ocr-regiao-arrastar.js || return 1
  _esperar_log "$log" "$mark" 'ocr r[^ ]*: 18 caracteres copiados (300x150+200+200)' 40 || return 1
  _exigir_ok "$BASE" ocr-regiao-estado.js || return 1
  sleep 0.5
  _exigir_ok "$BASE" ocr-regiao-area.js || return 1
  [ "$(cat "$BASE/runtime/clippit-corretor/ocr-png-modo" 2>/dev/null)" = 600 ] \
    || { echo "smoke: a imagem da região chegou ao OCR sem o modo 0600" >&2; return 1; }

  # Esc na seleção: fecha tudo e não lê nada.
  mark="$(_marca "$log")"
  _exigir_ok "$BASE" ocr-regiao-esc.js || return 1
  sleep 1
  _exigir_ok "$BASE" ocr-regiao-fechado.js || return 1
  if tail -n +"$mark" "$log" | grep -q 'ocr r[^ ]*:'; then
    echo "smoke: o Esc da seleção não podia ler a tela" >&2
    return 1
  fi

  # Desligar solta as teclas na hora.
  _conf "$BASE" 'ditado_global = false' 'ocr_regiao = false'
  _esperar_atalhos "$BASE" 'ditado=0 ocr=0' || return 1

  sleep 0.5
  tail -n +"$mark0" "$log" >"$BASE/ditado-ocr-tail.log"
  _log_failures "$BASE/ditado-ocr-tail.log" "ditado global e OCR por região" || return 1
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
  _turno_fundo "$BASE" || exit 1
  _ditado_ocr "$BASE" || exit 1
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