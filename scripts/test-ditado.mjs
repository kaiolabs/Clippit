#!/usr/bin/env node
// Testa o trecho @ditado do core.js (modo global, limpeza e espaços).

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const source = readFileSync(join(root, 'gnome-extension/clippit-corretor@clippit/core.js'), 'utf8');
const block = source.split('// @ditado:begin')[1].split('\n').slice(1).join('\n').split('// @ditado:end')[0];
const _CONF_OFF = new Set(['false', '0', 'nao', 'não', 'off', 'desligado', 'no']);
let conf = {};
const confValue = (key, fb) => conf[key] ?? fb;
const confOn = (key, fb = true) => !_CONF_OFF.has(String(confValue(key, fb)).trim().toLowerCase());
const keyOf = id => conf[`atalho_${id}`] ?? ({ditado_global: '<Control><Shift>v', ditar_ia: 'desligado'}[id]);
const keyLabel = (id, sep = ' ') => (keyOf(id) === 'desligado' ? '—' : id === 'ditado_global' ? 'Ctrl+Shift+V' : id);
const {ditadoModoResolvido, ditadoLimparAtivo, ditadoEspacoAntes, ditadoAtivoGlobal, DITADO_MAX_S} =
    new Function('confValue', 'confOn', 'keyOf', 'keyLabel', `${block}
return {ditadoModoResolvido, ditadoLimparAtivo, ditadoEspacoAntes, ditadoAtivoGlobal, DITADO_MAX_S};`)
    (confValue, confOn, keyOf, keyLabel);

conf = {};
assert.equal(ditadoAtivoGlobal(), false);
conf = {ditado_global: 'true'};
assert.equal(ditadoAtivoGlobal(), true);

assert.equal(ditadoModoResolvido(false), 'texto');
conf = {ditado_modo: 'ia'};
assert.equal(ditadoModoResolvido(false), 'ia');
assert.equal(ditadoModoResolvido(true), 'ia');

conf = {ditado_limpar: 'false'};
assert.equal(ditadoLimparAtivo(), false);
conf = {ditado_limpar: 'true'};
assert.equal(ditadoLimparAtivo(), true);

assert.equal(ditadoEspacoAntes('ola', 3), ' ');
assert.equal(ditadoEspacoAntes('ola ', 4), '');
assert.equal(ditadoEspacoAntes('', 0), '');

assert.equal(DITADO_MAX_S, 90);

assert(source.includes("['ditado_global',"), 'DitadoGlobal deve reservar atalho ditado_global');
assert(source.includes("class DitadoGlobal"), 'falta classe DitadoGlobal');

console.log('ditado: ok');