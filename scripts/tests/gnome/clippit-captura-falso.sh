#!/bin/sh
# O clippit-captura de mentira da fumaça do GNOME headless: não abre janela nenhuma. Só anota que foi chamado (com os
# argumentos e se o Shell passou o "ticket" de ativação) e sai. Assim a fumaça confere que o Alt+P chega ao programa
# certo sem precisar de GTK, de tela nem de compilar o programa de verdade.
set -eu
pasta="${XDG_RUNTIME_DIR:?}/clippit-captura-falso"
mkdir -p "$pasta"
ticket=nao
if [ -n "${XDG_ACTIVATION_TOKEN:-}${DESKTOP_STARTUP_ID:-}" ]; then
  ticket=sim
fi
printf 'chamado args=%s ticket=%s\n' "$*" "$ticket" >> "$pasta/chamadas.log"
