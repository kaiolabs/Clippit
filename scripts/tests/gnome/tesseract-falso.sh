#!/usr/bin/env bash
# Tesseract falso para testes headless do OCR por região.
# Imprime um texto conhecido e ignora a imagem.
if [ "${2:-}" = "stdout" ]; then
  printf '%s\n' 'TEXTO OCR TESTE D2'
  exit 0
fi
exit 0