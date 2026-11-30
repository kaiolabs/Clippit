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
// Só páginas da web: o lançador abre o resultado com o programa padrão do sistema.
for (const ruim of ['javascript:alert(document.cookie)', 'file:///etc/passwd', 'chrome://settings', 'about:blank',
    'data:text/html,<b>x</b>', 'ftp://exemplo.org/arquivo', 'view-source:https://exemplo.org/'])
    assert.equal(navegadorUrlPermitida(ruim), false, ruim);
assert.equal(navegadorUrlPermitida('HTTP://EXEMPLO.ORG/ok'), true);
assert.equal(navegadorUrlPermitida('http://localhost:8080/'), true);
console.log('test-navegador: ok');
