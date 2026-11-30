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
// O Shell 46 (GJS 1.80) não tem btoa, atob, URL nem URLSearchParams: o trecho roda com esses nomes
// sombreados por `undefined`, como no Shell. Antes o teste entregava o btoa/atob do Node e escondia a falha.
const SEM_WEB = ['btoa', 'atob', 'URL', 'URLSearchParams'];
const api = new Function(...SEM_WEB, 'TextEncoder', 'TextDecoder', `${block}
return {devtoolsLimitInput,devtoolsJsonFormat,devtoolsJsonMinify,devtoolsBase64Encode,devtoolsBase64Decode,
devtoolsBase64ParaBytes,devtoolsBytesParaBase64,
devtoolsUrlEncode,devtoolsUrlDecode,devtoolsTimestampToDate,devtoolsDateToTimestamp,
devtoolsCase,devtoolsJwtDecode,devtoolsContar,DEVTOOLS_PUROS};`)(...SEM_WEB.map(() => undefined), TextEncoder, TextDecoder);
const sombreados = new Function(...SEM_WEB, `return [${SEM_WEB.map(n => `typeof ${n}`).join(',')}];`)(...SEM_WEB.map(() => undefined));
assert.deepEqual(sombreados, SEM_WEB.map(() => 'undefined'));

assert.ok(api.devtoolsJsonFormat('{"a":1}').resultado.includes('"a": 1'));
assert.equal(api.devtoolsJsonFormat('{bad').ok, false);
assert.equal(api.devtoolsJsonMinify('{"a":1}').resultado, '{"a":1}');

assert.equal(api.devtoolsBase64Encode('olá').resultado, Buffer.from('olá', 'utf8').toString('base64'));
assert.equal(api.devtoolsBase64Decode('b2zDoQ==').resultado, 'olá');
assert.equal(api.devtoolsBase64Decode('!!!').ok, false);

// Base64 à mão contra o do Node: todos os tamanhos de 0 a 70 bytes (cobre os três tipos de preenchimento).
for (let n = 0; n <= 70; n++) {
    const bytes = Uint8Array.from({length: n}, (_, i) => (i * 37 + n * 11) & 0xff);
    const esperado = Buffer.from(bytes).toString('base64');
    assert.equal(api.devtoolsBytesParaBase64(bytes), esperado, `codificar ${n} bytes`);
    assert.deepEqual(Array.from(api.devtoolsBase64ParaBytes(esperado)), Array.from(bytes), `decodificar ${n} bytes`);
}
assert.equal(api.devtoolsBase64Encode('').resultado, '');
assert.equal(api.devtoolsBase64Decode('').resultado, '');
assert.equal(api.devtoolsBase64Encode('Clippit 🚀 ação').resultado, Buffer.from('Clippit 🚀 ação').toString('base64'));
assert.equal(api.devtoolsBase64Decode(Buffer.from('Clippit 🚀 ação').toString('base64')).resultado, 'Clippit 🚀 ação');
// Mesma regra de validade do atob: espaço é ignorado, `=` é opcional, o resto é erro.
const amostras = ['YQ==', 'YQ=', 'YQ', 'Y', 'YWJj', 'YWJj\nZGVm', ' YW Jj ', 'YWJj=', 'YQ===', 'YQ==YQ==', 'Y=Q=',
    'YW-j', 'YW_j', 'YWJ', 'YWJjZ', '====', 'é', 'YWJj\u00a0', 'AAAA', '////', '++++', 'a'];
for (const amostra of amostras) {
    let ref = null;
    try {
        ref = Uint8Array.from(Buffer.from(atob(amostra), 'latin1'));
    } catch (_e) { /* inválido para o atob */ }
    const meu = api.devtoolsBase64ParaBytes(amostra);
    assert.equal(meu === null, ref === null, `validade de ${JSON.stringify(amostra)}`);
    if (ref)
        assert.deepEqual(Array.from(meu), Array.from(ref), `bytes de ${JSON.stringify(amostra)}`);
}
// Um texto grande (600 KiB; o Base64 dele ainda cabe no limite de 1 MiB) passa pelo laço e volta igual.
const grande = 'á'.repeat(300 * 1024);
const grandeB64 = api.devtoolsBase64Encode(grande);
assert.equal(grandeB64.ok, true);
assert.equal(api.devtoolsBase64Decode(grandeB64.resultado).resultado, grande);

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
// JWT de verdade: base64url sem preenchimento, com `-` e `_`, e UTF-8 na carga (o atob estragava os acentos).
const b64url = obj => Buffer.from(JSON.stringify(obj)).toString('base64url');
const cabeca = b64url({alg: 'HS256', typ: 'JWT'});
const carga = b64url({nome: 'José ação', filtro: '???>>>', ok: true});
assert.match(carga, /[-_]/, 'a carga de teste precisa exercitar o alfabeto da URL');
const jw2 = api.devtoolsJwtDecode(`${cabeca}.${carga}.assinatura`);
assert.equal(jw2.ok, true);
assert.match(jw2.resultado, /"nome": "José ação"/);
assert.match(jw2.resultado, /"filtro": "\?\?\?>>>"/);
assert.equal(api.devtoolsJwtDecode(`${cabeca}.não-é-base64!.x`).ok, false);
assert.equal(api.devtoolsJwtDecode(`${cabeca}.${b64url('texto').slice(0, 5)}.x`).ok, false);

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