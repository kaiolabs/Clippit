#!/usr/bin/env bash
# Prova que a fumaça headless (gnome-headless.sh smoke) detecta regressões propositais.
#
# Um caso só vale se TODAS as condições abaixo forem verdadeiras (senão o teste reprovaria, ou passaria, pelo motivo errado):
#   1. o patch realmente mudou o core.js (o script de patch sai com erro se o padrão deixou de casar);
#   2. a extensão quebrada mora FORA da base (o start apaga a base, e o harness recusa extensão dentro dela);
#   3. o Shell de teste sobe de verdade quando a falha esperada é da fumaça (fase "smoke");
#   4. a fase certa reprova e a mensagem que ela imprime é a esperada (não basta "deu erro").
#
# Cada caso sobe um Shell headless com limites de memória (ver gnome-headless.sh): roda UM por vez, nunca em paralelo
# com compilação pesada, e tudo é parado ao sair (trap), inclusive em Ctrl+C.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
H=(bash "$ROOT/scripts/tests/gnome-headless.sh")   # o arquivo não é executável: sempre via bash
SRC="$ROOT/gnome-extension/clippit-corretor@clippit"
RAIZ_TESTE=/tmp/gs-test
FONTES="$RAIZ_TESTE/regression-src"

BASES=()

_limpar() {
  local b
  for b in ${BASES[@]+"${BASES[@]}"}; do
    "${H[@]}" stop "$b" >/dev/null 2>&1 || true
    rm -rf "$b" "$b.out"
  done
  rm -rf "$FONTES"
}
trap _limpar EXIT
trap 'exit 130' INT TERM

# _caso <nome> <patch.mjs> <fase: start|smoke> <padrão (egrep) que a mensagem de falha precisa ter> [continuar]
# Com "continuar" a fumaça roda no modo dos canários (GNOME_HEADLESS_SMOKE_CONTINUAR=1): não para na primeira seção
# que falha, então o padrão pode exigir a lista exata de seções que falharam.
_caso() {
  local nome="$1" patch="$2" fase="$3" padrao="$4" continuar="${5:-}"
  local base="$RAIZ_TESTE/regression-$nome"
  local ext="$FONTES/$nome/clippit-corretor@clippit"
  local saida="$base.out"
  BASES+=("$base")
  rm -rf "$base" "$FONTES/$nome" "$saida"
  mkdir -p "$ext" "$RAIZ_TESTE"
  cp -a "$SRC/." "$ext/"
  node "$ROOT/scripts/tests/gnome/$patch" "$SRC/core.js" "$ext/core.js"
  if cmp -s "$SRC/core.js" "$ext/core.js"; then
    echo "test-gnome-smoke-regression: FALHOU ($nome): o patch não mudou o core.js" >&2
    exit 1
  fi

  local rc_start=0 rc_smoke=0
  "${H[@]}" start "$ext" "$base" >"$saida" 2>&1 || rc_start=$?
  if [ "$fase" = start ]; then
    if [ "$rc_start" -eq 0 ]; then
      echo "test-gnome-smoke-regression: FALHOU ($nome): o Shell deveria recusar a extensão quebrada ao subir" >&2
      exit 1
    fi
  else
    if [ "$rc_start" -ne 0 ]; then
      echo "test-gnome-smoke-regression: FALHOU ($nome): o Shell nem subiu, então a fumaça não foi testada (o teste não prova nada):" >&2
      tail -n 15 "$saida" >&2
      exit 1
    fi
    if [ -n "$continuar" ]; then
      env GNOME_HEADLESS_SMOKE_CONTINUAR=1 "${H[@]}" smoke "$base" >>"$saida" 2>&1 || rc_smoke=$?
    else
      "${H[@]}" smoke "$base" >>"$saida" 2>&1 || rc_smoke=$?
    fi
    if [ "$rc_smoke" -eq 0 ]; then
      echo "test-gnome-smoke-regression: FALHOU ($nome): a fumaça deveria reprovar a regressão" >&2
      exit 1
    fi
  fi
  if ! grep -Eq -- "$padrao" "$saida"; then
    echo "test-gnome-smoke-regression: FALHOU ($nome): reprovou, mas não pelo motivo esperado /$padrao/. O que ela disse:" >&2
    tail -n 15 "$saida" >&2
    exit 1
  fi
  "${H[@]}" stop "$base" >/dev/null 2>&1 || true
  rm -rf "$base" "$saida" "$FONTES/$nome"
  echo "test-gnome-smoke-regression: OK ($nome reprovou na fase $fase, pelo motivo esperado)"
}

if [ "$#" -gt 0 ]; then
  CASOS=("$@")
else
  CASOS=(orientation cofre-segredo cofre-disable cofre-criar-erro cofre-busca cofre-lembrar cofre-mascara ocr-origem colecoes)
fi

for c in "${CASOS[@]}"; do
  case "$c" in
    orientation) _caso orientation patch-orientation-regression.mjs smoke 'No property orientation on StBoxLayout' ;;
    cofre-segredo) _caso cofre-segredo patch-cofre-regression.mjs smoke 'cofre-fonte-segredo\.js falhou' ;;
    cofre-disable) _caso cofre-disable patch-cofre-disable-regression.mjs smoke 'disable não chamou travar' ;;
    cofre-criar-erro) _caso cofre-criar-erro patch-cofre-criar-regression.mjs smoke 'cofre não atingiu erro=1' ;;
    cofre-busca) _caso cofre-busca patch-cofre-busca-regression.mjs smoke 'chegou à busca do lançador' ;;
    cofre-lembrar) _caso cofre-lembrar patch-cofre-lembrar-regression.mjs smoke 'FALHA:guardou-o-texto' ;;
    cofre-mascara) _caso cofre-mascara patch-cofre-mascara-regression.mjs smoke 'FALHA:mascara-ficou' ;;
    # Só a seção do OCR reprova (a lista de seções que falharam é exata): o cofre roda depois dela e passa.
    ocr-origem)
      _caso ocr-origem patch-ocr-origem-regression.mjs smoke \
        'seções que falharam: ditado_ocr \(GNOME' continuar
      ;;
    # Só a seção das coleções do histórico reprova: as anteriores passam, e ela é a última.
    colecoes)
      _caso colecoes patch-colecoes-regression.mjs smoke \
        'seções que falharam: historico_colecoes \(GNOME'
      ;;
    *)
      echo "caso desconhecido: $c" >&2
      exit 2
      ;;
  esac
done
echo "test-gnome-smoke-regression: todos os casos reprovaram pelo motivo certo"
