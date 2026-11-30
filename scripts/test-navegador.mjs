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
// O Shell 46 (GJS 1.80) não tem URL nem URLSearchParams (nem btoa/atob): o trecho roda com esses nomes
// sombreados por `undefined`. Com `new URL` no filtro, toda página era recusada e nada aparecia.
const SEM_WEB = ['URL', 'URLSearchParams', 'btoa', 'atob'];
const {navegadorUrlPermitida} = new Function(...SEM_WEB, `${block}
return {navegadorUrlPermitida};`)(...SEM_WEB.map(() => undefined));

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

// Formas comuns de página continuam passando.
for (const boa of ['https://exemplo.org', 'https://exemplo.org/', 'https://exemplo.org/a/b.html?x=1&y=dois#secao',
    'https://sub.exemplo.org:443/caminho', 'http://127.0.0.1:3000/x', 'http://[::1]:8080/x', 'https://exemplo.org:/',
    'https://exemplo.org/?q=token', 'https://exemplo.org/?next=/a?token=1', 'https://exemplo.org/#/rota?token=1',
    'https://exemplo.org/caminho%20com%20espaco', 'https://exemplo.org/?', 'https://exemplo.org/?&&',
    '  https://exemplo.org/ok  ', 'https://xn--exemplo-9ya.org/pt', 'https://exemplo.org/a@b'])
    assert.equal(navegadorUrlPermitida(boa), true, boa);

// Usuário e senha na URL, parâmetros e fragmento sensíveis (também escritos com % e +).
for (const ruim of ['https://usuario@host/', 'https://:senha@host/', 'https://u:p@host:8080/x', 'https://@host/',
    'https://host%40evil.com/', 'https://exemplo.org\\@evil.com/',
    'https://x/?TOKEN=1', 'https://x/?a=1&access_token=2', 'https://x/?%74oken=1', 'https://x/?to+ken=1&key=2',
    'https://x/?api_key=1', 'https://x/?apikey=1', 'https://x/?password=1', 'https://x/?passwd', 'https://x/?code=1',
    'https://x/?secret=1', 'https://x/?session=1', 'https://x/?auth=1', 'https://x/?credential=1', 'https://x/?+key+=1',
    'https://x/#token=1', 'https://x/#a=1&api_key=2', 'https://x/#access%5Ftoken=abc', 'https://x/#TOKEN=1'])
    assert.equal(navegadorUrlPermitida(ruim), false, ruim);

// Forma estranha: na dúvida, recusa.
for (const estranha of ['', '   ', null, undefined, 42, 'https://', 'http://', 'https:///caminho', 'https://?x=1',
    'https://#a', 'https:exemplo.org', 'http:/exemplo.org', 'https://exemplo.org/com espaco', 'https://exem plo.org/',
    'https://exemplo.org/\ncaminho', 'https://exemplo.org/\tcaminho', 'https://exemplo.org\\caminho',
    'https://host:99999/', 'https://host:abc/', 'https://ho_st:80x/', 'https://exemplo.org/#%E0%A4%A',
    'https://ex%65mplo.org/', 'https://exêmplo.org/', 'exemplo.org', '//exemplo.org/', '/caminho', 'https://[zz]/'])
    assert.equal(navegadorUrlPermitida(estranha), false, JSON.stringify(estranha));
console.log('test-navegador: ok');
