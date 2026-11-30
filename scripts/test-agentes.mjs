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
const Main = {notify: () => {}};
const {AgentesFundo, tituloCurtoAgente, conversaVisivelNoLancador, agenteRotuloNotificacao, rotuloEstadoSessaoAgente} =
    new Function('Indicador', 'Main', `${block}\nreturn {AgentesFundo, tituloCurtoAgente, conversaVisivelNoLancador, agenteRotuloNotificacao, rotuloEstadoSessaoAgente};`)(Indicador, Main);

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

const t2 = AgentesFundo.registrarTurno({conversaId: '9', titulo: 'Oi', reply: {pending: true}, chat: [], lancador: lanc});
reply.pending = false;
AgentesFundo.finalizarTurno(t2, {precisa: true, agente: 'Claude Code'});
assert.equal(Indicador.precisa, 1);
AgentesFundo.resolverPrecisa('9');
assert.equal(Indicador.precisa, 0);

console.log('test-agentes: ok');