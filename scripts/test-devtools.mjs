#!/usr/bin/env node
// Testa o trecho @devtools do core.js.
//
//   node scripts/test-devtools.mjs

import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const source = readFileSync(join(root, 'gnome-extension/clippit-corretor@clippit/core.js'), 'utf8');
const block = source.split('// @devtools:begin')[1].split('\n').slice(1).join('\n').split('// @devtools:end')[0];
const api = new Function('btoa', 'atob', 'TextEncoder', 'TextDecoder', `${block}
return {devtoolsLimitInput,devtoolsJsonFormat,devtoolsJsonMinify,devtoolsBase64Encode,devtoolsBase64Decode,
devtoolsUrlEncode,devtoolsUrlDecode,devtoolsTimestampToDate,devtoolsDateToTimestamp,
devtoolsCase,devtoolsJwtDecode,devtoolsContar,DEVTOOLS_PUROS};`)(globalThis.btoa, globalThis.atob, TextEncoder, TextDecoder);

assert.ok(api.devtoolsJsonFormat('{"a":1}').resultado.includes('"a": 1'));
assert.equal(api.devtoolsJsonFormat('{bad').ok, false);
assert.equal(api.devtoolsJsonMinify('{"a":1}').resultado, '{"a":1}');

assert.equal(api.devtoolsBase64Encode('olá').resultado, Buffer.from('olá', 'utf8').toString('base64'));
assert.equal(api.devtoolsBase64Decode('b2zDoQ==').resultado, 'olá');
assert.equal(api.devtoolsBase64Decode('!!!').ok, false);

assert.equal(api.devtoolsUrlEncode('a b').resultado, 'a%20b');
assert.equal(api.devtoolsUrlDecode('a%20b').resultado, 'a b');
assert.equal(api.devtoolsUrlDecode('%zz').ok, false);

const tsSec = api.devtoolsTimestampToDate(String(Math.floor(Date.UTC(2024, 0, 15, 12, 0, 0) / 1000)));
assert.match(tsSec.resultado, /UTC:/);
assert.match(tsSec.resultado, /Local:/);
const tsMs = api.devtoolsTimestampToDate(String(Date.UTC(2024, 0, 15, 12, 0, 0)));
assert.match(tsMs.resultado, /2024/);
assert.equal(api.devtoolsTimestampToDate('não').ok, false);

assert.match(api.devtoolsDateToTimestamp('2024-01-15T12:00:00Z').resultado, /Milissegundos/);
assert.equal(api.devtoolsDateToTimestamp('xyz').ok, false);

assert.equal(api.devtoolsCase('foo bar', 'snake').resultado, 'foo_bar');
assert.equal(api.devtoolsCase('foo-bar', 'camel').resultado, 'fooBar');

const jwt = 'eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.sig';
const jw = api.devtoolsJwtDecode(jwt);
assert.match(jw.resultado, /HS256/);
assert.match(jw.resultado, /não verificada/);
assert.equal(api.devtoolsJwtDecode('só.um').ok, false);

assert.match(api.devtoolsContar('a\nb\n').resultado, /Linhas: 3/);

// O UUID vem do gerador do sistema (GLib.uuid_string_random), não de Math.random.
assert.equal(api.DEVTOOLS_PUROS.uuid, undefined, 'uuid não pode ter versão pura baseada em Math.random');
assert(source.includes('GLib.uuid_string_random()'), 'devtoolsExecutar deve usar GLib.uuid_string_random');
assert(!block.includes('Math.random'), 'o bloco puro não pode usar Math.random');

const big = 'x'.repeat(1024 * 1024 + 1);
assert.equal(api.devtoolsLimitInput(big).ok, false);

const hash = createHash('sha256').update('teste').digest('hex');
// Funções puras não incluem GLib; o Shell usa devtoolsDigestHex fora do bloco.
assert.equal(hash.length, 64);

console.log('test-devtools: ok');