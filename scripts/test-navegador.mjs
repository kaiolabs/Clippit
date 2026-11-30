#!/usr/bin/env node
// Testa o trecho @navegador do core.js (filtro de URL na extensão).
//
//   node scripts/test-navegador.mjs

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const source = readFileSync(join(root, 'gnome-extension/clippit-corretor@clippit/core.js'), 'utf8');
const block = source.split('// @navegador:begin')[1].split('\n').slice(1).join('\n').split('// @navegador:end')[0];
const {navegadorUrlPermitida} = new Function(`${block}
return {navegadorUrlPermitida};`)();

assert.equal(navegadorUrlPermitida('https://exemplo.org/ok'), true);
assert.equal(navegadorUrlPermitida('https://user:senha@host/'), false);
assert.equal(navegadorUrlPermitida('https://x/?token=1'), false);
assert.equal(navegadorUrlPermitida('https://x/#access_token=abc'), false);
console.log('test-navegador: ok');