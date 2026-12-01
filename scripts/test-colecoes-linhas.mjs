#!/usr/bin/env node
// Testa o trecho da extensão que reparte os chips das coleções do histórico em linhas (entre "@colecoes-linhas:begin"
// e "@colecoes-linhas:end" no core.js): quando os chips não cabem, os últimos descem para a linha de baixo em vez de
// ficarem cortados na borda atrás de uma barra de rolagem de lado.
//
//   node scripts/test-colecoes-linhas.mjs

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const source = readFileSync(join(root, 'gnome-extension/clippit-corretor@clippit/core.js'), 'utf8');
const block = source.split('// @colecoes-linhas:begin')[1].split('\n').slice(1).join('\n').split('// @colecoes-linhas:end')[0];
const { colecoesEmLinhas } = new Function(`${block}\nreturn {colecoesEmLinhas};`)();

const FOLGA = 6;

// Sem chips não há linha nenhuma; com poucos, tudo cabe numa só.
assert.deepEqual(colecoesEmLinhas([], 500, FOLGA), []);
assert.deepEqual(colecoesEmLinhas([80], 500, FOLGA), [[0]]);
assert.deepEqual(colecoesEmLinhas([80, 90, 100], 500, FOLGA), [[0, 1, 2]]);

// O limite é exato: 100 + 6 + 100 = 206 cabe numa linha de 206 e não cabe numa de 205.
assert.deepEqual(colecoesEmLinhas([100, 100], 206, FOLGA), [[0, 1]]);
assert.deepEqual(colecoesEmLinhas([100, 100], 205, FOLGA), [[0], [1]]);

// O chip que estoura a linha desce inteiro (nunca é partido) e a linha seguinte recomeça dele.
assert.deepEqual(colecoesEmLinhas([200, 200, 200], 450, FOLGA), [[0, 1], [2]]);
assert.deepEqual(colecoesEmLinhas([200, 200, 200, 30], 450, FOLGA), [[0, 1], [2, 3]]);

// Um chip mais largo que a linha inteira fica sozinho numa linha (não some e não trava).
assert.deepEqual(colecoesEmLinhas([500, 100, 100], 300, FOLGA), [[0], [1, 2]]);

// O caso da tela do histórico (larguras parecidas com as dos chips de verdade): 15 chips no lançador de 1040 px
// (1018 px de linha) viram duas linhas, com o último chip inteiro no fim da segunda em vez de cortado na borda.
const larguras = [57, 101, 83, 97, 76, 90, 112, 120, 88, 143, 107, 79, 162, 128, 120];
const linhas = colecoesEmLinhas(larguras, 1018, FOLGA);
assert.equal(linhas.length, 2, 'os chips quebram em duas linhas');
assert.deepEqual(linhas.flat(), larguras.map((_, i) => i), 'nenhum chip se perde e a ordem é a mesma');

// Em qualquer combinação: a ordem se mantém, nenhum chip some e nenhuma linha passa da largura (a não ser a de um chip só).
let semente = 12345;
const sorteio = () => (semente = (semente * 1103515245 + 12345) % 2147483648) / 2147483648;
for (let rodada = 0; rodada < 300; rodada++) {
    const n = Math.floor(sorteio() * 25);
    const ls = Array.from({ length: n }, () => 20 + Math.floor(sorteio() * 260));
    const disponivel = 150 + Math.floor(sorteio() * 900);
    const resultado = colecoesEmLinhas(ls, disponivel, FOLGA);
    assert.deepEqual(resultado.flat(), ls.map((_, i) => i), `rodada ${rodada}: ordem e quantidade`);
    for (const [k, linha] of resultado.entries()) {
        assert.ok(linha.length > 0, `rodada ${rodada}: nenhuma linha vazia`);
        const total = linha.reduce((soma, i) => soma + ls[i], 0) + FOLGA * (linha.length - 1);
        assert.ok(linha.length === 1 || total <= disponivel, `rodada ${rodada}: a linha ${k} passou de ${disponivel} (${total})`);
        const proximo = resultado[k + 1];
        if (proximo)
            assert.ok(total + FOLGA + ls[proximo[0]] > disponivel, `rodada ${rodada}: o chip ${proximo[0]} cabia na linha ${k} e desceu à toa`);
    }
}

console.log('ok: coleções do histórico em linhas');
