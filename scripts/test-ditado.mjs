#!/usr/bin/env node
// Testa o trecho @ditado do core.js (modo global, limpeza e espaços).

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const source = readFileSync(join(root, 'gnome-extension/clippit-corretor@clippit/core.js'), 'utf8');
const block = source.split('// @ditado:begin')[1].split('\n').slice(1).join('\n').split('// @ditado:end')[0];
const _CONF_OFF = new Set(['false', '0', 'nao', 'não', 'off', 'desligado', 'no']);
let conf = {};
const confValue = (key, fb) => conf[key] ?? fb;
const confOn = (key, fb = true) => !_CONF_OFF.has(String(confValue(key, fb)).trim().toLowerCase());
const keyOf = id => conf[`atalho_${id}`] ?? ({ditado_global: '<Control><Alt>v', ditar_ia: 'desligado'}[id]);
const keyLabel = (id, sep = ' ') => (keyOf(id) === 'desligado' ? '—' : id === 'ditado_global' ? 'Ctrl+Alt+V' : id);
const sleep = ms => new Promise(r => setTimeout(r, ms));
const {ditadoModoResolvido, ditadoLimparAtivo, ditadoEspacoAntes, ditadoAtivoGlobal, ditadoPararGravador, DITADO_MAX_S} =
    new Function('confValue', 'confOn', 'keyOf', 'keyLabel', 'sleep', 'TAG', `${block}
return {ditadoModoResolvido, ditadoLimparAtivo, ditadoEspacoAntes, ditadoAtivoGlobal, ditadoPararGravador, DITADO_MAX_S};`)
    (confValue, confOn, keyOf, keyLabel, sleep, '[teste]');

conf = {};
assert.equal(ditadoAtivoGlobal(), false);
conf = {ditado_global: 'true'};
assert.equal(ditadoAtivoGlobal(), true);

assert.equal(ditadoModoResolvido(false), 'texto');
conf = {ditado_modo: 'ia'};
assert.equal(ditadoModoResolvido(false), 'ia');
assert.equal(ditadoModoResolvido(true), 'ia');

conf = {ditado_limpar: 'false'};
assert.equal(ditadoLimparAtivo(), false);
conf = {ditado_limpar: 'true'};
assert.equal(ditadoLimparAtivo(), true);

assert.equal(ditadoEspacoAntes('ola', 3), ' ');
assert.equal(ditadoEspacoAntes('ola ', 4), '');
assert.equal(ditadoEspacoAntes('', 0), '');

assert.equal(DITADO_MAX_S, 90);

// Parar o gravador: SIGINT e, se ele não sair no prazo, encerra à força. Nunca fica preso esperando.
function gravadorFalso({obedece, aceitaForce = true, falhaNoSinal = false}) {
    const p = {sinais: [], forcado: false, saiu: false, esperas: []};
    const finalizar = () => {
        p.saiu = true;
        for (const cb of p.esperas.splice(0))
            cb();
    };
    p.send_signal = n => {
        if (falhaNoSinal)
            throw new Error('o processo já saiu');
        p.sinais.push(n);
        if (obedece)
            setTimeout(finalizar, 5);
    };
    p.wait_async = (_c, cb) => (p.saiu ? cb() : p.esperas.push(cb));
    p.force_exit = () => {
        p.forcado = true;
        if (aceitaForce)
            finalizar();
    };
    return p;
}
const logs = [];
const logOriginal = console.log;
console.log = (...a) => logs.push(a.join(' '));
try {
    const obediente = gravadorFalso({obedece: true});
    await ditadoPararGravador(obediente, 200);
    assert.deepEqual(obediente.sinais, [2], 'SIGINT (2) deixa o pw-record fechar o arquivo');
    assert.equal(obediente.forcado, false, 'quem obedece não é encerrado à força');

    const teimoso = gravadorFalso({obedece: false});
    const t0 = Date.now();
    await ditadoPararGravador(teimoso, 30);
    assert.equal(teimoso.forcado, true, 'quem não obedece ao SIGINT é encerrado à força');
    assert.ok(Date.now() - t0 < 1000, 'a espera tem prazo');
    assert.ok(logs.some(l => l.includes('encerrado à força')));

    // Nem o force_exit resolve (processo preso no kernel): ainda assim a parada termina.
    const travado = gravadorFalso({obedece: false, aceitaForce: false});
    const t1 = Date.now();
    await ditadoPararGravador(travado, 30);
    assert.equal(travado.forcado, true);
    assert.ok(Date.now() - t1 < 1000, 'a espera depois do force_exit também tem prazo');

    // Processo que já saiu: o send_signal falha e a parada só segue em frente.
    await ditadoPararGravador(gravadorFalso({obedece: true, falhaNoSinal: true}), 30);
} finally {
    console.log = logOriginal;
}

assert(source.includes("['ditado_global',"), 'DitadoGlobal deve reservar atalho ditado_global');
assert(source.includes("class DitadoGlobal"), 'falta classe DitadoGlobal');

console.log('ditado: ok');