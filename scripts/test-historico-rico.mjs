#!/usr/bin/env node
// Testa o trecho @historico-rico do core.js (cores, arquivos, fila, ícones e rótulos).
//
//   node scripts/test-historico-rico.mjs

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const source = readFileSync(join(root, 'gnome-extension/clippit-corretor@clippit/core.js'), 'utf8');
const block = source.split('// @historico-rico:begin')[1].split('\n').slice(1).join('\n').split('// @historico-rico:end')[0];
const HEX_COLOR = /^#(?:[0-9a-f]{3}|[0-9a-f]{6}|[0-9a-f]{8})$/i;
const api = new Function('HEX_COLOR', `${block}
return {histCorParaHex,histCorParaRgb,histCorParaHsl,histDominioUrl,histResumoArquivos,
  histIconePara,histFormatoDe,histTituloLinha,histSubtituloLinha,histChips,histJsonPreview,
  filaEmpurrar,filaRemover,filaMover,filaRotulo,FILA_MAX,
  comMarcaPropriaAntes,comMarcaPropriaAntesAsync,filaColetaDoTexto,filaJuntarTextos,filaItemEhTexto};`)(HEX_COLOR);

assert.equal(api.histCorParaHex('#f80'), '#ff8800');
assert.equal(api.histCorParaHex('rgb(255, 0, 0)'), '#ff0000');
const rgb = api.histCorParaRgb('#ff8800');
assert.deepEqual(rgb, {r: 255, g: 136, b: 0});
const hsl = api.histCorParaHsl('#ff8800');
assert.ok(hsl && hsl.h >= 0 && hsl.s > 0);

assert.equal(api.histDominioUrl('https://GitHub.com/foo/bar'), 'github.com');

assert.equal(api.histResumoArquivos(['/home/u/a.txt']), 'a.txt · u');
assert.equal(api.histResumoArquivos(['/a/1', '/a/2']), '2 arquivos');

const urlItem = {formato: 'url', texto: 'https://exemplo.org/p'};
assert.equal(api.histTituloLinha(urlItem), 'exemplo.org');
assert.match(api.histSubtituloLinha({formato: 'email', texto: 'a@b.c'}), /E-mail/);

const pinIcon = api.histIconePara({fixado: true, formato: 'texto'});
assert.deepEqual(pinIcon, ['pin', 'acc']);
assert.equal(api.histIconePara({formato: 'json'})[0], 'braces');

const comHtml = {formato: 'url', texto: 'x', tem_html: true};
assert.ok(api.histChips(comHtml).includes('HTML'));

assert.match(api.histJsonPreview('{"a":1}'), /"a": 1/);

let fila = [];
fila = api.filaEmpurrar(fila, {id: 1});
fila = api.filaEmpurrar(fila, {id: 2});
assert.equal(fila.length, 2);
fila = api.filaMover(fila, 1, -1);
assert.equal(fila[0].id, 2);
fila = api.filaRemover(fila, 0);
assert.equal(fila[0].id, 1);
for (let i = 0; i < api.FILA_MAX + 5; i++)
    fila = api.filaEmpurrar(fila, {id: i});
assert.equal(fila.length, api.FILA_MAX);

assert.equal(api.histFormatoDe({tipo: 'image'}), 'imagem');
assert.equal(api.filaRotulo({formato: 'cor', texto: '#abc', cor: '#aabbcc'}), '#aabbcc');

const ordem = [];
const marcar = () => ordem.push('marca');
const copiar = () => { ordem.push('copiar'); return 'ok'; };
assert.equal(api.comMarcaPropriaAntes(marcar, copiar), 'ok');
assert.deepEqual(ordem, ['marca', 'copiar']);
let ordemAsync = [];
await api.comMarcaPropriaAntesAsync(() => ordemAsync.push('marca'), async () => { ordemAsync.push('copiar'); });
assert.deepEqual(ordemAsync, ['marca', 'copiar']);

const r1 = api.filaColetaDoTexto([], 'alfa', '');
assert.equal(r1.fila.length, 1);
assert.equal(r1.fila[0].coletado, true);
assert.equal(r1.fila[0].texto, 'alfa');
const r2 = api.filaColetaDoTexto(r1.fila, 'alfa', 'alfa');
assert.equal(r2.fila.length, 1);
const r3 = api.filaColetaDoTexto(r1.fila, 'beta', 'alfa');
assert.equal(r3.fila.length, 2);

const juntar = await api.filaJuntarTextos([
    {coletado: true, texto: 'um'},
    {id: 9, texto: 'fallback'},
    {tipo: 'image', texto: ''},
], async id => (id === 9 ? 'nove' : ''));
assert.equal(juntar.texto, 'um\nnove');
assert.equal(juntar.pulados, 1);
assert.ok(api.filaItemEhTexto({coletado: true, texto: 'x'}));
assert.ok(!api.filaItemEhTexto({tipo: 'image'}));

console.log('historico-rico: ok');