#!/usr/bin/env node
// Testa o trecho @corretorconf do core.js: modos, pausa, trechos, apps ignorados e selo.

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const source = readFileSync(join(root, 'gnome-extension/clippit-corretor@clippit/core.js'), 'utf8');
const block = source.split('// @corretorconf:begin')[1].split('\n').slice(1).join('\n').split('// @corretorconf:end')[0];

let conf = {};
const confValue = (key, fallback) => conf[key] ?? fallback;
const _CONF_OFF = new Set(['false', '0', 'nao', 'não', 'off', 'desligado', 'no']);
const confOn = (key, fallback = true) =>
    !_CONF_OFF.has(String(confValue(key, fallback)).trim().toLowerCase());

const api = new Function(
    'confValue', 'confOn',
    `${block}\nreturn {
        corretorClampInt, corretorPausaMs, corretorChunkWords, corretorVerificarModo, corretorModoAuto,
        corretorChunkFrasePronta, corretorAppsIgnorados, corretorAppIgnorado, corretorResultSignature,
        corretorSeloTamanho, corretorSeloPosicao, corretorSeloSomeOkMs, corretorBadgeLabelText,
    };`,
)(confValue, confOn);

const {
    corretorClampInt, corretorPausaMs, corretorChunkWords, corretorVerificarModo, corretorModoAuto,
    corretorChunkFrasePronta, corretorAppsIgnorados, corretorAppIgnorado, corretorResultSignature,
    corretorSeloTamanho, corretorSeloPosicao, corretorSeloSomeOkMs, corretorBadgeLabelText,
} = api;

const reset = () => { conf = {}; };

// clamp e padrões
reset();
assert.equal(corretorPausaMs(), 500);
conf = { pausa_ms: '49' };
assert.equal(corretorPausaMs(), 150);
conf = { pausa_ms: '99999' };
assert.equal(corretorPausaMs(), 3000);
conf = { pausa_ms: 'x' };
assert.equal(corretorPausaMs(), 500);
assert.equal(corretorClampInt('3.9', 1, 10, 5), 3);

reset();
assert.equal(corretorChunkWords(), 16);
conf = { trecho_palavras: '5' };
assert.equal(corretorChunkWords(), 6);
conf = { trecho_palavras: '99' };
assert.equal(corretorChunkWords(), 40);

// modo e legado verificar_sozinho
reset();
assert.equal(corretorVerificarModo(), 'digitando');
assert(corretorModoAuto());
conf = { verificar_sozinho: 'false' };
assert.equal(corretorVerificarModo(), 'manual');
assert(!corretorModoAuto());
conf = { verificar_sozinho: 'false', verificar_modo: 'digitando' };
assert.equal(corretorVerificarModo(), 'manual');
conf = { verificar_sozinho: 'true', verificar_modo: 'frase' };
assert.equal(corretorVerificarModo(), 'frase');
conf = { verificar_modo: 'MANUAL' };
assert.equal(corretorVerificarModo(), 'manual');
conf = { verificar_modo: 'lixo' };
assert.equal(corretorVerificarModo(), 'digitando');
for (const off of ['off', 'desligado', 'no', ' OFF ', 'Desligado']) {
    conf = { verificar_sozinho: off, verificar_modo: 'digitando' };
    assert.equal(corretorVerificarModo(), 'manual', off);
}

// frase terminada
const line = { s: 0, e: 20 };
const chCursor = { text: 'ainda digitando', s: 0, e: 17, lineS: 0, lineE: 20 };
const chFim = { text: 'Pronto.', s: 0, e: 7, lineS: 0, lineE: 7 };
const chLinha = { text: 'sem pontuação', s: 0, e: 13, lineS: 0, lineE: 13 };
assert(!corretorChunkFrasePronta(chCursor, line, true));
assert(corretorChunkFrasePronta(chFim, { s: 0, e: 7 }, true));
assert(corretorChunkFrasePronta(chLinha, { s: 0, e: 13 }, true));
assert(corretorChunkFrasePronta(chCursor, line, false));

// apps ignorados
reset();
assert.deepEqual(corretorAppsIgnorados(), []);
conf = { apps_ignorados: ' Firefox ,CODE, ,gedit ' };
assert.deepEqual(corretorAppsIgnorados(), ['firefox', 'code', 'gedit']);
assert(corretorAppIgnorado('firefox', 'outro'));
assert(corretorAppIgnorado('outro', 'code'));
assert(!corretorAppIgnorado('slack', 'discord'));

// assinatura do resultado do servidor (inclui trecho_palavras normalizado)
reset();
const s0 = corretorResultSignature();
conf = { corrigir_ortografia: 'true', idiomas_corretor: 'pt' };
assert.notEqual(corretorResultSignature(), s0);
reset();
const sChunk = corretorResultSignature();
conf = { trecho_palavras: '20' };
assert.notEqual(corretorResultSignature(), sChunk);
conf = { trecho_palavras: '3' };
assert.notEqual(corretorResultSignature(), sChunk);
const sChunkClamped = corretorResultSignature();
conf = { trecho_palavras: '3', pausa_ms: '999' };
assert.equal(corretorResultSignature(), sChunkClamped);

// selo
reset();
assert.equal(corretorSeloTamanho(), 'normal');
conf = { selo_tamanho: 'compacto' };
assert.equal(corretorSeloTamanho(), 'compacto');
assert.equal(corretorBadgeLabelText('ok', '✓  Sem erros'), '✓');
conf = { selo_tamanho: 'enorme' };
assert.equal(corretorSeloTamanho(), 'normal');
assert.equal(corretorSeloPosicao(), 'abaixo');
conf = { selo_posicao: 'acima' };
assert.equal(corretorSeloPosicao(), 'acima');
assert.equal(corretorSeloSomeOkMs(), 0);
conf = { selo_some_ok: '5' };
assert.equal(corretorSeloSomeOkMs(), 5000);
conf = { selo_some_ok: '100' };
assert.equal(corretorSeloSomeOkMs(), 60000);

assert(source.includes('// @corretorconf:begin') && source.includes('corretorResultSignature'));
console.log('test-corretor-conf: ok (' + 36 + ' asserções)');