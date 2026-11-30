#!/usr/bin/env node
// Lógica pura do indicador (bloco @indicador no core.js).
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const aqui = dirname(fileURLToPath(import.meta.url));
const fonte = readFileSync(join(aqui, '..', 'gnome-extension', 'clippit-corretor@clippit', 'core.js'), 'utf8');
let bloco = fonte.split('// @indicador:begin')[1]?.split('// @indicador:end')[0];
assert.ok(bloco, 'trecho @indicador não encontrado');
bloco = bloco.replace(/^\s*\([^)]*\)\s*\n?/, '');

const api = new Function(`${bloco}
return {
  montarFonteCopiaJson, capturaPausadaParse, textoEstadoCaptura, textoEstadoIa,
  indicadorIconeModo, truncarTituloJanela, clipSensivel,
};`)();

const {
    montarFonteCopiaJson, capturaPausadaParse, textoEstadoCaptura, textoEstadoIa,
    indicadorIconeModo, truncarTituloJanela, clipSensivel,
} = api;

const agora = Date.UTC(2026, 0, 1, 12, 0, 0);

assert.equal(truncarTituloJanela('a'.repeat(130)).length, 120);
assert.equal(clipSensivel(['text/plain', 'x-kde-passwordManagerHint']), true);
assert.equal(clipSensivel(['text/plain;charset=utf-8']), false);

const json = montarFonteCopiaJson({
    seq: 2,
    sessao: '99',
    ts_ms: agora,
    tipos: ['text/plain'],
    app_id: 'org.gnome.Terminal',
    wm_class: 'gnome-terminal',
    titulo: 'bash',
    proprio: false,
});
assert.deepEqual(json.tipos, ['text/plain']);
assert.equal(json.sensivel, false);
assert.equal(json.proprio, false);
assert.equal(json.seq, 2);

const jsonS = montarFonteCopiaJson({
    seq: 3,
    sessao: '99',
    ts_ms: agora,
    tipos: ['x-kde-passwordManagerHint', 'text/plain'],
    app_id: '',
    wm_class: '',
    titulo: 'x',
    proprio: true,
});
assert.equal(jsonS.sensivel, true);
assert.equal(jsonS.proprio, true);

assert.equal(montarFonteCopiaJson({
    seq: 1, sessao: '1', ts_ms: agora, tipos: ['text/plain'], app_id: '', wm_class: '', titulo: '', proprio: false,
}).segredo, false);
assert.equal(montarFonteCopiaJson({
    seq: 2, sessao: '1', ts_ms: agora, tipos: ['text/plain'], app_id: '', wm_class: '', titulo: '', proprio: true,
    segredo: true,
}).segredo, true);

assert.equal(capturaPausadaParse(null).pausado, false);
assert.equal(capturaPausadaParse('').pausado, true);
assert.equal(capturaPausadaParse('  \n').pausado, true);
assert.deepEqual(capturaPausadaParse(`{"ate_ms":${agora + 60_000}}`, agora), {pausado: true, ate_ms: agora + 60_000});
assert.equal(capturaPausadaParse(`{"ate_ms":${agora - 1}}`, agora).pausado, false);
assert.equal(capturaPausadaParse(`{"ate_ms":${agora - 1}}`, agora).expirado, true);
assert.equal(capturaPausadaParse('{lixo', agora).pausado, true);
assert.equal(capturaPausadaParse('{lixo', agora).invalido, true);

const ate = agora + 90 * 60 * 1000;
const txt = textoEstadoCaptura({pausado: true, ate_ms: ate}, ate - 1000);
assert.match(txt, /^Captura pausada até \d{2}:\d{2}$/);
assert.equal(textoEstadoCaptura({pausado: true, ate_ms: null}), 'Captura pausada');
assert.equal(textoEstadoCaptura({pausado: false}), 'Capturando o histórico');

assert.equal(textoEstadoIa('pronta'), 'IA pronta');
assert.equal(indicadorIconeModo({pausado: false, precisa: 0, ditando: false}), 'normal');
assert.equal(indicadorIconeModo({pausado: true, precisa: 0}), 'pausado');
assert.equal(indicadorIconeModo({ditando: true, precisa: 0}), 'gravando');
assert.equal(indicadorIconeModo({precisa: 1}), 'precisa');

assert.ok(fonte.includes("confOn('mostrar_indicador'"), 'mostrar_indicador lida no core.js');

console.log('indicador (extensão): ok');