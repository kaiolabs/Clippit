#!/usr/bin/env bash
# QA visual da captura de tela (Alt+P) num ambiente isolado: o GTK desenha num servidor Broadway (sem monitor, sem
# Wayland, sem X e sem navegador), com HOME e XDG falsos e um clippit-correct de mentira. Nada toca na configuração
# de verdade, nenhuma janela aparece na área de trabalho e nada vai para a rede.
#
# Roda o teste ignorado `ui::qa_visual::qa_captura` (crates/clippit-captura/src/ui/qa_visual.rs e qa_ia.rs) uma vez
# por idioma e por escala. Ele usa o mouse e o teclado do editor de verdade (escolher ferramenta, desenhar, digitar
# texto, desfazer, copiar o recorte), o painel de perguntas à IA e as tarjas dos dados sensíveis, confere o resultado
# por código e deixa uma imagem PNG de cada passo para a gente olhar. Qualquer aviso do GTK reprova o teste.
#
# Uso: scripts/tests/qa-captura.sh [-h]
#
# Variáveis (todas opcionais):
#   QA_CAPTURA_IDIOMAS  idiomas da interface, separados por espaço (padrão "pt en")
#   QA_CAPTURA_ESCALAS  quantos pixels da imagem valem 1 px lógico, como numa tela HiDPI (padrão "1 2")
#   QA_CAPTURA_SAIDA    pasta das imagens e dos logs (padrão target/qa-captura), uma subpasta por <idioma>-x<escala>
#   QA_CAPTURA_LIMITE   segundos que cada rodada pode levar (padrão 300)
#   QA_CAPTURA_MANTER   =1 para não apagar o ambiente falso (HOME, XDG, log do Broadway) no fim
#   CARGO               o cargo a usar (padrão "cargo"); quem desenvolve pode pôr o seu invólucro de build aqui
#
# Precisa de gtk4-broadwayd (pacote libgtk-4-bin no Ubuntu) e de python3. Compila o programa se for preciso.
set -euo pipefail

case "${1:-}" in
  -h | --help)
    sed -n '2,/^set -euo/p' "${BASH_SOURCE[0]}" | sed '$d' | sed 's/^# \{0,1\}//'
    exit 0
    ;;
  "") ;;
  *)
    echo "qa-captura: argumento desconhecido '$1' (use -h)" >&2
    exit 2
    ;;
esac

raiz="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cargo_bin="${CARGO:-cargo}"
idiomas="${QA_CAPTURA_IDIOMAS:-pt en}"
escalas="${QA_CAPTURA_ESCALAS:-1 2}"
saida="${QA_CAPTURA_SAIDA:-$raiz/target/qa-captura}"
limite="${QA_CAPTURA_LIMITE:-300}"
teste="ui::qa_visual::qa_captura"

for ferramenta in gtk4-broadwayd python3 timeout; do
  command -v "$ferramenta" >/dev/null 2>&1 || {
    echo "qa-captura: falta o programa '$ferramenta'$([ "$ferramenta" = gtk4-broadwayd ] && echo ' (pacote libgtk-4-bin)')" >&2
    exit 1
  }
done
case "$limite" in
  '' | *[!0-9]*)
    echo "qa-captura: QA_CAPTURA_LIMITE precisa ser um número de segundos, não '$limite'" >&2
    exit 2
    ;;
esac

# O executável do teste, do jeito que o cargo o compilou (o nome leva um hash).
echo "qa-captura: compilando o teste do clippit-captura…" >&2
bin="$(cd "$raiz" && "$cargo_bin" test -p clippit-captura --bin clippit-captura --no-run --message-format=json |
  python3 -c '
import json, sys

achado = None
for linha in sys.stdin:
    try:
        msg = json.loads(linha)
    except ValueError:
        continue
    if (
        msg.get("reason") == "compiler-artifact"
        and msg.get("executable")
        and msg.get("profile", {}).get("test")
        and msg.get("target", {}).get("name") == "clippit-captura"
    ):
        achado = msg["executable"]
if not achado:
    sys.exit("não achei o executável de teste do clippit-captura")
print(achado)
')"
[ -x "$bin" ] || {
  echo "qa-captura: o executável de teste não existe: $bin" >&2
  exit 1
}

base="$(mktemp -d "${TMPDIR:-/tmp}/clippit-qa-captura.XXXXXX")"
broadway_pid=""
limpar() {
  if [ -n "$broadway_pid" ]; then
    kill "$broadway_pid" 2>/dev/null || true
    wait "$broadway_pid" 2>/dev/null || true
  fi
  if [ "${QA_CAPTURA_MANTER:-0}" = 1 ]; then
    echo "qa-captura: ambiente falso mantido em $base" >&2
  else
    rm -rf "$base"
  fi
}
trap limpar EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

# Uma rodada: um servidor Broadway novo, um ambiente novo e o teste, de variáveis limpas (nada do que a pessoa tem
# no ambiente, como DISPLAY, WAYLAND_DISPLAY ou GDK_SCALE, chega ao teste).
rodar() {
  local idioma="$1" escala="$2"
  local rodada="$base/$idioma-x$escala" destino="$saida/$idioma-x$escala"
  local display=":11" porta=""

  mkdir -p "$rodada"/{home,config,data,cache,run} "$destino"
  chmod 700 "$rodada/run"
  rm -f "$destino"/*.png "$destino/qa.log"

  # O servidor só fala com o teste pelo socket do XDG_RUNTIME_DIR (que é só desta rodada); a porta HTTP não serve a
  # ninguém, então vai para o loopback e para uma porta livre.
  porta="$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')"
  [ -n "$porta" ] || return 1
  XDG_RUNTIME_DIR="$rodada/run" gtk4-broadwayd --address=127.0.0.1 --port="$porta" "$display" \
    >"$rodada/broadwayd.log" 2>&1 &
  broadway_pid=$!
  for _ in $(seq 1 100); do
    grep -qs '^Listening on' "$rodada/broadwayd.log" && break
    kill -0 "$broadway_pid" 2>/dev/null || break
    sleep 0.1
  done
  if ! grep -qs '^Listening on' "$rodada/broadwayd.log"; then
    echo "qa-captura: o gtk4-broadwayd não subiu:" >&2
    cat "$rodada/broadwayd.log" >&2
    return 1
  fi

  local codigo=0
  # Rede de segurança: um laço que não termina já gerou um log de 6,5 GB de avisos do GTK. Nenhum arquivo passa de
  # uns 400 MB (o processo morre com SIGXFSZ), a rodada tem um limite de tempo e roda na menor prioridade.
  (
    ulimit -f 400000
    # Como o cargo roda os testes: na pasta do pacote.
    cd "$raiz/crates/clippit-captura"
    exec env -i \
      PATH="$PATH" LANG=C.UTF-8 \
      HOME="$rodada/home" XDG_CONFIG_HOME="$rodada/config" XDG_DATA_HOME="$rodada/data" \
      XDG_CACHE_HOME="$rodada/cache" XDG_RUNTIME_DIR="$rodada/run" \
      GDK_BACKEND=broadway BROADWAY_DISPLAY="$display" NO_AT_BRIDGE=1 GSETTINGS_BACKEND=memory \
      CLIPPIT_QA_DIR="$destino" CLIPPIT_QA_IDIOMA="$idioma" CLIPPIT_QA_ESCALA="$escala" \
      CLIPPIT_QA_AVISOS_FATAIS=1 \
      nice -n 19 timeout --kill-after=10 "$limite" \
      "$bin" "$teste" --exact --ignored --test-threads=1 --nocapture
  ) >"$destino/qa.log" 2>&1 || codigo=$?

  kill "$broadway_pid" 2>/dev/null || true
  wait "$broadway_pid" 2>/dev/null || true
  broadway_pid=""

  # Um filtro que não casa com teste nenhum também sai com 0: exige a linha de que o teste rodou e passou.
  if [ "$codigo" -eq 0 ] && ! grep -q '^test result: ok\. 1 passed' "$destino/qa.log"; then
    echo "qa-captura: o teste $teste não rodou (nenhum 'test result: ok. 1 passed' em $destino/qa.log)" >&2
    codigo=1
  fi
  if [ "$codigo" -ne 0 ]; then
    echo "qa-captura: FALHOU ($idioma, escala $escala, código $codigo). Fim do log ($destino/qa.log):" >&2
    tail -n 80 "$destino/qa.log" >&2
    return 1
  fi
  echo "qa-captura: ok ($idioma, escala $escala): $(find "$destino" -maxdepth 1 -name '*.png' | wc -l) imagens em $destino" >&2
}

falhas=0
for idioma in $idiomas; do
  for escala in $escalas; do
    rodar "$idioma" "$escala" || falhas=$((falhas + 1))
  done
done

if [ "$falhas" -ne 0 ]; then
  echo "qa-captura: $falhas rodada(s) falharam" >&2
  exit 1
fi
echo "qa-captura: tudo certo" >&2
