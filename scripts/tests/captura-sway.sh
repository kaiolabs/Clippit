#!/usr/bin/env bash
# A captura de tela (Alt+P) de verdade num Sway sem monitor, o compositor dos que usam wlroots (Hyprland, niri e Sway
# falam o mesmo wlr-screencopy que o grim usa para congelar a tela).
#
# Uso: scripts/tests/captura-sway.sh <clippit-captura compilado>
#      scripts/tests/captura-sway.sh target/debug/clippit-captura
#
# Precisa de sway, swaymsg, grim, wtype e python3 (e, se houver, dbus-run-session: sem ele o segundo Alt+P não tem como
# fechar o primeiro). Sobe um Sway próprio e isolado (casa, XDG_* e sockets numa pasta temporária; renderiza por software,
# sem placa de vídeo, sem teclado nem mouse de verdade) com dois monitores virtuais, e confere:
#   1. a captura abre uma janela em tela cheia por monitor, cada uma cobrindo o seu monitor, e uma tem o foco;
#   2. um Esc de um teclado virtual (wtype) fecha tudo de primeira e o programa sai com código 0;
#   3. um segundo clippit-captura com a primeira aberta fecha a primeira (é o que o segundo Alt+P faz);
#   4. com --selecao e --saida o programa congela a tela de verdade com o grim e grava só o recorte pedido (no monitor
#      0): um PNG do tamanho certo, inteiro da cor do fundo desse monitor (cada monitor tem uma cor).
# Não precisa de tela, nem de sessão gráfica. Nada sai da máquina e nada é gravado fora da pasta temporária.
#
# Variáveis: CAPTURA_SWAY_MANTER=1 guarda a pasta temporária (logs do Sway e do programa) para investigar.
set -euo pipefail

bin="${1:-}"
if [ -z "$bin" ] || [ ! -x "$bin" ]; then
  echo "uso: $0 <clippit-captura compilado>   (cargo build -p clippit-captura)" >&2
  exit 2
fi
bin="$(realpath "$bin")"
for ferramenta in sway swaymsg grim wtype python3; do
  command -v "$ferramenta" >/dev/null 2>&1 || { echo "captura-sway: falta o $ferramenta" >&2; exit 2; }
done

# O ambiente isolado nasce na primeira passada; a segunda (dentro do D-Bus de sessão) o reaproveita.
if [ -z "${CAPTURA_SWAY_BASE:-}" ]; then
  CAPTURA_SWAY_BASE="$(mktemp -d "${TMPDIR:-/tmp}/captura-sway.XXXXXX")"
  export CAPTURA_SWAY_BASE
  mkdir -m 700 "$CAPTURA_SWAY_BASE/run" "$CAPTURA_SWAY_BASE/home"
  export HOME="$CAPTURA_SWAY_BASE/home"
  export XDG_RUNTIME_DIR="$CAPTURA_SWAY_BASE/run"
  export XDG_CONFIG_HOME="$HOME/.config" XDG_DATA_HOME="$HOME/.local/share" XDG_CACHE_HOME="$HOME/.cache"
  unset DISPLAY WAYLAND_DISPLAY SWAYSOCK DBUS_SESSION_BUS_ADDRESS
  # Sem placa de vídeo, sem entrada de verdade e com dois monitores (um por janela da captura).
  export WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 WLR_HEADLESS_OUTPUTS=2
  export GDK_BACKEND=wayland GSK_RENDERER=cairo
  if command -v dbus-run-session >/dev/null 2>&1; then
    exec dbus-run-session -- bash "$0" "$@"
  fi
fi
base="$CAPTURA_SWAY_BASE"
# Um fundo de cor diferente em cada monitor: o recorte do monitor 0 só pode ser todo da cor do fundo do monitor 0.
cor_do_primeiro="336699"
cor_do_segundo="993333"

pids=()
limpar() {
  local p
  for p in "${pids[@]}"; do kill "$p" 2>/dev/null || true; done
  sleep 0.3
  for p in "${pids[@]}"; do kill -9 "$p" 2>/dev/null || true; done
  if [ -n "${CAPTURA_SWAY_MANTER:-}" ]; then
    echo "captura-sway: pasta mantida em $base" >&2
  else
    rm -rf "$base"
  fi
}
trap limpar EXIT

falhar() {
  echo "captura-sway: $*" >&2
  echo "--- sway.log (fim) ---" >&2
  tail -n 25 "$base/sway.log" >&2 2>/dev/null || true
  echo "--- app.log (fim) ---" >&2
  tail -n 25 "$base/app.log" >&2 2>/dev/null || true
  exit 1
}

cat >"$base/sway.conf" <<EOF
default_border none
EOF

# --unsupported-gpu: o Sway se recusa a subir numa máquina com o driver proprietário da Nvidia carregado, mesmo sem usar a
# placa (aqui ela nem é usada: o renderizador é o de software).
sway --unsupported-gpu -c "$base/sway.conf" >"$base/sway.log" 2>&1 &
pids+=("$!")

# O Sway diz onde fica o socket dele e o do Wayland; sem um terminal filho, a gente procura na pasta de execução.
for _ in $(seq 1 100); do
  for s in "$XDG_RUNTIME_DIR"/sway-ipc.*.sock; do [ -S "$s" ] && SWAYSOCK="$s"; done
  for s in "$XDG_RUNTIME_DIR"/wayland-*; do
    case "$s" in *.lock) ;; *) [ -S "$s" ] && WAYLAND_DISPLAY="${s##*/}" ;; esac
  done
  [ -n "${SWAYSOCK:-}" ] && [ -n "${WAYLAND_DISPLAY:-}" ] && swaymsg -t get_outputs >/dev/null 2>&1 && break
  sleep 0.1
done
if [ -z "${SWAYSOCK:-}" ] || [ -z "${WAYLAND_DISPLAY:-}" ]; then
  falhar "o Sway não subiu"
fi
export SWAYSOCK WAYLAND_DISPLAY
export CLIPPIT_CAPTURA_DEBUG=1

# Os dois monitores, da esquerda para a direita, cada um com o seu fundo de uma cor só.
nomes=()
while IFS= read -r nome; do nomes+=("$nome"); done < <(
  swaymsg -t get_outputs -r | python3 -c 'import json, sys; print(*(o["name"] for o in sorted(json.load(sys.stdin), key=lambda o: o["rect"]["x"])), sep="\n")'
)
[ "${#nomes[@]}" -ge 2 ] || falhar "o Sway subiu com menos de 2 monitores"
swaymsg "output ${nomes[0]} bg #$cor_do_primeiro solid_color" >/dev/null || falhar "não deu para pintar o fundo do monitor ${nomes[0]}"
swaymsg "output ${nomes[1]} bg #$cor_do_segundo solid_color" >/dev/null || falhar "não deu para pintar o fundo do monitor ${nomes[1]}"

# O que o Sway diz hoje: cada monitor e cada janela do clippit-captura (uma linha de JSON).
estado() {
  python3 - "$(swaymsg -t get_outputs -r)" "$(swaymsg -t get_tree -r)" <<'PY'
import json, sys

saidas = [
    {"nome": o["name"], "x": o["rect"]["x"], "y": o["rect"]["y"], "w": o["rect"]["width"], "h": o["rect"]["height"]}
    for o in json.loads(sys.argv[1])
    if o.get("active")
]
janelas = []


def andar(no, saida=None):
    if no.get("type") == "output":
        saida = no.get("name")
    if no.get("app_id") == "com.clippit.Captura":
        r = no["rect"]
        janelas.append(
            {
                "saida": saida,
                "tela_cheia": no.get("fullscreen_mode", 0) != 0,
                "foco": bool(no.get("focused")),
                "x": r["x"],
                "y": r["y"],
                "w": r["width"],
                "h": r["height"],
            }
        )
    for filho in no.get("nodes", []) + no.get("floating_nodes", []):
        andar(filho, saida)


andar(json.loads(sys.argv[2]))
print(json.dumps({"saidas": saidas, "janelas": janelas}))
PY
}

# Certo: uma janela por monitor, em tela cheia, cobrindo o monitor dela, e alguma com o foco do teclado.
janelas_certas() {
  python3 - "$1" <<'PY'
import json, sys

e = json.loads(sys.argv[1])
if len(e["saidas"]) < 2:
    sys.exit("o Sway subiu com menos de 2 monitores")
if len(e["janelas"]) != len(e["saidas"]):
    sys.exit(f"{len(e['janelas'])} janela(s) para {len(e['saidas'])} monitor(es)")
for s in e["saidas"]:
    delas = [j for j in e["janelas"] if j["saida"] == s["nome"]]
    if len(delas) != 1:
        sys.exit(f"{len(delas)} janela(s) no monitor {s['nome']}")
    j = delas[0]
    if not j["tela_cheia"]:
        sys.exit(f"a janela do monitor {s['nome']} não está em tela cheia")
    if (j["x"], j["y"], j["w"], j["h"]) != (s["x"], s["y"], s["w"], s["h"]):
        sys.exit(f"a janela do monitor {s['nome']} ocupa {j} e o monitor é {s}")
if not any(j["foco"] for j in e["janelas"]):
    sys.exit("nenhuma janela da captura tem o foco do teclado")
PY
}

esperar_janelas() {
  local ev="" motivo=""
  for _ in $(seq 1 60); do
    ev="$(estado 2>&1 || true)"
    if motivo="$(janelas_certas "$ev" 2>&1)"; then return 0; fi
    sleep 0.5
  done
  falhar "as janelas da captura não ficaram certas: $motivo ($ev)"
}

# Espera o processo sair e confere o código de saída.
esperar_saida() {
  local pid="$1" rotulo="$2"
  for _ in $(seq 1 60); do
    kill -0 "$pid" 2>/dev/null || break
    sleep 0.25
  done
  if kill -0 "$pid" 2>/dev/null; then
    falhar "$rotulo: o clippit-captura continuou aberto depois de 15 s"
  fi
  wait "$pid" || falhar "$rotulo: o clippit-captura saiu com erro"
}

# 1 e 2: as janelas e o Esc. O teclado virtual nasce com a captura já aberta e espera 1,5 s para apertar: o GTK pede o
# teclado ao Wayland quando ele aparece, e uma tecla que chega antes disso se perde.
"$bin" --metodo grim >"$base/app.log" 2>&1 &
app=$!
esperar_janelas
wtype -s 1500 -k Escape &
pids+=("$!")
esperar_saida "$app" "Esc"

# 3: com a captura aberta, o segundo programa (o segundo Alt+P) fecha a primeira.
if [ -n "${DBUS_SESSION_BUS_ADDRESS:-}" ]; then
  "$bin" --metodo grim >>"$base/app.log" 2>&1 &
  app=$!
  esperar_janelas
  "$bin" --metodo grim >>"$base/app.log" 2>&1 &
  segundo=$!
  esperar_saida "$app" "segundo Alt+P (a primeira)"
  esperar_saida "$segundo" "segundo Alt+P (a segunda)"
else
  echo "captura-sway: sem D-Bus de sessão (falta o dbus-run-session): o teste do segundo Alt+P ficou de fora" >&2
fi

# 4: o recorte do monitor 0 da tela de verdade (grim) em PNG. Esse monitor só tem o fundo de uma cor, então o recorte
# inteiro é dessa cor (e não a do outro monitor).
"$bin" --metodo grim --selecao 100,100,400,300 --saida "$base/recorte.png" >>"$base/app.log" 2>&1 \
  || falhar "o recorte com --selecao e --saida falhou"
python3 - "$base/recorte.png" "$cor_do_primeiro" <<'PY' || falhar "o recorte gravado está errado"
import struct, sys, zlib

dados = open(sys.argv[1], "rb").read()
esperada = bytes.fromhex(sys.argv[2])
if dados[:8] != b"\x89PNG\r\n\x1a\n":
    sys.exit("não é um PNG")
pos, idat, cab = 8, b"", None
while pos < len(dados):
    n, tipo = struct.unpack(">I4s", dados[pos : pos + 8])
    corpo = dados[pos + 8 : pos + 8 + n]
    pos += 12 + n
    if tipo == b"IHDR":
        cab = struct.unpack(">IIBBBBB", corpo)
    elif tipo == b"IDAT":
        idat += corpo
largura, altura, profundidade, cor, _, _, entrelacado = cab
if (largura, altura) != (400, 300):
    sys.exit(f"o recorte tem {largura}x{altura} px, e eram esperados 400x300")
if profundidade != 8 or cor not in (2, 6) or entrelacado != 0:
    sys.exit(f"formato de PNG que este teste não lê: profundidade {profundidade}, tipo {cor}, entrelaçado {entrelacado}")
bpp = 3 if cor == 2 else 4
passo = largura * bpp
cru = zlib.decompress(idat)
anterior = bytearray(passo)
for y in range(altura):
    filtro = cru[y * (passo + 1)]
    linha = bytearray(cru[y * (passo + 1) + 1 : (y + 1) * (passo + 1)])
    for i in range(passo):
        a = linha[i - bpp] if i >= bpp else 0
        b = anterior[i]
        c = anterior[i - bpp] if i >= bpp else 0
        if filtro == 1:
            linha[i] = (linha[i] + a) & 255
        elif filtro == 2:
            linha[i] = (linha[i] + b) & 255
        elif filtro == 3:
            linha[i] = (linha[i] + ((a + b) >> 1)) & 255
        elif filtro == 4:
            p = a + b - c
            pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
            linha[i] = (linha[i] + (a if pa <= pb and pa <= pc else b if pb <= pc else c)) & 255
    for x in range(largura):
        pixel = bytes(linha[x * bpp : x * bpp + 3])
        if pixel != esperada:
            sys.exit(f"o pixel ({x},{y}) é {pixel.hex()}, e o fundo do monitor 0 é {esperada.hex()}")
        if bpp == 4 and linha[x * bpp + 3] != 255:
            sys.exit(f"o pixel ({x},{y}) não é opaco")
    anterior = linha
PY

echo "captura-sway: OK (dois monitores: janelas, foco, Esc, segundo Alt+P e recorte pelo grim)"
