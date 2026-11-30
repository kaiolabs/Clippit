#!/usr/bin/env node
// Testa o trecho @atividade do core.js (tela "O que a IA fez").
//
//   node scripts/test-atividade.mjs

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const source = readFileSync(join(root, 'gnome-extension/clippit-corretor@clippit/core.js'), 'utf8');
const block = source.split('// @atividade:begin')[1].split('\n').slice(1).join('\n').split('// @atividade:end')[0];
const {formatAtividadeQuando, atividadeEstadoLabel, atividadePodeDesfazer, atividadeIcone} =
    new Function(`${block}\nreturn {formatAtividadeQuando, atividadeEstadoLabel, atividadePodeDesfazer, atividadeIcone};`)();

assert.equal(atividadeEstadoLabel({ok: true, desfeito: false}), 'Feito');
assert.equal(atividadeEstadoLabel({desfeito: true}), 'Desfeito');
assert.equal(atividadeEstadoLabel({ok: false}), 'Falhou');
assert.equal(atividadePodeDesfazer({desfazer: {tipo: 'nota'}, desfeito: false, ok: true}), true);
assert.equal(atividadePodeDesfazer({desfazer: null}), false);
assert.equal(atividadePodeDesfazer({desfeito: true, desfazer: {tipo: 'x'}}), false);
assert.equal(atividadeIcone('volume'), 'volume-2');
assert.equal(atividadeIcone('desconhecido'), 'sparkles');
assert.ok(formatAtividadeQuando(Date.now() - 120000).includes('min'));

console.log('test-atividade: ok');