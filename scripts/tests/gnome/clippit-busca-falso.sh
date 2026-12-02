#!/usr/bin/env bash
# clippit-busca de mentira para a fumaça do GNOME headless: anota os argumentos que recebeu (a fumaça confere que
# nenhum texto do cofre chegou aqui) e responde lista vazia. Não toca em banco de dados nem no histórico de ninguém.
# Exceção: `colecoes` devolve as coleções do histórico de alguém com bastante coisa copiada (as nove de tipo e
# cinco apps, alguns de nome comprido): mais do que cabe numa linha do lançador.
dir="${XDG_DATA_HOME:-$HOME/.local/share}/clippit"
mkdir -p "$dir"
printf '%s\n' "$*" >>"$dir/busca-falso-calls.log"
if [ "${1:-}" = "colecoes" ]; then
  cat <<'JSON'
[
  {"id": "hoje", "nome": "Hoje", "icone": "clock", "contagem": 0},
  {"id": "semana", "nome": "Esta semana", "icone": "history", "contagem": 408},
  {"id": "fixados", "nome": "Fixados", "icone": "pin", "contagem": 4},
  {"id": "imagens", "nome": "Imagens", "icone": "image", "contagem": 130},
  {"id": "links", "nome": "Links", "icone": "link", "contagem": 34},
  {"id": "cores", "nome": "Cores", "icone": "palette", "contagem": 1},
  {"id": "arquivos", "nome": "Arquivos", "icone": "folder", "contagem": 1},
  {"id": "codigo", "nome": "Código", "icone": "terminal", "contagem": 3},
  {"id": "emails", "nome": "E-mails", "icone": "mail", "contagem": 8},
  {"id": "app:chrome", "nome": "Google Chrome", "icone": "app-window", "contagem": 120},
  {"id": "app:wl-clipboard", "nome": "wl-clipboard", "icone": "app-window", "contagem": 90},
  {"id": "app:cursor", "nome": "Cursor", "icone": "app-window", "contagem": 60},
  {"id": "app:slack", "nome": "Slack - Kaio Vinicius (MD) - Suitable", "icone": "app-window", "contagem": 40},
  {"id": "app:code", "nome": "Visual Studio Code", "icone": "app-window", "contagem": 12}
]
JSON
  exit 0
fi
echo '[]'
