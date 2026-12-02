#!/usr/bin/env node
// Testa o trecho @captura do core.js (pasta de trabalho, manifesto das fotos, janela da captura e foco) e confere
// que o atalho Alt+P e o D-Bus `Capturar` estão ligados de verdade na extensão.
//
//   node scripts/test-captura.mjs

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const source = readFileSync(join(root, 'gnome-extension/clippit-corretor@clippit/core.js'), 'utf8');
const block = source.split('// @captura:begin')[1].split('\n').slice(1).join('\n').split('// @captura:end')[0];
const api = new Function(`${block}
return {capturaPastaValida, capturaManifesto, capturaEhJanelaDela, capturaJanelaSobPonteiro, CAPTURA_APP_ID, CAPTURA_PASTA};`)();
const { capturaPastaValida, capturaManifesto, capturaEhJanelaDela, capturaJanelaSobPonteiro, CAPTURA_APP_ID, CAPTURA_PASTA } = api;

const RUNTIME = '/run/user/1000';

// ---- pasta de trabalho: só uma pasta logo abaixo de $XDG_RUNTIME_DIR/clippit-captura/ -----------------------------
assert.equal(CAPTURA_PASTA, 'clippit-captura');
assert.ok(capturaPastaValida(`${RUNTIME}/clippit-captura/4242-1700000000000000000`, RUNTIME));
assert.ok(capturaPastaValida(`${RUNTIME}/clippit-captura/4242-1700000000000000000/`, RUNTIME), 'barra no fim vale');
assert.ok(capturaPastaValida(`${RUNTIME}/clippit-captura/abc_DEF-1.2`, RUNTIME));
assert.ok(capturaPastaValida(`${RUNTIME}/clippit-captura/1`, `${RUNTIME}/`), 'o runtime pode vir com barra no fim');

for (const ruim of [
    '/tmp/qualquer-coisa',
    '/etc',
    `${RUNTIME}`,
    `${RUNTIME}/clippit-captura`,
    `${RUNTIME}/clippit-captura/`,
    `${RUNTIME}/clippit-captura/../outra`,
    `${RUNTIME}/clippit-captura/..`,
    `${RUNTIME}/clippit-captura/.oculta`,
    `${RUNTIME}/clippit-captura/a/b`,
    `${RUNTIME}/clippit-captura/a/../../b`,
    `${RUNTIME}/clippit-capturax/1`,
    `${RUNTIME}x/clippit-captura/1`,
    `${RUNTIME}/clippit-captura/com espaco`,
    `${RUNTIME}/clippit-captura/a\u0000b`,
    '',
    null,
    undefined,
    42,
]) {
    assert.equal(capturaPastaValida(ruim, RUNTIME), false, `recusa ${JSON.stringify(ruim)}`);
}
assert.equal(capturaPastaValida(`${RUNTIME}/clippit-captura/1`, ''), false, 'sem runtime nada vale');
assert.equal(capturaPastaValida(`${RUNTIME}/clippit-captura/1`, 'relativo'), false, 'runtime relativo não vale');
assert.equal(capturaPastaValida(`${RUNTIME}/clippit-captura/1`, undefined), false);

// ---- manifesto: o que o programa lê (as chaves são as mesmas de captura/gnome.rs) ------------------------------
const pasta = `${RUNTIME}/clippit-captura/1-2`;
const dois = [
    { x: 0, y: 0, width: 1920, height: 1080, escala: 1 },
    { x: 1920, y: 0, width: 1280, height: 1024, escala: 2 },
];
assert.deepEqual(capturaManifesto(dois, pasta), [
    { x: 0, y: 0, largura: 1920, altura: 1080, escala: 1, arquivo: `${pasta}/mon0.png` },
    { x: 1920, y: 0, largura: 1280, altura: 1024, escala: 2, arquivo: `${pasta}/mon1.png` },
]);
assert.equal(capturaManifesto(dois, `${pasta}/`)[0].arquivo, `${pasta}/mon0.png`, 'barra no fim não duplica');
assert.equal(capturaManifesto([{ x: 0, y: 0, width: 800, height: 600 }], pasta)[0].escala, 1, 'sem escala vale 1');
assert.equal(capturaManifesto([{ x: 0, y: 0, width: 800, height: 600, escala: 0 }], pasta)[0].escala, 1, 'escala 0 vale 1');
assert.equal(capturaManifesto([{ x: 0, y: 0, width: 800, height: 600, escala: 1.25 }], pasta)[0].escala, 1.25, 'escala fracionária');
assert.deepEqual(capturaManifesto([], pasta), []);
// o JSON é o que vai pelo D-Bus: nada de undefined/NaN
for (const item of capturaManifesto(dois, pasta)) {
    assert.deepEqual(JSON.parse(JSON.stringify(item)), item);
}

// ---- janela da captura ------------------------------------------------------------------------------------------
assert.equal(CAPTURA_APP_ID, 'com.clippit.Captura');
assert.ok(capturaEhJanelaDela('com.clippit.Captura'));
assert.ok(!capturaEhJanelaDela('com.clippit.Dashboard'));
assert.ok(!capturaEhJanelaDela('com.clippit.Captura.Outra'));
assert.ok(!capturaEhJanelaDela(''));
assert.ok(!capturaEhJanelaDela(null));

// ---- foco: a janela sob o ponteiro ------------------------------------------------------------------------------
const telas = [
    { x: 0, y: 0, width: 1920, height: 1080 },
    { x: 1920, y: 0, width: 1280, height: 1024 },
];
assert.equal(capturaJanelaSobPonteiro(telas, 100, 100), 0);
assert.equal(capturaJanelaSobPonteiro(telas, 2000, 10), 1);
assert.equal(capturaJanelaSobPonteiro(telas, 1919, 1079), 0, 'último pixel da primeira');
assert.equal(capturaJanelaSobPonteiro(telas, 1920, 0), 1, 'primeiro pixel da segunda');
assert.equal(capturaJanelaSobPonteiro(telas, 5000, 5000), 0, 'fora de todas: a primeira');
assert.equal(capturaJanelaSobPonteiro([], 10, 10), 0);
assert.equal(
    capturaJanelaSobPonteiro([{ x: -1280, y: 0, width: 1280, height: 800 }, { x: 0, y: 0, width: 1920, height: 1080 }], -5, 5),
    0,
    'monitor à esquerda da origem (coordenada negativa)',
);

// ---- ligações na extensão ---------------------------------------------------------------------------------------
assert.match(source, /captura: '<Alt>p'/, 'Alt+P é o atalho padrão da captura');
assert.match(source, /<method name="Capturar">/, 'D-Bus Capturar declarado');
assert.match(source, /CapturarAsync: \(\[pasta\], inv\)/, 'D-Bus Capturar tratado');
assert.match(source, /bindShortcuts\(this, \[\['captura',[^\n]*confOn\('captura', false\)/, 'a tecla só é reservada com captura = true');
assert.match(source, /this\._captura = new Captura\(\);\s*this\._captura\.enable\(\);/, 'a captura liga com a extensão');
assert.match(source, /this\._captura\?\.disable\(\);/, 'e desliga com ela');
assert.match(source, /clippitTool\('clippit-captura'\)/, 'abre o programa instalado pelo Clippit');
assert.match(source, /capturaPastaValida\(pasta, GLib\.get_user_runtime_dir\(\)\)/, 'confere a pasta antes de escrever');

console.log('test-captura: ok');
