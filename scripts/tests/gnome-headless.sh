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
#   GNOME_HEADLESS_SMOKE_CONTINUAR=1 — a fumaça não para na primeira seção que falha: roda as seguintes e lista todas
#     as que falharam no fim (continua saindo com erro). Para os canários, que querem saber o que funciona em cada
#     versão do GNOME.
#   GNOME_HEADLESS_SECOES — quais seções a fumaça roda, na ordem (padrão "_turno_fundo _ditado_ocr _captura _recarga _busca _cofre _historico_colecoes"); para
#     repetir só a que se está mexendo, por exemplo GNOME_HEADLESS_SECOES=_captura
#   GNOME_HEADLESS_MONITOR — monitores virtuais, um tamanho por palavra (padrão 1280x800): "2560x1600" dá para testar escala 2 e
#     "1280x800 1024x768" sobe dois monitores lado a lado (a captura de tela, que tem uma janela por monitor)
#   GNOME_HEADLESS_CAPTURA_BIN — caminho do clippit-captura compilado, para a seção opcional _captura_app (a captura de
#     tela de verdade num Shell de verdade; fora do padrão porque o CI do GNOME não compila Rust). Veja o comentário
#     dela mais abaixo.
#   GNOME_HEADLESS_GDB=1 — sobe o Shell sob o gdb em lote (precisa do gdb), que imprime no shell.log como ele terminou e
#     a pilha de quem caiu. Só para investigar um Shell que morre sem dizer por quê.
#
# SEGURANÇA — leia antes de mexer. Cada base sobe um GNOME Shell inteiro mais as dezenas de serviços que ele ativa
# (gvfs, evolution, goa, tracker, ibus...). Testes interrompidos que deixaram isso vivo esgotaram a memória de uma
# máquina de desenvolvimento (swap em 97%) e derrubaram a sessão gráfica dela. Por isso o harness:
#   - sobe tudo num escopo do systemd do usuário, com teto de memória, SEM swap, teto de processos, CPU limitada e
#     prazo de vida; `stop` derruba o escopo inteiro. Sem systemd de usuário (CI), um vigia derruba a base no prazo;
#   - no `stop`, mata também por ambiente: todo processo cujo XDG_RUNTIME_DIR é o da base (os serviços ativados);
#   - recusa subir shells demais, ou com a máquina sem memória/swap (fora do CI);
#   - renderiza por software (nunca a GPU de verdade) e usa um barramento de sistema só dele (nunca o D-Bus de
#     sistema real: antes cada shell ativava PackageKit e GeoClue na máquina);
#   - só aceita base em /tmp ou /var/tmp (o `start` faz rm -rf da base);
#   - o PATH do Shell de teste não tem nada que more na casa de verdade (nem ~/.local/bin com as ferramentas instaladas) e
#     clippit-busca, clippit-captura, clippit-cofre, clippit-correct, pw-record e tesseract são falsos (em
#     scripts/tests/gnome/): nenhum banco, microfone, cofre ou tela de ninguém é aberto.
#   GNOME_HEADLESS_MAX_SEC (1500) — prazo de vida de cada base
#   GNOME_HEADLESS_MEM_MAX (3G) — teto de memória da base (sem swap); GNOME_HEADLESS_CPU_QUOTA (300%)
#   GNOME_HEADLESS_MAX_INSTANCES (2) — shells de teste vivos ao mesmo tempo
#   GNOME_HEADLESS_MIN_MEM_MB (3500), GNOME_HEADLESS_MAX_SWAP_PCT (70) — mínimo de memória livre e máximo de swap em uso
#   GNOME_HEADLESS_SEM_GUARDAS=1 — não confere instâncias/memória; GNOME_HEADLESS_SEM_ESCOPO=1 — sem systemd-run
#   GNOME_HEADLESS_BASE_LIVRE=1 — aceita base fora de /tmp e /var/tmp
# Nenhum teste destes precisa de mais de um shell por vez: não suba bases em paralelo.
set -euo pipefail

# Locale fixo: o log do Shell sai na codificação do ambiente e, num container sem locale (Fedora no CI), as letras
# acentuadas viram "?" no log: um grep por "região" ou "não" nunca acharia. GNOME_HEADLESS_LC_ALL=C reproduz isso.
export LC_ALL="${GNOME_HEADLESS_LC_ALL:-C.UTF-8}"

GNOME_SHELL_BIN="${GNOME_SHELL_BIN:-gnome-shell}"
SMOKE_WAIT_SEC="${SMOKE_WAIT_SEC:-60}"
DEFAULT_BASE="${GNOME_HEADLESS_BASE:-/tmp/gs-test/inst}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
LOGIND_MOCK="$ROOT/scripts/tests/gnome/logind-mock.sh"
GNOME_HEADLESS_MAX_SEC="${GNOME_HEADLESS_MAX_SEC:-1500}"
GNOME_HEADLESS_MEM_MAX="${GNOME_HEADLESS_MEM_MAX:-3G}"
GNOME_HEADLESS_CPU_QUOTA="${GNOME_HEADLESS_CPU_QUOTA:-300%}"
GNOME_HEADLESS_MAX_INSTANCES="${GNOME_HEADLESS_MAX_INSTANCES:-2}"
GNOME_HEADLESS_MIN_MEM_MB="${GNOME_HEADLESS_MIN_MEM_MB:-3500}"
GNOME_HEADLESS_MAX_SWAP_PCT="${GNOME_HEADLESS_MAX_SWAP_PCT:-70}"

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

# ---- Segurança: base, instâncias, memória, escopo, vigia, encerramento ------------------------------------------

_em_ci() {
  [ "${CI:-}" = true ] || [ "${GITHUB_ACTIONS:-}" = true ]
}

# A base é apagada (rm -rf) a cada start: só aceita um caminho de verdade dentro de /tmp ou /var/tmp.
_normalizar_base() {
  local b
  b="$(realpath -m -- "$1" 2>/dev/null)" || return 1
  case "$b" in
    /tmp/?*|/var/tmp/?*) ;;
    *)
      if [ "${GNOME_HEADLESS_BASE_LIVRE:-}" != 1 ]; then
        echo "gnome-headless: a base precisa ficar em /tmp ou /var/tmp (recebi $b). GNOME_HEADLESS_BASE_LIVRE=1 libera." >&2
        return 1
      fi
      ;;
  esac
  printf '%s' "$b"
}

# `_normalizar_base` resolveu os links na hora de validar. Antes do `rm -rf` o caminho tem que continuar sendo o mesmo:
# se agora ele resolve para outro lugar (um prefixo virou link para uma pasta de verdade, por exemplo a da casa), o
# `rm -rf` apagaria fora de /tmp. Também recusa uma base que é, ela mesma, um link.
_base_ainda_vale() {
  local b="$1"
  [ ! -L "$b" ] && [ "$(realpath -m -- "$b" 2>/dev/null || true)" = "$b" ]
}

# Nome do escopo do systemd desta base (só [A-Za-z0-9-]).
_unidade_da_base() {
  local limpo
  limpo="$(printf '%s' "${1#/}" | tr -c 'A-Za-z0-9' '-')"
  printf 'clippit-gs-%s.scope' "${limpo:0:150}"
}

_meminfo_kb() {
  awk -v k="$1:" '$1 == k { print $2; exit }' /proc/meminfo 2>/dev/null
}

# Quantos GNOME Shells de teste (--headless) existem agora; o do usuário nunca é headless.
_contar_shells_de_teste() {
  local n=0 p
  for p in $(pgrep -u "$(id -u)" -x gnome-shell 2>/dev/null || true); do
    if tr '\0' ' ' <"/proc/$p/cmdline" 2>/dev/null | grep -q -- '--headless'; then
      n=$((n + 1))
    fi
  done
  printf '%s' "$n"
}

# Recusa subir mais um shell se já há shells demais ou se a máquina está sem memória/swap.
_guardas() {
  [ "${GNOME_HEADLESS_SEM_GUARDAS:-}" = 1 ] && return 0
  _em_ci && return 0
  local vivos disp_mb swap_total swap_livre uso
  if _gpu_exposta && ! _bwrap_ok && [ "${GNOME_HEADLESS_PERMITE_GPU:-}" != 1 ]; then
    echo "gnome-headless: esta máquina tem GPU e não há bubblewrap (bwrap) funcionando; o shell de teste usaria a GPU de verdade." >&2
    echo "  Instale bubblewrap, ou GNOME_HEADLESS_PERMITE_GPU=1 para aceitar o risco." >&2
    return 1
  fi
  vivos="$(_contar_shells_de_teste)"
  if [ "$vivos" -ge "$GNOME_HEADLESS_MAX_INSTANCES" ]; then
    echo "gnome-headless: já há $vivos GNOME Shell(s) de teste vivos (limite $GNOME_HEADLESS_MAX_INSTANCES)." >&2
    echo "  Derrube com: $0 stop <base>   (ou $0 limpar-tudo)." >&2
    return 1
  fi
  disp_mb=$(( $(_meminfo_kb MemAvailable) / 1024 ))
  if [ "$disp_mb" -lt "$GNOME_HEADLESS_MIN_MEM_MB" ]; then
    echo "gnome-headless: só ${disp_mb} MB de memória disponível (mínimo ${GNOME_HEADLESS_MIN_MEM_MB} MB); não subo outro shell." >&2
    return 1
  fi
  swap_total="$(_meminfo_kb SwapTotal)"
  swap_livre="$(_meminfo_kb SwapFree)"
  if [ "${swap_total:-0}" -gt 0 ]; then
    uso=$(( (swap_total - swap_livre) * 100 / swap_total ))
    if [ "$uso" -gt "$GNOME_HEADLESS_MAX_SWAP_PCT" ]; then
      echo "gnome-headless: swap em ${uso}% (máximo ${GNOME_HEADLESS_MAX_SWAP_PCT}%); a máquina já está apertada, não subo outro shell." >&2
      return 1
    fi
  fi
}

_tem_systemd_usuario() {
  [ "${GNOME_HEADLESS_SEM_ESCOPO:-}" != 1 ] || return 1
  _em_ci && return 1
  command -v systemd-run >/dev/null 2>&1 || return 1
  systemctl --user show-environment >/dev/null 2>&1
}

# Máquina com GPU: o Shell de teste NÃO pode abrir a GPU de verdade (mutter abre /dev/dri/* e carrega o alocador
# da NVIDIA; shells de teste vazados já criaram contextos de GPU demais). Com bubblewrap o dbus de sessão e o Shell
# rodam num /dev novo, sem /dev/dri nem /dev/nvidia*, e sem o banco do udev: igual a uma VM de CI sem GPU.
_BWRAP_OK=
_bwrap_ok() {
  if [ -z "$_BWRAP_OK" ]; then
    _BWRAP_OK=nao
    if ! _em_ci && [ "${GNOME_HEADLESS_SEM_BWRAP:-}" != 1 ] && command -v bwrap >/dev/null 2>&1 \
      && bwrap --bind / / --dev /dev true >/dev/null 2>&1; then
      _BWRAP_OK=sim
    fi
  fi
  [ "$_BWRAP_OK" = sim ]
}

_gpu_exposta() {
  compgen -G '/dev/dri/*' >/dev/null 2>&1 || compgen -G '/dev/nvidia*' >/dev/null 2>&1
}

# Prefixo de comando que roda sem GPU (vazio quando não há bwrap: CI, ou máquina sem GPU).
_SEM_GPU=()
_preparar_sem_gpu() {
  _SEM_GPU=()
  if _bwrap_ok; then
    _SEM_GPU=(bwrap --bind / / --dev /dev)
    [ -d /run/udev ] && _SEM_GPU+=(--tmpfs /run/udev)
  fi
  return 0
}

_sem_gpu() {
  _preparar_sem_gpu
  ${_SEM_GPU[@]+"${_SEM_GPU[@]}"} "$@"
}

# Mata todo processo do usuário cujo ambiente tem EXATAMENTE o XDG_RUNTIME_DIR desta base (o shell e tudo que o
# dbus da base ativou). Nunca casa com a sessão real (o dela é /run/user/<uid>).
_matar_do_ambiente() {
  local base="$1" alvo p
  local -a pids=()
  alvo="XDG_RUNTIME_DIR=$base/runtime"
  for p in /proc/[0-9]*; do
    p="${p#/proc/}"
    [ "$p" = "$$" ] && continue
    [ -r "/proc/$p/environ" ] || continue
    if grep -azqxF -- "$alvo" "/proc/$p/environ" 2>/dev/null; then
      pids+=("$p")
    fi
  done
  [ "${#pids[@]}" -gt 0 ] || return 0
  kill -TERM "${pids[@]}" 2>/dev/null || true
  for _ in 1 2 3 4 5 6; do
    sleep 0.5
    local vivos=0
    for p in "${pids[@]}"; do
      [ -e "/proc/$p" ] && vivos=1
    done
    [ "$vivos" -eq 0 ] && return 0
  done
  kill -KILL "${pids[@]}" 2>/dev/null || true
}

# Vigia (sem systemd de usuário): dorme o prazo e derruba a base, se ainda for a mesma subida.
_vigia() {
  local base="$1" prazo="$2" token="$3"
  sleep "$prazo"
  [ "$(cat "$base/vigia.token" 2>/dev/null || true)" = "$token" ] || exit 0
  GNOME_HEADLESS_DENTRO_DO_ESCOPO= _stop "$base"
}

# Barramento de sistema só desta base (vazio): o shell de teste nunca conversa com o D-Bus de sistema da máquina.
_barramento_de_sistema_proprio() {
  local base="$1" sock="$1/system-bus-socket"
  cat >"$base/system-bus.conf" <<EOF
<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>system</type>
  <listen>unix:path=$sock</listen>
  <auth>EXTERNAL</auth>
  <policy context="default">
    <allow own="*"/>
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
  </policy>
</busconfig>
EOF
  dbus-daemon --config-file="$base/system-bus.conf" --nopidfile --fork --print-pid=1 >"$base/system-bus.pid"
  export DBUS_SYSTEM_BUS_ADDRESS="unix:path=$sock"
}

_cmd() {
  local cmd="${1:-}"
  case "$cmd" in
    start)
      local EXT="${2:?pasta da extensão}"
      local BASE
      BASE="$(_normalizar_base "${3:-$DEFAULT_BASE}")" || exit 1
      if [ -z "${GNOME_HEADLESS_DENTRO_DO_ESCOPO:-}" ]; then
        _guardas || exit 1
        if _tem_systemd_usuario; then
          # Escopo antigo desta base fora; o novo leva teto de memória (sem swap), de processos e de CPU, e prazo.
          _stop "$BASE" >/dev/null 2>&1 || true
          exec systemd-run --user --scope --quiet --collect --unit "$(_unidade_da_base "$BASE")" \
            -p "MemoryMax=$GNOME_HEADLESS_MEM_MAX" -p MemorySwapMax=0 -p TasksMax=1500 \
            -p "CPUQuota=$GNOME_HEADLESS_CPU_QUOTA" -p "RuntimeMaxSec=$GNOME_HEADLESS_MAX_SEC" \
            nice -n 10 env GNOME_HEADLESS_DENTRO_DO_ESCOPO=1 bash "$0" start "$EXT" "$BASE"
        fi
      fi
      # Ctrl+C (ou kill) durante a subida, que espera até 3 minutos o Shell ficar pronto: derruba a base em vez de
      # deixar o Shell, o dbus e os serviços dele (pesados) vivos até o vigia vencer.
      # Depois de pronto o Shell fica vivo de propósito (o `smoke` e o `stop` vêm em outro comando).
      trap 'trap - INT TERM; GNOME_HEADLESS_DENTRO_DO_ESCOPO= _stop "$BASE" >/dev/null 2>&1 || true; exit 130' INT TERM
      # Falhou no meio: não deixa nada vivo (o log da base continua lá para diagnóstico).
      _start "$EXT" "$BASE" || {
        local rc=$?
        trap - INT TERM
        GNOME_HEADLESS_DENTRO_DO_ESCOPO= _stop "$BASE" >/dev/null 2>&1 || true
        exit "$rc"
      }
      trap - INT TERM
      ;;
    smoke)
      local BASE
      BASE="$(_normalizar_base "${2:-$DEFAULT_BASE}")" || exit 1
      _smoke "$BASE"
      ;;
    eval)
      local JS="${2:?js}"
      local BASE
      BASE="$(_normalizar_base "${3:-$DEFAULT_BASE}")" || exit 1
      _eval "$JS" "$BASE"
      ;;
    stop)
      local BASE
      BASE="$(_normalizar_base "${2:-$DEFAULT_BASE}")" || exit 1
      _stop "$BASE"
      ;;
    limpar-tudo)
      # Último recurso: derruba toda base de teste desta pessoa (só processos com XDG_RUNTIME_DIR em /tmp ou /var/tmp).
      local d
      for d in /tmp/gs-test/* /var/tmp/gs-test-ci /tmp/gs-test-*; do
        [ -d "$d/runtime" ] && GNOME_HEADLESS_DENTRO_DO_ESCOPO= _stop "$d"
      done
      ;;
    _vigia)
      _vigia "$2" "$3" "$4"
      ;;
    _base-confere)
      # Só para os testes das guardas (sem subir nada): sai com 0 se a base ainda é a que foi validada.
      _base_ainda_vale "${2:?base}"
      ;;
    *)
      echo "uso: $0 start|smoke|eval|stop|limpar-tudo ..." >&2
      exit 2
      ;;
  esac
}

# PATH atual sem as pastas que moram dentro da casa (HOME) dada.
_path_sem_casa() {
  local casa="$1" resultado="" d
  local IFS=:
  for d in $PATH; do
    case "$d" in
      "$casa" | "$casa"/*) continue ;;
    esac
    resultado="${resultado:+$resultado:}$d"
  done
  printf '%s' "$resultado"
}

_start() {
  local EXT="$1" BASE="$2"
  # A base é apagada logo abaixo: a extensão não pode morar dentro dela.
  case "$(realpath -m -- "$EXT")/" in
    "$BASE"/*)
      echo "gnome-headless: a pasta da extensão ($EXT) não pode ficar dentro da base ($BASE): a base é apagada no start." >&2
      return 1
      ;;
  esac
  bash "$0" stop "$BASE" >/dev/null 2>&1 || true
  if ! _base_ainda_vale "$BASE"; then
    echo "gnome-headless: o caminho da base ($BASE) mudou para outro lugar (link?) desde que foi conferido; não apaguei nada." >&2
    return 1
  fi
  rm -rf "$BASE"
  mkdir -p "$BASE/runtime" "$BASE/data/gnome-shell/extensions" "$BASE/config/glib-2.0/settings" "$BASE/cache"
  chmod 700 "$BASE/runtime"
  # HOME só do teste, com um clippit-correct falso: o Shell nunca acha as ferramentas reais da pessoa.
  mkdir -p "$BASE/home/.local/bin"
  install -m 755 "$ROOT/scripts/tests/gnome/clippit-correct-falso.sh" "$BASE/home/.local/bin/clippit-correct"
  # Microfone e Tesseract de mentira (o ditado global e o OCR por região chamam pw-record e tesseract pelo PATH).
  install -m 755 "$ROOT/scripts/tests/gnome/pw-record-falso.py" "$BASE/home/.local/bin/pw-record"
  install -m 755 "$ROOT/scripts/tests/gnome/tesseract-falso.sh" "$BASE/home/.local/bin/tesseract"
  install -m 755 "$ROOT/scripts/tests/gnome/clippit-cofre-falso.py" "$BASE/home/.local/bin/clippit-cofre"
  # A busca também é de mentira (anota os argumentos e devolve lista vazia): nenhum banco de ninguém é aberto.
  install -m 755 "$ROOT/scripts/tests/gnome/clippit-busca-falso.sh" "$BASE/home/.local/bin/clippit-busca"
  # A captura de tela também (só anota que o Alt+P a chamou): nenhuma janela de verdade abre durante a fumaça.
  install -m 755 "$ROOT/scripts/tests/gnome/clippit-captura-falso.sh" "$BASE/home/.local/bin/clippit-captura"
  # Cópia da extensão (não link): mexer nos arquivos do repositório durante a fumaça não recarrega o Shell de teste.
  cp -a "$(realpath "$EXT")" "$BASE/data/gnome-shell/extensions/clippit-corretor@clippit"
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
    local casa_real="$HOME"
    export HOME="$BASE/home"
    export XDG_RUNTIME_DIR="$BASE/runtime" XDG_DATA_HOME="$BASE/data" XDG_CONFIG_HOME="$BASE/config" XDG_CACHE_HOME="$BASE/cache"
    export XDG_DATA_DIRS=/usr/local/share:/usr/share GSETTINGS_BACKEND=keyfile
    # Nada que more na casa de verdade da pessoa (~/.local/bin com clippit-busca, clippit-dashboard…) fica no PATH:
    # o Shell de teste só enxerga o sistema e as ferramentas falsas; no CI também não há ferramentas instaladas.
    export PATH="$BASE/home/.local/bin:$(_path_sem_casa "$casa_real")"
    export CLIPPIT_BUSCA="$BASE/home/.local/bin/clippit-busca"
    # A pasta de aplicativos da pessoa precisa existir antes do Shell subir: é ela que o GIO vigia para avisar que
    # chegou um app (a seção _busca põe .desktop de mentira aqui depois).
    mkdir -p "$XDG_DATA_HOME/applications"
    # Nunca a GPU de verdade (a NVIDIA do desenvolvedor já falhou por falta de memória com shells de teste):
    # Mesa por software e só o EGL da Mesa, mesmo onde há outros fornecedores instalados.
    export LIBGL_ALWAYS_SOFTWARE=1 GALLIUM_DRIVER=llvmpipe __GLX_VENDOR_LIBRARY_NAME=mesa
    local egl_mesa
    for egl_mesa in /usr/share/glvnd/egl_vendor.d/50_mesa.json /etc/glvnd/egl_vendor.d/50_mesa.json; do
      if [ -f "$egl_mesa" ]; then
        export __EGL_VENDOR_LIBRARY_FILENAMES="$egl_mesa"
        break
      fi
    done
    if [ -f "$BASE/system-env.sh" ]; then
      # shellcheck disable=SC1090
      . "$BASE/system-env.sh"
    else
      unset XDG_SESSION_ID XDG_SEAT XDG_VTNR XDG_SESSION_TYPE XDG_CURRENT_DESKTOP
      if [ -n "${DBUS_SYSTEM_BUS_ADDRESS:-}" ]; then
        export DBUS_SYSTEM_BUS_ADDRESS   # quem chamou escolheu o barramento de sistema
      else
        _barramento_de_sistema_proprio "$BASE"
      fi
    fi
    unset WAYLAND_DISPLAY DISPLAY
    local SAIDA DBUS_SESSION_BUS_ADDRESS DBUS_SESSION_BUS_PID
    SAIDA="$(_sem_gpu dbus-daemon --session --fork --print-address=1 --print-pid=1)"
    DBUS_SESSION_BUS_ADDRESS="$(echo "$SAIDA" | sed -n 1p)"
    DBUS_SESSION_BUS_PID="$(echo "$SAIDA" | sed -n 2p)"
    export DBUS_SESSION_BUS_ADDRESS
    echo "export DBUS_SESSION_BUS_ADDRESS='$DBUS_SESSION_BUS_ADDRESS' DBUS_SESSION_BUS_PID=$DBUS_SESSION_BUS_PID" > "$BASE/env.sh"
    [ -f "$BASE/system-env.sh" ] && cat "$BASE/system-env.sh" >> "$BASE/env.sh"
    echo "$major" > "$BASE/shell-major.txt"
    # O bash do meio grava o próprio pid e vira o Shell (exec): shell.pid é o pid de verdade, com ou sem bwrap.
    _preparar_sem_gpu
    # GNOME_HEADLESS_GDB=1: só para investigar um Shell que morre sem dizer por quê (o canário do GNOME 47). Roda sob o
    # gdb em lote, que imprime no shell.log como o Shell terminou e a pilha da thread que caiu.
    local depurador=()
    if [ "${GNOME_HEADLESS_GDB:-}" = 1 ]; then
      depurador=(gdb -q -batch -ex 'set pagination off' -ex 'set confirm off' -ex run -ex 'bt 30' --args)
    fi
    local monitores=() tamanho
    for tamanho in ${GNOME_HEADLESS_MONITOR:-1280x800}; do
      monitores+=(--virtual-monitor "$tamanho")
    done
    setsid nohup ${_SEM_GPU[@]+"${_SEM_GPU[@]}"} bash -c 'echo $$ >"$1"; shift; exec "$@"' _ "$BASE/shell.pid" \
      stdbuf -oL -eL ${depurador[@]+"${depurador[@]}"} "$GNOME_SHELL_BIN" --wayland --headless --no-x11 --unsafe-mode \
      "${monitores[@]}" \
      > "$BASE/shell.log" 2>&1 &
  )
  if [ -z "${GNOME_HEADLESS_DENTRO_DO_ESCOPO:-}" ]; then
    local token
    token="$$-$(date +%s%N)"
    echo "$token" >"$BASE/vigia.token"
    setsid nohup bash "$0" _vigia "$BASE" "$GNOME_HEADLESS_MAX_SEC" "$token" >/dev/null 2>&1 </dev/null &
    echo $! >"$BASE/vigia.pid"
  fi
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
    # Um Shell que já morreu não vai ficar pronto: não espera os minutos todos (no GNOME 47 do CI ele morria e a
    # espera era de 3 minutos para nada).
    if _shell_morreu "$BASE"; then
      echo "shell: o processo do Shell morreu antes de a extensão carregar ($(_shell_motivo_da_morte "$BASE")); fim do log:" >&2
      tail -60 "$BASE/shell.log" >&2
      return 1
    fi
  done
  echo "shell NÃO ficou pronto; fim do log:" >&2
  tail -30 "$BASE/shell.log" >&2
  _diagnostico_sem_pronto "$BASE" >&2 || true
  return 1
}

# O Shell já morreu (zumbi ou sumido)? Se ainda não há arquivo de pid (acabou de subir), considera vivo.
_shell_morreu() {
  local pid estado
  pid="$(cat "$1/shell.pid" 2>/dev/null || true)"
  [ -n "$pid" ] || return 1
  [ -d "/proc/$pid" ] || return 0
  estado="$(sed 's/.*) //' "/proc/$pid/stat" 2>/dev/null | awk '{print $1}')"
  [ "$estado" = Z ]
}

# Como o Shell morreu: o código de saída que o kernel guarda no zumbi (campo 52 do /proc/<pid>/stat).
_shell_motivo_da_morte() {
  local pid cod
  pid="$(cat "$1/shell.pid" 2>/dev/null || true)"
  if [ -z "$pid" ] || [ ! -d "/proc/$pid" ]; then
    echo "o processo sumiu sem deixar o código de saída"
    return 0
  fi
  cod="$(sed 's/.*) //' "/proc/$pid/stat" 2>/dev/null | awk '{print $50}')"
  if [ -z "$cod" ]; then
    echo "código de saída desconhecido"
  elif [ $((cod & 127)) -ne 0 ]; then
    echo "morto pelo sinal $((cod & 127))"
  else
    echo "saiu com o código $((cod >> 8))"
  fi
}

# O Shell subiu mas a extensão não carregou: o que ele diz de si (se ainda responder) e quem está vivo na base.
_diagnostico_sem_pronto() {
  local BASE="$1" ev
  echo "diagnóstico: perguntando ao Shell (20 s no máximo)..."
  ev="$(timeout 20 bash "$0" eval "$(_ler_js diagnostico-sem-pronto.js)" "$BASE" 2>&1 || true)"
  echo "diagnóstico: ${ev:-sem resposta: o Shell está travado ou não atende o Eval}"
  # O processo do Shell em si (o pid gravado na subida; a linha de comando dele não traz o nome da base).
  local pid t
  pid="$(cat "$BASE/shell.pid" 2>/dev/null || true)"
  if [ -n "$pid" ] && [ -d "/proc/$pid" ]; then
    # Estado e CPU (utime+stime em ticks) agora e 3 s depois: parado esperando algo ou girando sem parar?
    local c1 c2
    c1="$(sed 's/.*) //' "/proc/$pid/stat" 2>/dev/null | awk '{print $12+$13}')"
    sleep 3
    c2="$(sed 's/.*) //' "/proc/$pid/stat" 2>/dev/null | awk '{print $12+$13}')"
    echo "diagnóstico: Shell pid $pid vivo; CPU (ticks) ${c1:-?} -> ${c2:-?} em 3 s; threads (estado, onde dorme):"
    for t in /proc/"$pid"/task/*; do
      printf '  %s %s estado=%s wchan=%s\n' "$(basename "$t")" "$(cat "$t/comm" 2>/dev/null)" \
        "$(sed 's/.*) //' "$t/stat" 2>/dev/null | awk '{print $1}')" "$(cat "$t/wchan" 2>/dev/null)"
    done | grep -vE 'llvmpipe-|JS Helper' | head -n 30
  else
    echo "diagnóstico: o processo do Shell (pid ${pid:-?}) NÃO está mais vivo: saiu ou caiu sem escrever no log"
  fi
  # Tráfego no barramento de sessão por 4 s: se há alguém conversando, quem e sobre o quê.
  if command -v dbus-monitor >/dev/null 2>&1; then
    echo "diagnóstico: tráfego no barramento de sessão por 4 s:"
    (
      # shellcheck disable=SC1090
      . "$BASE/env.sh"
      timeout 4 dbus-monitor --session 2>&1 | head -n 40
    ) || true
  fi
  return 0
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
  _esperar_log "$log" "$mark" 'ocr r[^ ]*: 18 caracteres copiados (300x150+200+200)' 40 || {
    echo "smoke: o que o Shell entregou à sobreposição do OCR (linhas ocr-diag):" >&2
    tail -n +"$mark" "$log" | grep 'ocr-diag' >&2 || echo "(nenhuma linha ocr-diag)" >&2
    return 1
  }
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

# Chama com.clippit.Lancador.Capturar(pasta) no Shell do teste e imprime a resposta (ou o erro do D-Bus).
_dbus_capturar() {
  local BASE="$1" pasta="$2"
  # shellcheck disable=SC1090
  . "$BASE/env.sh"
  XDG_RUNTIME_DIR="$BASE/runtime" gdbus call --session --dest com.clippit.Lancador --object-path /com/clippit/Lancador \
    --method com.clippit.Lancador.Capturar "$pasta"
}

# Captura de tela (Alt+P), com o clippit-captura falso: a tecla vem reservada de fábrica e `captura = false` a solta, o
# Alt+P de verdade (teclado virtual) chama o programa, o D-Bus Capturar entrega uma foto por monitor e recusa qualquer
# pasta que não seja a dele, e com o histórico do Clippit aberto a foto sai com ele.
_captura() {
  local BASE="$1" log="$BASE/shell.log" mark0 i ev n ruim
  local chamadas="$BASE/runtime/clippit-captura-falso/chamadas.log"
  local trabalho="$BASE/runtime/clippit-captura" pasta="$BASE/runtime/clippit-captura/fumaca" alvo="$BASE/captura-alvo"
  mark0="$(_marca "$log")"
  rm -rf "$BASE/runtime/clippit-captura-falso" "$trabalho" "$alvo"

  # Ligada de fábrica: sem a chave no arquivo a tecla já fica reservada. `captura = false` a solta, para quem quer a tecla
  # livre para outros programas.
  _conf "$BASE" '# sem a chave captura: vale o padrão'
  _esperar_atalhos "$BASE" 'captura=1' || return 1
  _conf "$BASE" 'captura = false'
  _esperar_atalhos "$BASE" 'captura=0' || return 1
  _conf "$BASE" 'captura = true'
  _esperar_atalhos "$BASE" 'captura=1' || return 1

  # Alt+P de verdade: a tecla reservada chama o programa.
  _exigir_ok "$BASE" captura-tecla.js 's/__TECLA__/KEY_p/; s/__MODS__/KEY_Alt_L/' || return 1
  for i in $(seq 1 20); do
    grep -qs '^chamado' "$chamadas" && break
    sleep 0.5
  done
  grep -qs '^chamado args= ' "$chamadas" || { echo "smoke: o Alt+P não chamou o clippit-captura" >&2; return 1; }
  # Com o "ticket" de ativação o GNOME deixa a janela nova pegar o foco (sem ele o Esc podia não chegar nela).
  grep -qs '^chamado args= ticket=sim$' "$chamadas" \
    || { echo "smoke: o clippit-captura nasceu sem o ticket de ativação do Shell ($(tail -1 "$chamadas"))" >&2; return 1; }

  # Uma foto por monitor, em PNG de uso só do dono, e o manifesto que o programa lê.
  mkdir -p -m 700 "$trabalho" "$pasta"
  ev="$(_dbus_capturar "$BASE" "$pasta" 2>&1)" || { echo "smoke: Capturar falhou: $ev" >&2; return 1; }
  python3 - "$ev" "$pasta" <<'PY' || { echo "smoke: o manifesto ou os PNG da captura estão errados: $ev" >&2; return 1; }
import ast, json, os, stat, struct, sys

bruto, pasta = sys.argv[1], sys.argv[2]
itens = json.loads(ast.literal_eval(bruto.strip())[0])
if not itens:
    sys.exit("manifesto vazio")
for i, item in enumerate(itens):
    if item["arquivo"] != f"{pasta}/mon{i}.png":
        sys.exit(f"arquivo inesperado: {item['arquivo']}")
    if item["largura"] <= 0 or item["altura"] <= 0 or item["escala"] <= 0:
        sys.exit(f"tamanho ou escala inválidos: {item}")
    modo = stat.S_IMODE(os.stat(item["arquivo"]).st_mode)
    if modo != 0o600:
        sys.exit(f"{item['arquivo']} está com modo {modo:o}, não 600")
    with open(item["arquivo"], "rb") as f:
        cabecalho = f.read(24)
    if cabecalho[:8] != b"\x89PNG\r\n\x1a\n":
        sys.exit(f"{item['arquivo']} não é um PNG")
    largura, altura = struct.unpack(">II", cabecalho[16:24])
    if largura < item["largura"] or altura < item["altura"]:
        sys.exit(f"o PNG ({largura}x{altura}) é menor que o monitor ({item['largura']}x{item['altura']})")
PY

  # Só a pasta de trabalho do programa: nada de outro lugar, de "..", de subpasta nem de link que aponte para fora.
  mkdir -p "$alvo"
  ln -s "$alvo" "$trabalho/enlace"
  for ruim in "$alvo" "$trabalho/../captura-alvo" "$trabalho/enlace" "$pasta/sub" "$trabalho" "$trabalho/inexistente"; do
    if ev="$(_dbus_capturar "$BASE" "$ruim" 2>&1)"; then
      echo "smoke: Capturar aceitou a pasta $ruim: $ev" >&2
      return 1
    fi
  done
  [ -z "$(ls -A "$alvo")" ] || { echo "smoke: Capturar escreveu fora da pasta de trabalho dele" >&2; return 1; }

  # Com o histórico do Clippit aberto, o Alt+P não o apaga: ele está na foto, mesmo fechando logo depois da tecla.
  _captura_foto_do_lancador "$BASE" || return 1

  # Desligar solta a tecla na hora: o Alt+P deixa de chamar o programa.
  _conf "$BASE" 'captura = false'
  _esperar_atalhos "$BASE" 'captura=0' || return 1
  n="$(wc -l < "$chamadas")"
  _exigir_ok "$BASE" captura-tecla.js 's/__TECLA__/KEY_p/; s/__MODS__/KEY_Alt_L/' || return 1
  sleep 1.5
  [ "$(wc -l < "$chamadas")" = "$n" ] || { echo "smoke: o Alt+P chamou o programa com a captura desligada" >&2; return 1; }

  rm -rf "$trabalho" "$alvo"
  sleep 0.5
  tail -n +"$mark0" "$log" >"$BASE/captura-tail.log"
  _log_failures "$BASE/captura-tail.log" "captura de tela" || return 1
}

# O estado do lançador do Clippit (captura-lancador.js), em JSON.
_lancador_estado() {
  _captura_estado "$1" captura-lancador.js
}

# Abre uma tela do lançador (historico, root, ia) pelo D-Bus, como o atalho do Clippit faz, e espera ele estar aberto, com
# o teclado preso (é assim que ele fica de verdade) e a animação de abrir terminada. Imprime o estado.
_lancador_abrir() {
  local BASE="$1" tela="$2" i json
  # shellcheck disable=SC1090
  . "$BASE/env.sh"
  XDG_RUNTIME_DIR="$BASE/runtime" gdbus call --session --dest com.clippit.Lancador --object-path /com/clippit/Lancador \
    --method com.clippit.Lancador.Abrir "$tela" >/dev/null || { echo "smoke: o D-Bus Abrir falhou ($tela)" >&2; return 1; }
  for i in $(seq 1 30); do
    json="$(_lancador_estado "$BASE" || true)"
    if [ -n "$json" ] && python3 -c 'import json, sys; e = json.loads(sys.argv[1]); sys.exit(0 if e.get("aberto") and e.get("segura") else 1)' "$json"; then
      sleep 0.8
      _lancador_estado "$BASE"
      return 0
    fi
    sleep 0.5
  done
  echo "smoke: o lançador não abriu ($tela): $json" >&2
  return 1
}

# Fotografa um retângulo (x y largura altura, em unidades do Shell) para o PNG $6, como a pessoa vê a tela, e espera o
# arquivo ficar completo.
_captura_foto_area() {
  local BASE="$1" x="$2" y="$3" w="$4" h="$5" arquivo="$6" i
  rm -f "$arquivo"
  _exigir_ok "$BASE" captura-foto-area.js "s|__X__|$x|; s|__Y__|$y|; s|__LARGURA__|$w|; s|__ALTURA__|$h|; s|__ARQUIVO__|$arquivo|" || return 1
  for i in $(seq 1 40); do
    if [ -s "$arquivo" ] && tail -c 8 "$arquivo" | grep -aq IEND; then
      return 0
    fi
    sleep 0.25
  done
  echo "smoke: a foto de referência não ficou pronta: $arquivo" >&2
  return 1
}

# Em que monitor está o ponto $2,$3 (unidades do Shell). Imprime: índice, x, y, largura, altura e escala dele.
_captura_monitor_do_ponto() {
  local BASE="$1" x="$2" y="$3" janelas
  janelas="$(_captura_estado "$BASE")" || { echo "smoke: o Shell não respondeu sobre os monitores" >&2; return 1; }
  python3 - "$janelas" "$x" "$y" <<'PY'
import json, sys

monitores = json.loads(sys.argv[1])["monitores"]
x, y = int(sys.argv[2]), int(sys.argv[3])
for i, m in enumerate(monitores):
    if m["x"] <= x < m["x"] + m["w"] and m["y"] <= y < m["y"] + m["h"]:
        print(i, m["x"], m["y"], m["w"], m["h"], int(m["escala"]))
        break
else:
    sys.exit(f"o ponto {x},{y} não está em nenhum monitor")
PY
}

# Confere que a foto PNG $2 mostra o que a referência $10 mostra (o histórico do Clippit aberto) e não o que a $11 mostra
# (a tela sem ele), no retângulo $6,$7 $8x$9 (unidades do Shell). A foto começa em $3,$4 e cobre $5 unidades de largura (o
# monitor inteiro, ou um recorte). A diferença média por canal (0 a 255) para a referência certa tem que ser pelo menos
# quatro vezes menor que para a errada, e as duas referências têm que ser bem diferentes entre si (senão o teste não
# distinguiria nada).
_captura_comparar() {
  local BASE="$1" foto="$2" fx="$3" fy="$4" flargura="$5" x="$6" y="$7" w="$8" h="$9" com="${10}" sem="${11}" js resultado
  js="$(_ler_js captura-comparar.js | sed "s|__FOTO_X__|$fx|g; s|__FOTO_Y__|$fy|g; s|__FOTO_LARGURA__|$flargura|g; s|__FOTO__|$foto|g; s|__COM__|$com|g; s|__SEM__|$sem|g; s|__X__|$x|g; s|__Y__|$y|g; s|__LARGURA__|$w|g; s|__ALTURA__|$h|g")"
  resultado="$(_eval_json "$js" "$BASE")" || { echo "smoke: o Shell não respondeu à comparação das fotos" >&2; return 1; }
  python3 - "$resultado" <<'PY' || { echo "smoke: a foto da captura não mostra o histórico do Clippit aberto: $resultado" >&2; return 1; }
import json, sys

r = json.loads(sys.argv[1])
if "erro" in r:
    sys.exit(r["erro"])
if r["referencias"] < 4:
    sys.exit(f"as duas referências são parecidas demais ({r['referencias']}): o teste não distingue com e sem o histórico")
if r["comLancador"] * 4 > r["semLancador"]:
    sys.exit(f"a foto não se parece com a tela com o histórico aberto: {r}")
PY
}

# Alt+P com o histórico do Clippit aberto: a foto que a captura recebe tem o histórico, mesmo que ele feche logo depois da
# tecla. Era o que se perdia: o lançador ficava transparente na hora de fotografar e a captura nunca o pegava. A foto sai
# no instante da tecla, então a prova é fechar o histórico DEPOIS do Alt+P e só então pedir a foto (o D-Bus Capturar).
_captura_foto_do_lancador() {
  local BASE="$1" chamadas="$BASE/runtime/clippit-captura-falso/chamadas.log"
  local pasta="$BASE/runtime/clippit-captura/lancador"
  local com="$BASE/captura-ref-com.png" sem="$BASE/captura-ref-sem.png"
  local estado x y w h i mx my mw mh escala n k
  estado="$(_lancador_abrir "$BASE" historico)" || return 1
  read -r x y w h < <(python3 -c 'import json, sys; e = json.loads(sys.argv[1]); print(e["x"], e["y"], e["w"], e["h"])' "$estado")
  read -r i mx my mw mh escala < <(_captura_monitor_do_ponto "$BASE" "$x" "$y") || return 1
  _captura_foto_area "$BASE" "$x" "$y" "$w" "$h" "$com" || return 1
  n="$(wc -l < "$chamadas")"
  _exigir_ok "$BASE" captura-tecla.js 's/__TECLA__/KEY_p/; s/__MODS__/KEY_Alt_L/' || return 1
  for k in $(seq 1 20); do
    [ "$(wc -l < "$chamadas")" -gt "$n" ] && break
    sleep 0.25
  done
  [ "$(wc -l < "$chamadas")" -gt "$n" ] || { echo "smoke: o Alt+P com o histórico aberto não chamou o clippit-captura" >&2; return 1; }
  _exigir_ok "$BASE" lancador-fechar.js || return 1
  sleep 0.6
  _captura_foto_area "$BASE" "$x" "$y" "$w" "$h" "$sem" || return 1
  mkdir -p -m 700 "$pasta"
  _dbus_capturar "$BASE" "$pasta" >/dev/null 2>&1 || { echo "smoke: Capturar falhou depois do Alt+P com o histórico aberto" >&2; return 1; }
  _captura_comparar "$BASE" "$pasta/mon$i.png" "$mx" "$my" "$mw" "$x" "$y" "$w" "$h" "$com" "$sem" || return 1
  rm -rf "$pasta" "$com" "$sem"
}

# Solta o teclado do Shell (teclado-livre.js: a Visão Geral e os menus do painel que a fumaça deixou abertos) e espera
# não haver mais grab modal. Com um grab ativo (a fumaça abre o menu do indicador e não o fecha) o Shell fica com todas
# as teclas: o primeiro Esc só fecha o menu, e o programa com o foco recebe apenas as teclas seguintes. O Shell até diz
# que a janela do programa tem o foco, mas o wl_keyboard.enter não vem.
_soltar_teclado_do_shell() {
  local BASE="$1" i ev=""
  _exigir_ok "$BASE" teclado-livre.js || return 1
  for i in $(seq 1 30); do
    ev="$(_eval '(Main.overview.visible || Main.modalCount > 0) ? "PRESO" : "LIVRE"' "$BASE" 2>&1 || true)"
    grep -q '"LIVRE"' <<<"$ev" && return 0
    sleep 0.5
  done
  echo "smoke: o Shell continua com o teclado preso (Visão Geral ou outro grab modal): $ev" >&2
  return 1
}

# Quantos pixels da tela cabem numa unidade de coordenada do Shell (a do ponteiro e das janelas). No modo de layout
# lógico, o de um GNOME de verdade com escala, a unidade é a lógica e vale `escala` pixels; no modo físico, o dos
# monitores virtuais do Shell de teste, a coordenada já é o pixel e a escala só vai para o programa. Quem diz o modo é o
# Mutter (DisplayConfig). Sem resposta, vale a escala.
_captura_pixels_por_unidade() {
  local BASE="$1" escala="$2" estado
  # shellcheck disable=SC1090
  . "$BASE/env.sh"
  estado="$(XDG_RUNTIME_DIR="$BASE/runtime" gdbus call --session --dest org.gnome.Mutter.DisplayConfig \
    --object-path /org/gnome/Mutter/DisplayConfig --method org.gnome.Mutter.DisplayConfig.GetCurrentState 2>/dev/null)" \
    || { echo "$escala"; return 0; }
  if grep -q "'layout-mode': <uint32 2>" <<<"$estado"; then
    echo 1
  else
    echo "$escala"
  fi
}

# Avalia o JS no Shell e imprime em JSON o objeto que ele responde (o Eval devolve `(true, '<json>')`); sem saída se o
# Shell não respondeu.
_eval_json() {
  local JS="$1" BASE="$2" ev
  ev="$(_eval "$JS" "$BASE" 2>/dev/null)" || return 1
  python3 - "$ev" <<'PY'
import re, sys

m = re.fullmatch(r"\(true, '(.*)'\)", sys.argv[1].strip(), re.S)
if not m:
    sys.exit(1)
print(m.group(1))
PY
}

# O estado das janelas do clippit-captura de verdade no Shell (captura-janelas.js), em JSON; sem saída se o Shell não
# respondeu. Com $2 devolve o de outro script de scripts/tests/gnome que responda um objeto do mesmo jeito
# (captura-lancador.js: o lançador do Clippit).
_captura_estado() {
  local BASE="$1" js="${2:-captura-janelas.js}"
  _eval_json "$(_ler_js "$js")" "$BASE"
}

# Espera (até ~15 s) a captura ter exatamente $2 janelas. Imprime o último estado; só tem sucesso se chegou lá.
_captura_esperar_janelas() {
  local BASE="$1" quer="$2" i json="" n
  for i in $(seq 1 30); do
    json="$(_captura_estado "$BASE" || true)"
    if [ -n "$json" ]; then
      n="$(python3 -c 'import json, sys; print(len(json.loads(sys.argv[1])["janelas"]))' "$json")"
      if [ "$n" = "$quer" ]; then
        printf '%s' "$json"
        return 0
      fi
    fi
    sleep 0.5
  done
  printf '%s' "$json"
  return 1
}

# Com a captura aberta: uma janela em tela cheia por monitor, cada uma cobrindo exatamente o seu monitor, e o foco do
# teclado em uma delas (sem foco o Esc e o Enter não chegariam ao programa).
_captura_conferir_janelas() {
  python3 - "$1" <<'PY'
import json, sys

e = json.loads(sys.argv[1])
janelas, monitores = e["janelas"], e["monitores"]
if len(janelas) != len(monitores):
    sys.exit(f"{len(janelas)} janela(s) para {len(monitores)} monitor(es)")
usados = set()
for j in janelas:
    if not j["telaCheia"]:
        sys.exit(f"janela que não está em tela cheia: {j}")
    i = j["monitor"]
    if not 0 <= i < len(monitores) or i in usados:
        sys.exit(f"monitor repetido ou inexistente: {j}")
    usados.add(i)
    m, r = monitores[i], j["retangulo"]
    if (r["x"], r["y"], r["w"], r["h"]) != (m["x"], m["y"], m["w"], m["h"]):
        sys.exit(f"a janela do monitor {i} ocupa {r}, e o monitor é {m}")
com_foco = [j for j in janelas if j["foco"]]
if len(com_foco) != 1 or e["focoDe"] != "com.clippit.Captura":
    sys.exit(f"o foco do teclado não está na captura (foco de {e['focoDe']}, {len(com_foco)} janela(s) dela com foco)")
PY
}

# Alt+P (teclado virtual) e espera a captura ficar como deve (até ~15 s). As janelas aparecem primeiro e só depois ganham o
# tamanho da tela e o foco (com dois monitores a primeira resposta chegou com as duas ainda em 0x0): vale o primeiro estado
# que passa em _captura_conferir_janelas.
_captura_abrir() {
  local BASE="$1" json="" erro="" i
  _exigir_ok "$BASE" captura-tecla.js 's/__TECLA__/KEY_p/; s/__MODS__/KEY_Alt_L/' || return 1
  for i in $(seq 1 30); do
    json="$(_captura_estado "$BASE" || true)"
    if [ -n "$json" ] && erro="$(_captura_conferir_janelas "$json" 2>&1)"; then
      return 0
    fi
    sleep 0.5
  done
  echo "smoke: as janelas da captura não ficaram certas depois do Alt+P (${erro:-o Shell não respondeu}): $json" >&2
  return 1
}

# Espera as janelas sumirem. Com $3 = sair, o programa também tem que ter saído (com a imagem copiada pelo GTK ele
# pode ficar vivo, sem janela, segurando a área de transferência).
_captura_esperar_fechar() {
  local BASE="$1" quando="$2" sair="${3:-}" i json
  json="$(_captura_esperar_janelas "$BASE" 0)" || {
    echo "smoke: a captura não fechou ($quando): $json" >&2
    return 1
  }
  [ "$sair" = sair ] || return 0
  for i in $(seq 1 20); do
    pgrep -f "$BASE/home/.local/bin/clippit-captura" >/dev/null || return 0
    sleep 0.25
  done
  echo "smoke: a captura fechou as janelas ($quando), mas o programa não saiu" >&2
  return 1
}

# Espera o mouse virtual terminar os passos de captura-mouse.js.
_captura_esperar_mouse() {
  local BASE="$1" i ev
  for i in $(seq 1 60); do
    ev="$(_eval 'globalThis._clippitCapturaMouse' "$BASE" 2>&1 || true)"
    grep -q '"ok"' <<<"$ev" && return 0
    grep -q '"falha' <<<"$ev" && break
    sleep 0.25
  done
  echo "smoke: o mouse virtual não terminou o arrasto: $ev" >&2
  return 1
}

# Lê a imagem da área de transferência do Shell e confere que é um PNG de $2 x $3 pixels.
_captura_conferir_clipboard() {
  local BASE="$1" largura="$2" altura="$3" i ev=""
  # O programa copia por um processo à parte (wl-copy), que pode demorar um instante a assumir a área de transferência:
  # lê de novo enquanto ela vier vazia.
  for _ in $(seq 1 10); do
    _exigir_ok "$BASE" captura-clipboard.js || return 1
    for i in $(seq 1 30); do
      ev="$(_eval "$(_ler_js captura-clipboard-resultado.js)" "$BASE" 2>&1 || true)"
      grep -q 'ESPERA' <<<"$ev" || break
      sleep 0.25
    done
    grep -q "(true, '\"[A-Za-z0-9+/=][A-Za-z0-9+/=]*\"')" <<<"$ev" && break
    sleep 0.5
  done
  # A resposta (o PNG em base64) passa de 128 KB: não cabe num argumento, vai por arquivo.
  printf '%s' "$ev" >"$BASE/captura-clipboard.txt"
  python3 - "$BASE/captura-clipboard.txt" "$largura" "$altura" <<'PY'
import base64, re, struct, sys

resposta = open(sys.argv[1]).read()
m = re.fullmatch(r"\(true, '\"([A-Za-z0-9+/=]*)\"'\)", resposta.strip())
if not m:
    sys.exit(f"resposta inesperada do Shell: {resposta[:200]}")
if not m.group(1):
    sys.exit("a área de transferência não tem imagem")
dados = base64.b64decode(m.group(1))
if dados[:8] != b"\x89PNG\r\n\x1a\n":
    sys.exit("o que foi copiado não é um PNG")
# Fica guardado ao lado (captura-clipboard.png) para quem quiser olhar o recorte ou comparar o conteúdo.
open(sys.argv[1][: -len(".txt")] + ".png", "wb").write(dados)
largura, altura = struct.unpack(">II", dados[16:24])
quer = (int(sys.argv[2]), int(sys.argv[3]))
if (largura, altura) != quer:
    sys.exit(f"o recorte copiado tem {largura}x{altura} px, e eram esperados {quer[0]}x{quer[1]}")
PY
}

# Alt+P com o histórico do Clippit aberto, com o programa de verdade. O histórico segura o teclado e o mouse do Shell (grab
# modal) e, enquanto fizer isso, nenhuma janela de programa recebe nada (o Shell até diz que ela tem o foco): ele precisa sair
# da frente quando a captura aparece, e o foco passar para ela (o _captura_abrir já exige as janelas certas e o foco nelas).
# A foto, tirada no instante da tecla, mostra o histórico: arrastar sobre ele e copiar dá um recorte com o conteúdo dele.
_captura_com_lancador() {
  local BASE="$1" estado x y w h rx ry rw=400 rh=300 i k mon mx my mw mh escala pixels
  local com="$BASE/captura-ref-com.png" sem="$BASE/captura-ref-sem.png"
  estado="$(_lancador_abrir "$BASE" historico)" || return 1
  read -r x y w h < <(python3 -c 'import json, sys; e = json.loads(sys.argv[1]); print(e["x"], e["y"], e["w"], e["h"])' "$estado")
  # O recorte começa 300 à direita e 120 abaixo do canto do painel: o miolo dele, onde ficam a lista e a prévia.
  rx=$((x + 300))
  ry=$((y + 120))
  read -r i mx my mw mh escala < <(_captura_monitor_do_ponto "$BASE" "$rx" "$ry") || return 1
  _captura_foto_area "$BASE" "$rx" "$ry" "$rw" "$rh" "$com" || return 1
  _captura_abrir "$BASE" || { echo "smoke: com o histórico aberto a captura não ganhou o foco do teclado" >&2; return 1; }
  # O histórico saiu da frente e soltou o teclado e o mouse (nenhum grab modal).
  for k in $(seq 1 20); do
    estado="$(_lancador_estado "$BASE" || true)"
    if [ -n "$estado" ] && python3 -c 'import json, sys; e = json.loads(sys.argv[1]); sys.exit(0 if not e["aberto"] and e["modais"] == 0 else 1)' "$estado"; then
      break
    fi
    sleep 0.25
  done
  python3 -c 'import json, sys; e = json.loads(sys.argv[1]); sys.exit(0 if not e["aberto"] and e["modais"] == 0 else 1)' "$estado" \
    || { echo "smoke: o histórico continuou por cima da captura ou segurando o teclado: $estado" >&2; return 1; }
  # Arrasta sobre o histórico congelado e copia: o recorte tem o tamanho certo e o que o histórico mostrava.
  sleep 0.5
  _exigir_ok "$BASE" captura-mouse.js \
    "s/__PASSOS__/[[\"m\",$rx,$ry],[\"d\"],[\"m\",$((rx + 200)),$((ry + 150))],[\"m\",$((rx + rw)),$((ry + rh))],[\"u\"]]/" \
    || return 1
  _captura_esperar_mouse "$BASE" || return 1
  sleep 0.5
  _exigir_ok "$BASE" captura-tecla.js 's/__TECLA__/KEY_Return/; s/__MODS__//' || return 1
  _captura_esperar_fechar "$BASE" "Enter sobre o histórico" || return 1
  pixels="$(_captura_pixels_por_unidade "$BASE" "$escala")"
  _captura_conferir_clipboard "$BASE" $((rw * pixels)) $((rh * pixels)) \
    || { echo "smoke: o recorte sobre o histórico está errado" >&2; return 1; }
  _captura_foto_area "$BASE" "$rx" "$ry" "$rw" "$rh" "$sem" || return 1
  _captura_comparar "$BASE" "$BASE/captura-clipboard.png" "$rx" "$ry" "$rw" "$rx" "$ry" "$rw" "$rh" "$com" "$sem" || return 1
  rm -f "$com" "$sem"
}

# A captura de tela de verdade (o binário compilado em GNOME_HEADLESS_CAPTURA_BIN, no lugar do falso) num Shell de
# verdade: o Alt+P abre uma janela em tela cheia por monitor, cada uma no seu, com o foco do teclado; o Esc fecha de
# primeira e o programa sai; um segundo Alt+P fecha; e arrastar com o mouse e apertar Enter copia o recorte do tamanho
# certo (em pixels reais, com a escala do monitor) e fecha. Não entra no padrão: precisa do programa compilado (CI do
# GNOME não compila Rust). Para repetir só esta:
#   GNOME_HEADLESS_CAPTURA_BIN=target/debug/clippit-captura GNOME_HEADLESS_SECOES=_captura_app \
#     scripts/tests/gnome-headless.sh smoke
# Com GNOME_HEADLESS_MONITOR="1280x800 1024x768" a captura tem duas janelas e o arrasto roda em cada monitor.
# Escala: o monitor virtual do GNOME 46 nasce com escala 1. Para ver a escala 2 aplique-a no Shell já de pé, por exemplo
#   gdbus call --session --dest org.gnome.Mutter.DisplayConfig --object-path /org/gnome/Mutter/DisplayConfig \
#     --method org.gnome.Mutter.DisplayConfig.ApplyMonitorsConfig <serial> 1 \
#     "[(0, 0, 2.0, uint32 0, true, [('Meta-0', '2560x1600@60.000', @a{sv} {})])]" "@a{sv} {}"
# (o <serial> sai de GetCurrentState; rode isso numa sessão com o ambiente da base, nunca no shell de uso: `stop` derruba
# todo processo com o XDG_RUNTIME_DIR da base). A seção pergunta ao Mutter o modo de layout para saber quantos pixels
# vale cada unidade de coordenada (_captura_pixels_por_unidade).
_captura_app() {
  local BASE="$1" log="$BASE/shell.log" bin="${GNOME_HEADLESS_CAPTURA_BIN:-}"
  local mark0 n i estado x y escala pixels largura altura
  if [ ! -x "$bin" ]; then
    echo "smoke: _captura_app precisa de GNOME_HEADLESS_CAPTURA_BIN=<clippit-captura compilado> (cargo build -p clippit-captura)" >&2
    return 1
  fi
  mark0="$(_marca "$log")"
  # Quantos monitores o Shell de teste tem (o `start` os escolheu; este comando pode rodar em outro processo).
  estado="$(_captura_estado "$BASE")" || { echo "smoke: o Shell não respondeu sobre os monitores" >&2; return 1; }
  n="$(python3 -c 'import json, sys; print(len(json.loads(sys.argv[1])["monitores"]))' "$estado")"

  # O programa de verdade no lugar do falso (o Shell o acha pelo PATH a cada Alt+P) e a tecla reservada.
  install -m 755 "$bin" "$BASE/home/.local/bin/clippit-captura"
  _conf "$BASE" 'captura = true'
  _esperar_atalhos "$BASE" 'captura=1' || return 1
  _soltar_teclado_do_shell "$BASE" || return 1

  # Esc fecha de primeira (prova que a janela tem o foco do teclado) e o programa sai.
  _captura_abrir "$BASE" || return 1
  _exigir_ok "$BASE" captura-tecla.js 's/__TECLA__/KEY_Escape/; s/__MODS__//' || return 1
  _captura_esperar_fechar "$BASE" "Esc" sair || return 1

  # Alt+P de novo com a captura aberta fecha (o segundo programa só avisa o primeiro).
  _captura_abrir "$BASE" || return 1
  _exigir_ok "$BASE" captura-tecla.js 's/__TECLA__/KEY_p/; s/__MODS__/KEY_Alt_L/' || return 1
  _captura_esperar_fechar "$BASE" "segundo Alt+P" sair || return 1

  # Com o histórico do Clippit aberto (o grab dele segurava o teclado e o mouse, e a captura não reagia a nada).
  _captura_com_lancador "$BASE" || return 1

  # Arrasta 400x300 em cada monitor, a partir do canto de cima dele, e Enter copia: o recorte tem 400x300 vezes a
  # escala do monitor, e a captura fecha.
  for ((i = 0; i < n; i++)); do
    _captura_abrir "$BASE" || return 1
    estado="$(_captura_estado "$BASE")" || { echo "smoke: o Shell não respondeu sobre as janelas" >&2; return 1; }
    read -r x y escala < <(python3 - "$estado" "$i" <<'PY'
import json, sys

m = json.loads(sys.argv[1])["monitores"][int(sys.argv[2])]
print(m["x"], m["y"], int(m["escala"]))
PY
    )
    sleep 0.5
    _exigir_ok "$BASE" captura-mouse.js \
      "s/__PASSOS__/[[\"m\",$((x + 100)),$((y + 100))],[\"d\"],[\"m\",$((x + 300)),$((y + 200))],[\"m\",$((x + 500)),$((y + 400))],[\"u\"]]/" \
      || return 1
    _captura_esperar_mouse "$BASE" || return 1
    sleep 0.5
    _exigir_ok "$BASE" captura-tecla.js 's/__TECLA__/KEY_Return/; s/__MODS__//' || return 1
    _captura_esperar_fechar "$BASE" "Enter no monitor $i" || return 1
    pixels="$(_captura_pixels_por_unidade "$BASE" "$escala")"
    largura=$((400 * pixels))
    altura=$((300 * pixels))
    _captura_conferir_clipboard "$BASE" "$largura" "$altura" \
      || { echo "smoke: o recorte copiado no monitor $i está errado" >&2; return 1; }
  done

  # Deixa tudo como achou: o programa falso, a tecla solta e nenhum resto do programa de verdade.
  pkill -f "$BASE/home/.local/bin/clippit-captura" 2>/dev/null || true
  install -m 755 "$ROOT/scripts/tests/gnome/clippit-captura-falso.sh" "$BASE/home/.local/bin/clippit-captura"
  _conf "$BASE" 'captura = false'
  _esperar_atalhos "$BASE" 'captura=0' || return 1
  sleep 0.5
  tail -n +"$mark0" "$log" >"$BASE/captura-app-tail.log"
  _log_failures "$BASE/captura-app-tail.log" "captura de tela (programa de verdade)" || return 1
}

# Histórico do lançador: as coleções (chips sob a busca) são mais do que cabe numa linha. Elas têm que quebrar em
# linhas, sem ficar cortadas na borda e sem barra de rolagem de lado.
_historico_colecoes() {
  local BASE="$1" log="$BASE/shell.log" mark0 ev="" i
  mark0="$(_marca "$log")"
  _exigir_ok "$BASE" colecoes-abrir.js || return 1
  # As coleções chegam do clippit-busca falso depois do JS que abriu a tela, e o Shell só as aloca no quadro seguinte.
  for i in $(seq 1 20); do
    sleep 0.5
    ev="$(_eval "$(_ler_js colecoes-medir.js)" "$BASE" 2>&1 || true)"
    grep -q '"OK"' <<<"$ev" && break
  done
  if ! grep -q '"OK"' <<<"$ev"; then
    echo "smoke: colecoes-medir.js falhou: $ev" >&2
    return 1
  fi
  _exigir_ok "$BASE" lancador-fechar.js || return 1
  sleep 0.5
  tail -n +"$mark0" "$log" >"$BASE/colecoes-tail.log"
  _log_failures "$BASE/colecoes-tail.log" "coleções do histórico" || return 1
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
  # Seções independentes. Por padrão a primeira que falha encerra a fumaça. Com GNOME_HEADLESS_SMOKE_CONTINUAR=1 (os
  # canários do CI, onde o que interessa é saber o que funciona em cada versão do GNOME) as seguintes ainda rodam e o
  # fim lista todas as que falharam; o resultado continua sendo falha.
  local secao falhas=""
  for secao in ${GNOME_HEADLESS_SECOES:-_turno_fundo _ditado_ocr _captura _recarga _busca _cofre _historico_colecoes}; do
    if ! "$secao" "$BASE"; then
      falhas="$falhas ${secao#_}"
      [ "${GNOME_HEADLESS_SMOKE_CONTINUAR:-0}" = 1 ] || break
      _limpar_secao "$BASE"
    fi
  done
  if [ -n "$falhas" ]; then
    echo "smoke: seções que falharam:$falhas (GNOME $(cat "$BASE/shell-major.txt" 2>/dev/null || echo '?'))" >&2
    exit 1
  fi
  echo "smoke: OK (GNOME $(cat "$BASE/shell-major.txt" 2>/dev/null || echo '?'), base=$BASE)"
}

# Recarga a quente com defeito no desligamento. A captura passa a lançar erro no `disable()` (como a versão que ficou
# presa no Alt+P por horas, atendendo a tecla no lugar da nova) e o core.js é trocado. O erro tem que ser só registrado e
# a versão nova tem que ficar com a tecla: sem a rede de segurança ela dizia "não consegui reservar" a cada conferida e
# a cópia velha seguia atendendo o Alt+P até a pessoa sair da sessão.
_recarga() {
  local BASE="$1" log="$BASE/shell.log" mark copia
  copia="$BASE/data/gnome-shell/extensions/clippit-corretor@clippit/core.js"
  _conf "$BASE" 'captura = true'
  _esperar_atalhos "$BASE" 'captura=1' || return 1
  _exigir_ok "$BASE" recarga-quebrar.js || return 1
  mark="$(_marca "$log")"
  touch "$copia" # a extensão confere a data do core.js a cada segundo e recarrega
  _esperar_log "$log" "$mark" 'erro ao desligar _captura: erro de teste do desligamento' || return 1
  _esperar_log "$log" "$mark" 'core carregado' || return 1
  _esperar_atalhos "$BASE" 'captura=1' || return 1
  sleep 3 # a conferida das teclas roda a cada 2 s: se a velha ainda estivesse presa, a nova já teria reclamado
  if tail -n +"$mark" "$log" | grep -q 'captura: não consegui reservar'; then
    echo "smoke: recarga com defeito no desligamento: a versão nova não ficou com o Alt+P (a velha ficou presa nele)" >&2
    tail -n +"$mark" "$log" | tail -12 >&2
    return 1
  fi
  _conf "$BASE" 'captura = false'
  _esperar_atalhos "$BASE" 'captura=0' || return 1
  tail -n +"$mark" "$log" >"$BASE/recarga-tail.log"
  _log_failures "$BASE/recarga-tail.log" "recarga a quente com defeito no desligamento" || return 1
}

# Busca do lançador (apps, painéis de Configurações, ações dos apps) dentro do Shell de verdade. Apps de mentira
# (zzbusca-*.desktop e dois painéis escondidos, que só criam um arquivo quando abertos) entram na lista de aplicativos; o
# índice tem de enxergá-los pelo "installed-changed", achá-los pelo nome do idioma, pelo original, por palavra-chave,
# sinônimo e categoria, abrir de verdade (app, painel e ação), aprender a escolha e esquecer o app que sumiu.
_busca() {
  local BASE="$1" log="$BASE/shell.log" apps="$BASE/data/applications" mark i f
  mkdir -p "$apps"
  rm -f "$BASE"/runtime/zzbusca-*
  # Os "Exec" só criam um arquivo na pasta de execução, que a fumaça confere depois.
  cat >"$apps/zzbusca-arquivos.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Zzfiles Manager
Name[pt_BR]=Zzarquivos Gerenciador
Comment=App de mentira da fumaça
Keywords=zzpasta;
Categories=Utility;
Exec=touch $BASE/runtime/zzbusca-app
Actions=nova-janela;

[Desktop Action nova-janela]
Name=New Window Zz
Name[pt_BR]=Nova janela Zz
Exec=touch $BASE/runtime/zzbusca-acao
EOF
  cat >"$apps/zzbusca-nav.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Zznav Browser
GenericName=Web Browser
Categories=Network;WebBrowser;
Exec=true
Actions=privada;

[Desktop Action privada]
Name=New Private Window
Name[pt_BR]=Nova janela privada
Exec=true
EOF
  for f in a:Alfa b:Beta; do
    cat >"$apps/zzbusca-lanc-${f%%:*}.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Zzl ${f##*:}
Exec=touch $BASE/runtime/zzbusca-lanc-${f%%:*}
EOF
  done
  cat >"$apps/gnome-zzbusca-panel.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Zzpainel Rede
Name[pt_BR]=Zzpainel de Rede
Keywords=zzconexao;
Categories=GNOME;GTK;Settings;X-GNOME-Settings-Panel;
NoDisplay=true
Exec=touch $BASE/runtime/zzbusca-painel
EOF
  cat >"$apps/gnome-zzwifi-panel.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Zzwifi
Categories=GNOME;GTK;Settings;X-GNOME-Settings-Panel;
NoDisplay=true
Exec=gnome-control-center wifi
EOF
  mark="$(_marca "$log")"
  _busca_esperar "$BASE" zzbusca-nav.desktop 0 || return 1
  _exigir_ok "$BASE" busca-indice.js || return 1
  grep 'busca-fumaca:' "$log" | tail -1 | sed 's/^.*busca-fumaca:/  busca:/'
  # Abrir de verdade: o app, o painel escondido e a ação. Cada um cria o seu arquivo.
  _exigir_ok "$BASE" busca-abrir.js || return 1
  for f in app painel acao; do
    for i in $(seq 1 30); do
      [ -e "$BASE/runtime/zzbusca-$f" ] && break
      sleep 0.3
    done
    if [ ! -e "$BASE/runtime/zzbusca-$f" ]; then
      echo "smoke: busca: abrir ($f) pelo item da lista não executou o programa" >&2
      return 1
    fi
  done
  # Aprende o que a pessoa escolhe para um texto, e a escolha fica gravada.
  _exigir_ok "$BASE" busca-aprender.js || return 1
  for i in $(seq 1 30); do
    [ -e "$BASE/runtime/zzbusca-lanc-b" ] && break
    sleep 0.3
  done
  [ -e "$BASE/runtime/zzbusca-lanc-b" ] || { echo "smoke: busca: o Enter no item não abriu o app escolhido" >&2; return 1; }
  [ ! -e "$BASE/runtime/zzbusca-lanc-a" ] || { echo "smoke: busca: abriu o app errado" >&2; return 1; }
  _exigir_ok "$BASE" busca-aprender-depois.js || return 1
  # O app some do GNOME: some da busca (o índice se refaz sozinho).
  rm -f "$apps/zzbusca-nav.desktop"
  _busca_esperar "$BASE" zzbusca-nav.desktop 1 || return 1
  _exigir_ok "$BASE" busca-removido.js || return 1
  rm -f "$apps"/zzbusca-*.desktop "$apps"/gnome-zz*-panel.desktop "$BASE"/runtime/zzbusca-*
  tail -n +"$mark" "$log" >"$BASE/busca-tail.log"
  _log_failures "$BASE/busca-tail.log" "busca do lançador" || return 1
}

# Espera o índice da busca enxergar (sumiu=0) ou deixar de enxergar (sumiu=1) o app de mentira $2.
_busca_esperar() {
  local BASE="$1" id="$2" sumiu="$3" i ev
  for i in $(seq 1 30); do
    ev="$(_eval "$(_ler_js busca-pronto.js | sed "s/__ID__/$id/; s/__SUMIU__/$sumiu/")" "$BASE" 2>&1 || true)"
    grep -q '"OK"' <<<"$ev" && return 0
    sleep 0.5
  done
  local acao="passou a enxergar"
  [ "$sumiu" = 1 ] && acao="deixou de enxergar"
  echo "smoke: busca: o índice não $acao $id: $ev" >&2
  return 1
}

# Depois de uma seção que falhou no meio (só no modo "continuar"): solta o que ela possa ter deixado preso para a
# próxima começar limpa (sobreposição do OCR, ditado, lançador, teclas reservadas). Melhor esforço.
_limpar_secao() {
  local BASE="$1" ev
  ev="$(_eval "$(_ler_js secao-limpar.js)" "$BASE" 2>&1 || true)"
  grep -q '"OK"' <<<"$ev" || echo "smoke: limpeza entre seções não confirmou: $ev" >&2
  # Apagar o arquivo não faz o Shell soltar as teclas (ele só relê quando o arquivo muda): reescreve desligado.
  _conf "$BASE" 'ditado_global = false' 'ocr_regiao = false' 'captura = false'
  _esperar_atalhos "$BASE" 'ditado=0 ocr=0 captura=0' || true
}

# Espera até o cofre-estado.js bater no padrão (ex.: modo=lista).
_esperar_cofre() {
  local BASE="$1" pat="$2" tentativas="${3:-50}" i ev
  for i in $(seq 1 "$tentativas"); do
    ev="$(_eval "$(_ler_js cofre-estado.js)" "$BASE" 2>&1 || true)"
    if grep -qE "$pat" <<<"$ev"; then
      return 0
    fi
    sleep 0.5
  done
  echo "smoke: cofre não atingiu $pat (último: $ev)" >&2
  return 1
}

_cofre_conta_travar() {
  local f="$1/data/clippit/cofre-falso-calls.jsonl"
  [ -f "$f" ] || { echo 0; return; }
  grep -c '"cmd": "travar"' "$f" 2>/dev/null || echo 0
}

# Cofre na UI: criar → senha errada → destravar → guardar → colar/copiar → revelar → renomear → export/import → mover → apagar → travar + sinais.
_cofre() {
  local BASE="$1" log="$BASE/shell.log" mark0 senha segredo expath marca calls n0 n1 ev
  mark0="$(_marca "$log")"
  rm -f "$BASE/data/clippit/cofre-falso.json" "$BASE/data/clippit/cofre-falso-calls.jsonl" "$BASE/data/clippit/busca-falso-calls.log"
  _conf "$BASE" 'cofre = true' 'cofre_limpar_copia_s = 2'
  senha='testtest'
  segredo='sk-xxxxxxxxxxxx'
  marca='CB-MARCA-COFRE'
  expath="$BASE/data/clippit/export-test.cofre"
  rm -f "$expath"

  _exigir_ok "$BASE" cofre-abrir.js || return 1
  _esperar_cofre "$BASE" 'modo=intro' 40 || return 1

  _exigir_ok "$BASE" cofre-ir-modo.js 's/__MODO__/criar1/' || return 1
  _esperar_cofre "$BASE" 'modo=criar1' 20 || return 1
  _exigir_ok "$BASE" cofre-entry-confirmar.js "s#__TEXTO__#${senha}#" || return 1
  _esperar_cofre "$BASE" 'modo=criar2' 30 || return 1
  _exigir_ok "$BASE" cofre-entry-confirmar.js "s#__TEXTO__#${senha}#" || return 1
  _esperar_cofre "$BASE" 'modo=lista.*destrav=1' 60 || return 1

  _exigir_ok "$BASE" cofre-extra.js 's/__ID__/cofre-travar/' || return 1
  _esperar_cofre "$BASE" 'modo=desbloquear' 30 || return 1
  # Privacidade: com o campo mascarado, sair do cofre tira a máscara, o texto e a senha da memória do lançador.
  _exigir_ok "$BASE" cofre-mascara-limpa.js || return 1
  _exigir_ok "$BASE" cofre-abrir.js || return 1
  _esperar_cofre "$BASE" 'modo=desbloquear' 30 || return 1
  _exigir_ok "$BASE" cofre-entry.js 's/__TEXTO__/senha-errada/' || return 1
  _exigir_ok "$BASE" cofre-confirmar.js || return 1
  _esperar_cofre "$BASE" 'erro=1' 30 || return 1
  _exigir_ok "$BASE" cofre-entry.js "s#__TEXTO__#${senha}#" || return 1
  _exigir_ok "$BASE" cofre-confirmar.js || return 1
  _esperar_cofre "$BASE" 'modo=lista.*destrav=1' 40 || return 1

  # Privacidade: o que se digita no cofre não vira busca e não é lembrado quando o lançador reabre.
  # Controle primeiro: um texto digitado FORA do cofre chega na busca de mentira (senão "nada chegou" não prova nada).
  _exigir_ok "$BASE" lancador-texto-raiz.js 's/__TEXTO__/CONTROLE-BUSCA-RAIZ/' || return 1
  sleep 1.5
  _cofre_busca_tem_controle "$BASE" || return 1
  _exigir_ok "$BASE" cofre-abrir.js || return 1
  _esperar_cofre "$BASE" 'modo=lista.*destrav=1' 40 || return 1
  _exigir_ok "$BASE" cofre-entry.js 's/__TEXTO__/VAZA-BUSCA-COFRE/' || return 1
  sleep 1.5
  _cofre_busca_limpa "$BASE" VAZA-BUSCA-COFRE || return 1
  _exigir_ok "$BASE" cofre-fechar-reabrir.js || return 1
  _exigir_ok "$BASE" cofre-abrir.js || return 1
  _esperar_cofre "$BASE" 'modo=lista.*destrav=1' 40 || return 1

  # Sinais de trava (só conferem o log da CLI falsa; depois reabre o cofre).
  n0="$(_cofre_conta_travar "$BASE")"
  _exigir_ok "$BASE" cofre-trava-sono.js || return 1
  sleep 1
  n1="$(_cofre_conta_travar "$BASE")"
  [ "$n1" -gt "$n0" ] || { echo "smoke: prepare-for-sleep não chamou travar ($n0->$n1)" >&2; return 1; }
  n0="$(_cofre_conta_travar "$BASE")"
  _exigir_ok "$BASE" cofre-trava-disable.js || return 1
  sleep 1
  n1="$(_cofre_conta_travar "$BASE")"
  [ "$n1" -gt "$n0" ] || { echo "smoke: disable não chamou travar ($n0->$n1)" >&2; return 1; }
  _exigir_ok "$BASE" cofre-abrir.js || return 1
  _exigir_ok "$BASE" cofre-sync-travado.js || return 1
  _esperar_cofre "$BASE" 'modo=desbloquear' 30 || return 1
  _exigir_ok "$BASE" cofre-entry-confirmar.js "s#__TEXTO__#${senha}#" || return 1
  _esperar_cofre "$BASE" 'modo=lista.*destrav=1' 40 || return 1

  _exigir_ok "$BASE" cofre-extra.js 's/__ID__/cofre-novo/' || return 1
  _esperar_cofre "$BASE" 'modo=novo-texto' 15 || return 1
  _exigir_ok "$BASE" cofre-entry.js "s#__TEXTO__#${segredo}#" || return 1
  _exigir_ok "$BASE" cofre-confirmar.js || return 1
  _esperar_cofre "$BASE" 'modo=novo-rotulo' 20 || return 1
  _exigir_ok "$BASE" cofre-entry.js 's/__TEXTO__/Segredo smoke/' || return 1
  _exigir_ok "$BASE" cofre-confirmar.js || return 1
  _esperar_cofre "$BASE" 'itens=1' 40 || return 1

  _exigir_ok "$BASE" cofre-selecionar-item.js || return 1
  _exigir_ok "$BASE" cofre-clipboard-pre.js "s#__MARCA__#${marca}#" || return 1
  _exigir_ok "$BASE" cofre-acao-item.js 's/__ACAO__/colar/' || return 1
  sleep 2
  _exigir_ok "$BASE" cofre-fonte-segredo.js || return 1
  _exigir_ok "$BASE" cofre-clipboard.js || return 1
  _exigir_ok "$BASE" cofre-clipboard-restaurado.js "s#__MARCA__#${marca}#" || return 1

  _exigir_ok "$BASE" cofre-abrir.js || return 1
  # A lista chega depois do estado (dois comandos em sequência): espera o item, não só o modo.
  _esperar_cofre "$BASE" 'modo=lista.*itens=1' 40 || return 1
  _exigir_ok "$BASE" cofre-selecionar-item.js || return 1
  _exigir_ok "$BASE" cofre-acao-item.js 's/__ACAO__/copiar/' || return 1
  sleep 3
  _exigir_ok "$BASE" cofre-clipboard.js || return 1
  _exigir_ok "$BASE" cofre-clipboard-check.js || return 1

  _exigir_ok "$BASE" cofre-acao-item.js 's/__ACAO__/revelar/' || return 1
  _esperar_cofre "$BASE" 'rev=1' 20 || return 1
  sleep 11
  _esperar_cofre "$BASE" 'rev=0' 25 || return 1

  _exigir_ok "$BASE" cofre-acao-item.js 's/__ACAO__/renomear/' || return 1
  _exigir_ok "$BASE" cofre-entry.js 's/__TEXTO__/Renomeado smoke/' || return 1
  _exigir_ok "$BASE" cofre-confirmar.js || return 1
  _esperar_cofre "$BASE" 'modo=lista' 25 || return 1

  _exigir_ok "$BASE" cofre-extra.js 's/__ID__/cofre-export/' || return 1
  _esperar_cofre "$BASE" 'modo=exportar-path' 15 || return 1
  _exigir_ok "$BASE" cofre-entry.js "s#__TEXTO__#${expath}#" || return 1
  _exigir_ok "$BASE" cofre-confirmar.js || return 1
  _esperar_cofre "$BASE" 'modo=exportar-senha' 15 || return 1
  _exigir_ok "$BASE" cofre-entry.js 's/__TEXTO__/export1234/' || return 1
  _exigir_ok "$BASE" cofre-confirmar.js || return 1
  _esperar_cofre "$BASE" 'modo=lista' 30 || return 1
  [ -f "$expath" ] || { echo "smoke: export não criou $expath" >&2; return 1; }

  _exigir_ok "$BASE" cofre-selecionar-item.js || return 1
  _exigir_ok "$BASE" cofre-acao-item.js 's/__ACAO__/apagar/' || return 1
  _exigir_ok "$BASE" cofre-confirmar.js || return 1
  _esperar_cofre "$BASE" 'itens=0' 30 || return 1

  _exigir_ok "$BASE" cofre-extra.js 's/__ID__/cofre-import/' || return 1
  _esperar_cofre "$BASE" 'modo=importar-path' 15 || return 1
  _exigir_ok "$BASE" cofre-entry.js "s#__TEXTO__#${expath}#" || return 1
  _exigir_ok "$BASE" cofre-confirmar.js || return 1
  _esperar_cofre "$BASE" 'modo=importar-senha' 15 || return 1
  _exigir_ok "$BASE" cofre-entry.js 's/__TEXTO__/export1234/' || return 1
  _exigir_ok "$BASE" cofre-confirmar.js || return 1
  _esperar_cofre "$BASE" 'itens=1' 40 || return 1

  _exigir_ok "$BASE" cofre-extra.js 's/__ID__/cofre-candidatos/' || return 1
  _esperar_cofre "$BASE" 'modo=candidatos' 25 || return 1
  _exigir_ok "$BASE" cofre-pick-candidato.js || return 1
  _esperar_cofre "$BASE" 'modo=mover-rotulo' 15 || return 1
  _exigir_ok "$BASE" cofre-confirmar.js || return 1
  _esperar_cofre "$BASE" 'modo=mover-confirm' 15 || return 1
  _exigir_ok "$BASE" cofre-confirmar.js || return 1
  _esperar_cofre "$BASE" 'itens=2' 40 || return 1

  _exigir_ok "$BASE" cofre-selecionar-item.js || return 1
  _exigir_ok "$BASE" cofre-acao-item.js 's/__ACAO__/apagar/' || return 1
  _exigir_ok "$BASE" cofre-confirmar.js || return 1
  _esperar_cofre "$BASE" 'itens=1' 30 || return 1

  # Tudo o que foi digitado no cofre durante o fluxo inteiro: nenhum pedaço pode ter virado busca.
  _cofre_busca_limpa "$BASE" "$senha" "$segredo" senha-errada export1234 'Segredo smoke' 'Renomeado smoke' export-test.cofre VAZA-BUSCA-COFRE || return 1

  sleep 0.5
  tail -n +"$mark0" "$log" >"$BASE/cofre-tail.log"
  _log_failures "$BASE/cofre-tail.log" "cofre" || return 1
}

# A busca de mentira anota o que recebeu. O texto de controle (digitado fora do cofre) tem que estar lá…
_cofre_busca_tem_controle() {
  local calls="$1/data/clippit/busca-falso-calls.log"
  if ! grep -qF -- CONTROLE-BUSCA-RAIZ "$calls" 2>/dev/null; then
    echo "smoke: a busca de mentira não recebeu nem o texto de controle (CLIPPIT_BUSCA fora do lugar?): o teste não prova nada" >&2
    return 1
  fi
}

# …e nada do que foi digitado no cofre pode ter chegado.
_cofre_busca_limpa() {
  local BASE="$1" calls="$BASE/data/clippit/busca-falso-calls.log" proibido
  shift
  _cofre_busca_tem_controle "$BASE" || return 1
  for proibido in "$@"; do
    if grep -qF -- "$proibido" "$calls"; then
      echo "smoke: o texto digitado no cofre ($proibido) chegou à busca do lançador" >&2
      return 1
    fi
  done
}

_stop() {
  local BASE="$1"
  # 1) O escopo inteiro de uma vez (shell, dbus e tudo que ele ativou). Dentro do próprio escopo não se derruba.
  if [ -z "${GNOME_HEADLESS_DENTRO_DO_ESCOPO:-}" ] && command -v systemctl >/dev/null 2>&1; then
    systemctl --user stop "$(_unidade_da_base "$BASE")" >/dev/null 2>&1 || true
  fi
  [ -f "$BASE/vigia.pid" ] && kill "$(cat "$BASE/vigia.pid")" 2>/dev/null || true
  # 2) O que a base registrou.
  [ -f "$BASE/shell.pid" ] && kill "$(cat "$BASE/shell.pid")" 2>/dev/null || true
  if [ -f "$BASE/env.sh" ]; then
    # shellcheck disable=SC1090
    . "$BASE/env.sh"
    [ -n "${DBUS_SESSION_BUS_PID:-}" ] && kill "$DBUS_SESSION_BUS_PID" 2>/dev/null || true
  fi
  [ -f "$BASE/system-bus.pid" ] && kill "$(cat "$BASE/system-bus.pid")" 2>/dev/null || true
  BASE="$BASE" bash "$LOGIND_MOCK" stop 2>/dev/null || true
  # 3) O resto, por ambiente: os serviços que o dbus da base ativou (gvfs, evolution, goa, tracker...).
  _matar_do_ambiente "$BASE"
  # 4) O gvfs deixa um ponto de montagem FUSE na pasta da base.
  if [ -d "$BASE/runtime/gvfs" ]; then
    fusermount3 -uz "$BASE/runtime/gvfs" 2>/dev/null || fusermount -uz "$BASE/runtime/gvfs" 2>/dev/null || true
  fi
  sleep 0.3
}

_cmd "$@"