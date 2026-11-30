#!/usr/bin/env node
// Testa o trecho @agentes do core.js (turnos em segundo plano, indicador, notificações).

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const source = readFileSync(join(root, 'gnome-extension/clippit-corretor@clippit/core.js'), 'utf8');
const block = source.split('// @agentes:begin')[1].split('\n').slice(1).join('\n').split('// @agentes:end')[0];
const Indicador = {agentes: 0, precisa: 0, definir(k, v) { this[k] = v; }};
const avisos = [];
const Main = {notify: (titulo, texto) => avisos.push(`${titulo}|${texto}`)};
const {AgentesFundo, tituloCurtoAgente, conversaVisivelNoLancador, agenteRotuloNotificacao, rotuloEstadoSessaoAgente} =
    new Function('Indicador', 'Main', 'TAG', 'console', `${block}\nreturn {AgentesFundo, tituloCurtoAgente, conversaVisivelNoLancador, agenteRotuloNotificacao, rotuloEstadoSessaoAgente};`)(Indicador, Main, 'Clippit', {log: () => {}});

assert.equal(tituloCurtoAgente('  olá   mundo  '), 'olá mundo');
assert.equal(tituloCurtoAgente('x'.repeat(80)).length, 60);
assert.equal(tituloCurtoAgente(''), 'Conversa');

assert.equal(conversaVisivelNoLancador(null, '1'), false);
assert.equal(conversaVisivelNoLancador({_panel: {}, _view: 'ia', _chatId: '1'}, '1'), true);
assert.equal(conversaVisivelNoLancador({_panel: {}, _view: 'ia', _chatId: '2'}, '1'), false);

assert.equal(agenteRotuloNotificacao({provedor: 'codex-cli'}), 'Codex');
assert.equal(agenteRotuloNotificacao({modelo: 'claude-3'}), 'Claude Code');
assert.equal(rotuloEstadoSessaoAgente('aguardando'), 'aguardando você');

const reply = {pending: true};
const lanc = {_panel: null, _view: 'ia', _chatId: '42'};
const turno = AgentesFundo.registrarTurno({conversaId: '42', titulo: 'Teste longo', reply, chat: [], lancador: lanc});
assert.equal(Indicador.agentes, 1);
assert.equal(Indicador.precisa, 0);

reply.pending = false;
AgentesFundo.finalizarTurno(turno, {precisa: false, agente: 'Codex'});
assert.equal(Indicador.agentes, 0);
// launcher fechado: avisa que terminou
assert.deepEqual(avisos, ['Clippit|Codex terminou: Teste longo']);

const t2 = AgentesFundo.registrarTurno({conversaId: '9', titulo: 'Oi', reply: {pending: true}, chat: [], lancador: lanc});
reply.pending = false;
AgentesFundo.finalizarTurno(t2, {precisa: true, agente: 'Claude Code'});
assert.equal(Indicador.precisa, 1);
assert.equal(avisos.at(-1), 'Clippit|Claude Code precisa da sua aprovação: Oi');
AgentesFundo.resolverPrecisa('9');
assert.equal(Indicador.precisa, 0);

// conversa à vista (launcher aberto nela): não incomoda com aviso
avisos.length = 0;
const aberto = {_panel: {}, _view: 'ia', _chatId: '7'};
const t3 = AgentesFundo.registrarTurno({conversaId: '7', titulo: 'Visível', reply: {pending: true}, chat: [], lancador: aberto});
AgentesFundo.finalizarTurno(t3, {precisa: false, agente: 'Codex'});
assert.deepEqual(avisos, []);

// falha com o launcher fechado: avisa que falhou; parar não avisa
const t4 = AgentesFundo.registrarTurno({conversaId: '8', titulo: 'Quebrou', reply: {pending: true}, chat: [], lancador: lanc});
AgentesFundo.finalizarTurno(t4, {precisa: false, agente: 'Agente', erro: true});
assert.deepEqual(avisos, ['Clippit|Agente falhou: Quebrou']);
avisos.length = 0;
const r5 = {pending: true, stopped: true};
const t5 = AgentesFundo.registrarTurno({conversaId: '5', titulo: 'Parado', reply: r5, chat: [], lancador: lanc});
AgentesFundo.finalizarTurno(t5, {precisa: false, agente: 'Codex'});
assert.deepEqual(avisos, []);
assert.equal(Indicador.agentes, 0);

console.log('test-agentes: ok');