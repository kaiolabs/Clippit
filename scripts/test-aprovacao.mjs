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
    `${block}\nreturn {parseAprovar, bodyPerguntar, bodyAprovacaoCancelar, approveEnterAllowed, approveOpcaoNegar, approveStateLabel, approveOffersButtons, convMsgAprovacao, saveFieldsAprovacao, CHAT_PERGUNTAR_TIMEOUT, CHAT_APPROVE_GUARD_MS, CHAT_APROVACAO_CANCEL_TIMEOUT};`,
)();
const {
    parseAprovar, bodyPerguntar, bodyAprovacaoCancelar, approveEnterAllowed, approveOpcaoNegar,
    approveStateLabel, approveOffersButtons, convMsgAprovacao, saveFieldsAprovacao,
    CHAT_PERGUNTAR_TIMEOUT, CHAT_APPROVE_GUARD_MS, CHAT_APROVACAO_CANCEL_TIMEOUT,
} = api;

assert.equal(CHAT_PERGUNTAR_TIMEOUT, 480);
assert.equal(CHAT_APPROVE_GUARD_MS, 600);
assert.equal(CHAT_APROVACAO_CANCEL_TIMEOUT, 5);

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
assert.deepEqual(bodyPerguntar({pergunta: 'oi', historico: [], conversa: '1730000000'}), {
    pergunta: 'oi', historico: [], confirmado: null, anexos: [], aprovacao: null, conversa: '1730000000',
});
assert.deepEqual(bodyPerguntar({pergunta: 'oi', historico: []}), {
    pergunta: 'oi', historico: [], confirmado: null, anexos: [], aprovacao: null,
});
assert.deepEqual(bodyPerguntar({
    pergunta: 'oi', historico: [{role: 'user', content: 'oi'}], aprovacao: {id: 't1', decisao: 'permitir'},
}), {
    pergunta: 'oi', historico: [{role: 'user', content: 'oi'}], confirmado: null, anexos: [], aprovacao: {id: 't1', decisao: 'permitir'},
});

assert.deepEqual(bodyAprovacaoCancelar('ap-1'), {
    pergunta: '', historico: [], confirmado: null, anexos: [], aprovacao: {id: 'ap-1', decisao: 'cancelar'},
});

// Trava de Enter: 600 ms depois que o cartão fica disponível.
const t0 = 1_000_000;
assert.equal(approveEnterAllowed(t0 + 100, t0), false);
assert.equal(approveEnterAllowed(t0 + 600, t0), true);
assert.equal(approveEnterAllowed(t0 + 599, t0), false);
assert.equal(approveEnterAllowed(t0, null), false);

// Esc: a opção negar existe quando o servidor mandou.
assert.equal(approveOpcaoNegar({approve: {opcoes: [{id: 'permitir', rotulo: 'P'}, {id: 'negar', rotulo: 'N'}]}}).id, 'negar');
assert.equal(approveOpcaoNegar({approve: {opcoes: [{id: 'permitir', rotulo: 'P'}]}}), null);

// Rótulos de decisão.
assert.equal(approveStateLabel('permitir'), 'Permitido.');
assert.equal(approveStateLabel('sessao'), 'Permitido nesta conversa.');
assert.equal(approveStateLabel('negar'), 'Negado.');
assert.equal(approveStateLabel('cancelado'), 'Cancelado.');
assert.equal(approveStateLabel('no'), 'Não respondido.');

// Botões só com cartão vivo pendente.
assert.equal(approveOffersButtons({approve: {id: 'a'}, approveState: undefined}), true);
assert.equal(approveOffersButtons({approve: {id: 'a'}, approveState: 'permitir'}), false);
assert.equal(approveOffersButtons({approve: {id: 'a'}, approveState: 'no'}), false);
assert.equal(approveOffersButtons({approve: {id: 'a'}, approveState: 'cancelado'}), false);

// Fechar dispara cancelar só uma vez: depois de cancelado, não há botões.
const fechou = {approve: {id: 'z', titulo: 't', opcoes: [{id: 'permitir', rotulo: 'Ok'}]}, approveState: 'cancelado'};
assert.equal(approveOffersButtons(fechou), false);
assert.equal(approveStateLabel(fechou.approveState), 'Cancelado.');

// Conversa salva: respondido restaura; sem resposta vira não respondido (sem botão).
const answered = convMsgAprovacao({approve: {id: 'z', titulo: 't', opcoes: [{id: 'permitir', rotulo: 'Ok'}]}, approveState: 'permitir'});
assert.equal(answered.approveState, 'permitir');
assert.equal(approveOffersButtons(answered), false);

const stale = convMsgAprovacao({approve: {id: 'z', titulo: 't', opcoes: [{id: 'permitir', rotulo: 'Ok'}]}});
assert.equal(stale.approveState, 'no');
assert.equal(approveOffersButtons(stale), false);

assert.deepEqual(saveFieldsAprovacao({approve: {id: 'z'}}), {approve: {id: 'z'}, approveState: 'no'});
assert.deepEqual(saveFieldsAprovacao({approve: {id: 'z'}, approveState: 'sessao'}), {approve: {id: 'z'}, approveState: 'sessao'});
assert.deepEqual(saveFieldsAprovacao({approve: {id: 'z'}, approveState: 'cancelado'}), {approve: {id: 'z'}, approveState: 'cancelado'});
assert.deepEqual(saveFieldsAprovacao({text: 'sem cartão'}), {approve: undefined, approveState: undefined});

console.log('ok');