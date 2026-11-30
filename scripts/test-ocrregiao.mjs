#!/usr/bin/env node
// Testa o trecho @ocrregiao do core.js (retângulo, limites e prévia da notificação).
//
//   node scripts/test-ocrregiao.mjs

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const source = readFileSync(join(root, 'gnome-extension/clippit-corretor@clippit/core.js'), 'utf8');
const block = source.split('// @ocrregiao:begin')[1].split('\n').slice(1).join('\n').split('// @ocrregiao:end')[0];
const api = new Function(`${block}\nreturn {ocrRegiaoNormalizar, ocrRegiaoMonitorEm, ocrRegiaoLimitar, ocrRegiaoPequena, ocrRegiaoNotificacaoPreview, OCR_REGIAO_MIN};`)();
const { ocrRegiaoNormalizar, ocrRegiaoMonitorEm, ocrRegiaoLimitar, ocrRegiaoPequena, ocrRegiaoNotificacaoPreview, OCR_REGIAO_MIN } = api;

const mon = {x: 0, y: 0, width: 1280, height: 800};

assert.deepEqual(ocrRegiaoNormalizar(10, 20, 110, 90), {x: 10, y: 20, width: 100, height: 70});
assert.deepEqual(ocrRegiaoNormalizar(110, 90, 10, 20), {x: 10, y: 20, width: 100, height: 70});

let r = ocrRegiaoLimitar({x: -50, y: 0, width: 400, height: 100}, mon);
assert.equal(r.x, 0);
assert.equal(r.width, 350);

r = ocrRegiaoLimitar({x: 1200, y: 700, width: 200, height: 200}, mon);
assert.equal(r.x, 1200);
assert.equal(r.width, 80);
assert.equal(r.height, 100);

assert.equal(ocrRegiaoMonitorEm(100, 50, [mon]), mon);
assert.equal(ocrRegiaoMonitorEm(-1, -1, []), null);

assert.ok(ocrRegiaoPequena({x: 0, y: 0, width: 7, height: 20}, OCR_REGIAO_MIN));
assert.ok(!ocrRegiaoPequena({x: 0, y: 0, width: 8, height: 8}, OCR_REGIAO_MIN));

const long = 'alpha beta gamma delta epsilon zeta eta theta';
assert.equal(ocrRegiaoNotificacaoPreview(long), 'alpha beta gamma delta epsilon zeta eta theta');
assert.equal(ocrRegiaoNotificacaoPreview(long, 4), 'alpha beta gamma delta…');
assert.equal(ocrRegiaoNotificacaoPreview('  um   texto  '), 'um texto');
assert.equal(ocrRegiaoNotificacaoPreview(''), '');

console.log('test-ocrregiao: ok');