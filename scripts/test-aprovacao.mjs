#!/usr/bin/env node
// Valida o bloco @aprovacao do core.js: parser tolerante, corpo do --perguntar, rótulos e persistência.
//
//   node scripts/test-aprovacao.mjs

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const source = readFileSync(join(root, 'gnome-extension/clippit-corretor@clippit/core.js'), 'utf8');
const block = source.split('// @aprovacao:begin')[1].split('\n').slice(1).join('\n').split('// @aprovacao:end')[0];

const api = new Function(
    `${block}\nreturn {parseAprovar, bodyPerguntar, approveStateLabel, approveOffersButtons, convMsgAprovacao, saveFieldsAprovacao, CHAT_PERGUNTAR_TIMEOUT};`,
)();
const {parseAprovar, bodyPerguntar, approveStateLabel, approveOffersButtons, convMsgAprovacao, saveFieldsAprovacao, CHAT_PERGUNTAR_TIMEOUT} = api;

assert.equal(CHAT_PERGUNTAR_TIMEOUT, 480);

// Parser tolerante: tipos ruins não quebram; opções vazias viram só Negar.
assert.equal(parseAprovar(null), null);
assert.equal(parseAprovar(42), null);
assert.deepEqual(parseAprovar({id: 'só-opcoes', titulo: 'Pedido', opcoes: []}).opcoes, [{id: 'negar', rotulo: 'Negar'}]);
assert.deepEqual(parseAprovar({id: 'x', titulo: 'Rodar comando', detalhe: 'ls -la', opcoes: [
    {id: 'permitir', rotulo: 'Permitir'}, {id: 'sessao', rotulo: 'Sempre nesta conversa'}, {id: 'negar', rotulo: 'Negar'},
]}), {
    id: 'x', tipo: 'permissao', titulo: 'Rodar comando', detalhe: 'ls -la', opcoes: [
        {id: 'permitir', rotulo: 'Permitir'}, {id: 'sessao', rotulo: 'Sempre nesta conversa'}, {id: 'negar', rotulo: 'Negar'},
    ],
});

// Corpo do pedido: confirmar antigo intacto; aprovacao opcional.
assert.deepEqual(bodyPerguntar({pergunta: 'oi', historico: [], confirmado: 'rm x', anexos: []}), {
    pergunta: 'oi', historico: [], confirmado: 'rm x', anexos: [], aprovacao: null,
});
assert.deepEqual(bodyPerguntar({
    pergunta: 'oi', historico: [{role: 'user', content: 'oi'}], aprovacao: {id: 't1', decisao: 'permitir'},
}), {
    pergunta: 'oi', historico: [{role: 'user', content: 'oi'}], confirmado: null, anexos: [], aprovacao: {id: 't1', decisao: 'permitir'},
});

// Rótulos de decisão.
assert.equal(approveStateLabel('permitir'), 'Permitido.');
assert.equal(approveStateLabel('sessao'), 'Permitido nesta conversa.');
assert.equal(approveStateLabel('negar'), 'Negado.');
assert.equal(approveStateLabel('no'), 'Não respondido.');

// Botões só com cartão vivo pendente.
assert.equal(approveOffersButtons({approve: {id: 'a'}, approveState: undefined}), true);
assert.equal(approveOffersButtons({approve: {id: 'a'}, approveState: 'permitir'}), false);
assert.equal(approveOffersButtons({approve: {id: 'a'}, approveState: 'no'}), false);

// Conversa salva: respondido restaura; sem resposta vira não respondido (sem botão).
const answered = convMsgAprovacao({approve: {id: 'z', titulo: 't', opcoes: [{id: 'permitir', rotulo: 'Ok'}]}, approveState: 'permitir'});
assert.equal(answered.approveState, 'permitir');
assert.equal(approveOffersButtons(answered), false);

const stale = convMsgAprovacao({approve: {id: 'z', titulo: 't', opcoes: [{id: 'permitir', rotulo: 'Ok'}]}});
assert.equal(stale.approveState, 'no');
assert.equal(approveOffersButtons(stale), false);

assert.deepEqual(saveFieldsAprovacao({approve: {id: 'z'}}), {approve: {id: 'z'}, approveState: 'no'});
assert.deepEqual(saveFieldsAprovacao({approve: {id: 'z'}, approveState: 'sessao'}), {approve: {id: 'z'}, approveState: 'sessao'});
assert.deepEqual(saveFieldsAprovacao({text: 'sem cartão'}), {approve: undefined, approveState: undefined});

console.log('ok');