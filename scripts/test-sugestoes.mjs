#!/usr/bin/env node
// Testa o trecho @sugestoes do core.js (sugestões da tela inicial do lançador).
//
//   node scripts/test-sugestoes.mjs

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const source = readFileSync(join(root, 'gnome-extension/clippit-corretor@clippit/core.js'), 'utf8');
const block = source.split('// @sugestoes:begin')[1].split('\n').slice(1).join('\n').split('// @sugestoes:end')[0];
const { sugestoesDeComandos } = new Function(`${block}\nreturn {sugestoesDeComandos};`)();

const cmds = [
    {id: 'cmd:historico', title: 'Histórico'},
    {id: 'cmd:lock', title: 'Bloquear tela'},
    {id: 'cmd:clippit', title: 'Configurações do Clippit'},
];

// Comando que não existe (a IA desligada tira o "cmd:ia") não pode virar item sem título.
const sug = sugestoesDeComandos(cmds, ['cmd:historico', 'cmd:ia', 'cmd:game', 'cmd:clippit', 'cmd:lock']);
assert.deepEqual(sug.map(i => i.id), ['cmd:historico', 'cmd:clippit', 'cmd:lock'], 'segue a ordem pedida, sem os ausentes');
assert.ok(sug.every(i => typeof i.title === 'string' && i.title), 'todo item tem título');
assert.ok(sug.every(i => i.section === 'Sugestões' && i.score === 0));

// Não altera os comandos originais.
assert.equal(cmds[0].section, undefined);

// Nenhum comando disponível: lista vazia (e não um item vazio).
assert.deepEqual(sugestoesDeComandos([], ['cmd:ia']), []);
assert.deepEqual(sugestoesDeComandos(cmds, []), []);

console.log('test-sugestoes: ok');
