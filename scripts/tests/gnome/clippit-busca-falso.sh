#!/usr/bin/env bash
# clippit-busca de mentira para a fumaça do GNOME headless: anota os argumentos que recebeu (a fumaça confere que
# nenhum texto do cofre chegou aqui) e responde lista vazia. Não toca em banco de dados nem no histórico de ninguém.
dir="${XDG_DATA_HOME:-$HOME/.local/share}/clippit"
mkdir -p "$dir"
printf '%s\n' "$*" >>"$dir/busca-falso-calls.log"
echo '[]'
