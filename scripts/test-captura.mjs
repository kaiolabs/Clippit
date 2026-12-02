#!/usr/bin/env node
// Testa o trecho @captura do core.js (pasta de trabalho, manifesto das fotos, janela da captura, foco e validade da foto
// tirada no instante do Alt+P) e confere que o atalho Alt+P (ligado de fábrica) e o D-Bus `Capturar` estão ligados de
// verdade na extensão.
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
return {capturaPastaValida, capturaManifesto, capturaEhJanelaDela, capturaJanelaSobPonteiro, capturaFotoValida,
    CAPTURA_APP_ID, CAPTURA_PASTA, CAPTURA_FOTO_VALIDADE_MS};`)();
const {
    capturaPastaValida, capturaManifesto, capturaEhJanelaDela, capturaJanelaSobPonteiro, capturaFotoValida,
    CAPTURA_APP_ID, CAPTURA_PASTA, CAPTURA_FOTO_VALIDADE_MS,
} = api;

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

// ---- foto tirada no instante do Alt+P: vale por poucos segundos --------------------------------------------------
// Os tempos são os do GLib.get_monotonic_time(), em microssegundos.
const SEG = 1_000_000;
const ANTES = 5_000 * SEG;
assert.equal(CAPTURA_FOTO_VALIDADE_MS, 8000);
assert.ok(capturaFotoValida(ANTES, ANTES), 'no mesmo instante vale');
assert.ok(capturaFotoValida(ANTES, ANTES + 1 * SEG), 'um segundo depois vale (o programa sobe e pede nesse tempo)');
assert.ok(capturaFotoValida(ANTES, ANTES + 8 * SEG), 'no limite ainda vale');
assert.ok(!capturaFotoValida(ANTES, ANTES + 8 * SEG + 1000), 'um pouco depois do limite não vale');
assert.ok(!capturaFotoValida(ANTES, ANTES + 60 * SEG), 'uma foto velha é de outro momento da tela');
assert.ok(!capturaFotoValida(ANTES, ANTES - 1), 'o relógio não anda para trás');
assert.ok(!capturaFotoValida(0, ANTES), 'sem horário de foto nada vale');
assert.ok(!capturaFotoValida(undefined, ANTES));
assert.ok(!capturaFotoValida(ANTES, null));
assert.ok(!capturaFotoValida(NaN, ANTES));
assert.ok(capturaFotoValida(ANTES, ANTES + 3 * SEG, 5000), 'a validade pode ser outra');
assert.ok(!capturaFotoValida(ANTES, ANTES + 6 * SEG, 5000));

// ---- ligações na extensão ---------------------------------------------------------------------------------------
assert.match(source, /captura: '<Alt>p'/, 'Alt+P é o atalho padrão da captura');
assert.match(source, /<method name="Capturar">/, 'D-Bus Capturar declarado');
assert.match(source, /CapturarAsync: \(\[pasta\], inv\)/, 'D-Bus Capturar tratado');
assert.match(source, /bindShortcuts\(this, \[\['captura',[^\n]*confOn\('captura', true\)/, 'a tecla vem reservada de fábrica (só `captura = false` a solta)');
assert.doesNotMatch(source, /confOn\('captura', false\)/, 'nada trata a captura como desligada por padrão');
assert.match(source, /this\._captura = new Captura\(this\);\s*this\._captura\.enable\(\);/, 'a captura liga com a extensão e conhece o lançador e o assistente');
assert.match(source, /this\._captura\?\.disable\(\);/, 'e desliga com ela');
assert.match(source, /clippitTool\('clippit-captura'\)/, 'abre o programa instalado pelo Clippit');
assert.match(source, /capturaPastaValida\(pasta, GLib\.get_user_runtime_dir\(\)\)/, 'confere a pasta antes de escrever');

// ---- Alt+P com o lançador ou o histórico do Clippit aberto ------------------------------------------------------
// A foto sai no instante da tecla, antes de o programa subir; o D-Bus entrega essa foto; e nada some da foto.
const abrir = source.split('    _abrir() {')[1].split('\n    }\n')[0];
assert.match(abrir, /this\.fotos\.tirar\(\)/, 'o Alt+P fotografa já, antes de abrir o programa');
assert.ok(abrir.indexOf('this.fotos.tirar()') < abrir.indexOf('app.launch('), 'a foto sai antes de o programa ser aberto');
assert.match(abrir, /if \(!this\._minhas\.length\)\s*this\.fotos\.tirar\(\)/, 'com a captura já na tela o Alt+P só avisa o programa');
assert.match(abrir, /this\.fotos\.descartar\(\)/, 'se o programa não abre a foto guardada é descartada');
const capturar = source.split('    async _aiCapturar(pasta) {')[1].split('\n    }\n')[0];
assert.match(capturar, /fotos\.entregar\(pasta\)/, 'o D-Bus entrega a foto do Alt+P');
assert.match(capturar, /capturaFotografarAgora\(pasta\)/, 'sem ela fotografa na hora');
assert.doesNotMatch(capturar, /opacity|sleep\(/, 'o lançador não some nem espera na hora de fotografar');
assert.match(source, /async entregar\(pasta\) \{[\s\S]*capturaFotoValida\(pronta\.em, GLib\.get_monotonic_time\(\)\)/, 'só entrega foto que ainda vale');
assert.match(source, /fotos\.catch\(\(\) => \{\}\)/, 'foto que ninguém pediu e falhou não vira erro solto');
// O lançador sai da frente quando a captura é desenhada (senão o grab modal dele deixa a captura sem teclado nem mouse).
assert.match(source, /ator\.connectObject\('first-frame'/, 'espera a captura ser desenhada');
assert.match(source, /c\?\._lancador\?\._panel\)\s*c\._lancador\._close\(\)/, 'fecha o lançador aberto');
assert.match(source, /c\?\._assistente\?\._panel\)\s*c\._assistente\._close\(\)/, 'e o painel do assistente');
assert.match(source, /Main\.overview\.visible\)\s*Main\.overview\.hide\(\)/, 'e a Visão Geral, que também segura o teclado');

// ---- chips do histórico: rolam de lado, mas sem desenhar a barra de rolagem ----------------------------------------
const chips = source.split('this._colecoesBar = new St.ScrollView({')[1].split('});')[0];
assert.match(chips, /hscrollbar_policy: St\.PolicyType\.EXTERNAL/, 'os chips não mostram a barra de rolagem');
assert.doesNotMatch(chips, /hscrollbar_policy: St\.PolicyType\.(AUTOMATIC|ALWAYS)/);

console.log('test-captura: ok');
