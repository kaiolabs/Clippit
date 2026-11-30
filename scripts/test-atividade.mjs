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
const {formatAtividadeQuando, atividadeEstadoLabel, atividadePodeDesfazer, atividadeIcone, comandoVisivel} =
    new Function(`${block}\nreturn {formatAtividadeQuando, atividadeEstadoLabel, atividadePodeDesfazer, atividadeIcone, comandoVisivel};`)();

assert.equal(atividadeEstadoLabel({ok: true, desfeito: false}), 'Feito');
assert.equal(atividadeEstadoLabel({desfeito: true}), 'Desfeito');
assert.equal(atividadeEstadoLabel({ok: false}), 'Falhou');
assert.equal(atividadePodeDesfazer({desfazer: {tipo: 'nota'}, desfeito: false, ok: true}), true);
assert.equal(atividadePodeDesfazer({desfazer: null}), false);
assert.equal(atividadePodeDesfazer({desfeito: true, desfazer: {tipo: 'x'}}), false);
assert.equal(atividadeIcone('volume'), 'volume-2');
assert.equal(atividadeIcone('desconhecido'), 'sparkles');
assert.ok(formatAtividadeQuando(Date.now() - 120000).includes('min'));

// A linha-marca do registro não aparece no cartão "Rodar"; o resto do comando fica igual.
assert.equal(comandoVisivel('mkdir -p a\nmv x a/\n# clippit-auditoria:3fa91c2b\n'), 'mkdir -p a\nmv x a/');
assert.equal(comandoVisivel('ls -la'), 'ls -la');
assert.equal(comandoVisivel(null), '');
assert.equal(comandoVisivel('echo "# clippit-auditoria: só no meio da linha"'), 'echo "# clippit-auditoria: só no meio da linha"');

console.log('test-atividade: ok');