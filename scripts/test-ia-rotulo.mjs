#!/usr/bin/env node
// Testa o trecho da extensão que descobre quem responde a IA (entre "@ia-rotulo:begin" e "@ia-rotulo:end" no
// core.js): roda o `clippit-correct --ia-rotulos` na primeira vez e só de novo quando o corretor.conf muda,
// avisa a tela quando a resposta chega e nunca fica em laço se o programa falhar.
//
//   node scripts/test-ia-rotulo.mjs

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const source = readFileSync(join(root, 'gnome-extension/clippit-corretor@clippit/core.js'), 'utf8');
const block = source.split('// @ia-rotulo:begin')[1].split('\n').slice(1).join('\n').split('// @ia-rotulo:end')[0];

// O mundo de fora, como o core.js o vê: o carimbo do conf, o programa que roda e o que ele responde.
let confCache;
let rodadas;
let pendentes; // cada rodada espera ser respondida: {argv, resolve, reject}
const logs = [];
const api = new Function(
    'confValue', 'runProcess', 'CORRECTOR_CMD', 'TAG', 'console', '_confCache',
    `${block}\nreturn {iaRotulo, iaRotuloRodape, iaRodapeTarefa, iaUso, iaUsoBarras, iaTempoCurto, _iaRotulos, _iaUso};`,
)(
    () => null,
    (argv, input, timeout) => new Promise((resolve, reject) => {
        rodadas.push({ argv, input, timeout });
        pendentes.push({ resolve, reject });
    }),
    'clippit-correct', '[teste]', { log: texto => logs.push(texto) },
    new Proxy({}, { get: (_t, nome) => confCache[nome] }),
);
const { iaRotulo, iaRotuloRodape, iaRodapeTarefa, iaUso, iaUsoBarras, iaTempoCurto, _iaRotulos, _iaUso } = api;

const reset = stamp => {
    confCache = { stamp };
    rodadas = [];
    pendentes = [];
    logs.length = 0;
    Object.assign(_iaRotulos, { stamp: undefined, valores: null, carregando: false });
    Object.assign(_iaUso, { valores: null, quando: 0, carregando: false, aoChegar: null });
};
const tick = () => new Promise(r => setImmediate(r));
const RESPOSTA = JSON.stringify({
    chat: { curto: 'Codex · gpt-6-luna', completo: 'Codex · gpt-6-luna · esforço Baixo', local: false, ferramentas: false },
    acoes: { curto: 'IA local', completo: 'IA local', local: true, ferramentas: true },
});

// A primeira vez: pergunta ao programa, devolve null até a resposta chegar e avisa a tela quando chega.
reset('1.0');
let avisos = 0;
assert.equal(iaRotulo('chat', () => avisos++), null, 'antes da resposta não há rótulo (a tela mostra "IA", não chuta)');
assert.equal(rodadas.length, 1);
assert.deepEqual(rodadas[0].argv, ['clippit-correct', '--ia-rotulos']);
assert.equal(rodadas[0].input, null);
assert.equal(iaRotulo('chat', () => avisos++), null);
assert.equal(rodadas.length, 1, 'redesenhar a tela enquanto espera não pergunta de novo');
pendentes[0].resolve(RESPOSTA);
await tick();
assert.equal(avisos, 1, 'a tela é avisada quando a resposta chega');
assert.equal(iaRotulo('chat').completo, 'Codex · gpt-6-luna · esforço Baixo');
assert.equal(iaRotulo('chat').ferramentas, false);
assert.equal(iaRotulo('acoes').curto, 'IA local');
assert.equal(iaRotulo('tarefa-que-nao-existe'), null);
assert.equal(rodadas.length, 1, 'com o conf igual, nunca mais pergunta');

// O conf mudou (o painel trocou o modelo): pergunta de novo, e a resposta nova vale.
confCache.stamp = '2.0';
assert.equal(iaRotulo('chat').curto, 'Codex · gpt-6-luna', 'enquanto espera, mostra o último nome conhecido');
assert.equal(rodadas.length, 2);
pendentes[1].resolve(JSON.stringify({ chat: { curto: 'IA local', completo: 'IA local', local: true, ferramentas: true } }));
await tick();
assert.equal(iaRotulo('chat').curto, 'IA local');
assert.equal(rodadas.length, 2);

// O conf mudou DE NOVO no meio da pergunta: ao terminar, a tela se redesenha, vê o conf novo e pergunta outra vez.
reset('1.0');
let redesenhos = 0;
const redesenhar = () => {
    redesenhos++;
    iaRotulo('chat', redesenhar);
};
iaRotulo('chat', redesenhar);
confCache.stamp = '2.0';
iaRotulo('chat', redesenhar);
assert.equal(rodadas.length, 1, 'uma pergunta por vez');
pendentes[0].resolve(RESPOSTA);
await tick();
assert.equal(rodadas.length, 2, 'o conf que mudou no meio da pergunta vale depois dela');
pendentes[1].resolve(RESPOSTA);
await tick();
assert.equal(rodadas.length, 2);
assert.equal(redesenhos, 2);

// O programa falhou ou respondeu lixo: nada de laço, o último nome conhecido fica e a tela é avisada.
for (const falha of [p => p.reject(new Error('saiu com código 1')), p => p.resolve('isto não é JSON')]) {
    reset('1.0');
    let chegou = 0;
    assert.equal(iaRotulo('chat', () => chegou++), null);
    falha(pendentes[0]);
    await tick();
    assert.equal(chegou, 1, 'a tela é avisada mesmo na falha (ela volta a pedir só quando o conf mudar)');
    assert.equal(iaRotulo('chat', () => chegou++), null);
    assert.equal(rodadas.length, 1, 'falhou: não repete em laço');
    assert(logs.length >= 1, 'a falha vai para o log');
}
reset('1.0');
iaRotulo('chat', () => {});
pendentes[0].resolve(RESPOSTA);
await tick();
confCache.stamp = '2.0';
iaRotulo('chat', () => {});
pendentes[1].reject(new Error('caiu'));
await tick();
assert.equal(iaRotulo('chat').curto, 'Codex · gpt-6-luna', 'falhou a segunda: o nome antigo continua valendo');

// Sem corretor.conf (carimbo nulo): pergunta uma vez, não a cada desenho.
reset(null);
iaRotulo('chat', () => {});
assert.equal(rodadas.length, 1);
pendentes[0].resolve(RESPOSTA);
await tick();
iaRotulo('chat', () => {});
assert.equal(rodadas.length, 1);

// Rodapé do chat em modo terminal: nome do programa, não modelo+esforço.
reset('term');
iaRotulo('chat');
pendentes[0].resolve(JSON.stringify({
    chat: {curto: 'Codex · gpt-6-luna', completo: 'Codex · gpt-6-luna · esforço Baixo', provedor: 'Codex', modo: 'terminal'},
}));
await tick();
assert.equal(iaRotuloRodape('chat'), 'Codex · modo terminal');
reset('conv');
iaRotulo('chat');
pendentes[0].resolve(JSON.stringify({
    chat: {curto: 'Codex · gpt-6-luna', completo: 'Codex · gpt-6-luna · esforço Baixo', provedor: 'Codex', modo: 'conversa'},
}));
await tick();
assert.equal(iaRotuloRodape('chat'), 'Codex · gpt-6-luna · esforço Baixo');

// Rodapé de uma tarefa: o nome do lugar, quem responde de verdade e, nas assinaturas, o limite usado.
reset('rodape');
assert.equal(iaRodapeTarefa('assistente', 'Assistente'), 'Assistente', 'sem o rótulo, só o nome do lugar');
pendentes[0].resolve(JSON.stringify({
    assistente: {completo: 'Codex · gpt-6-luna · esforço Alto', usa: 'Codex · gpt-6-luna · esforço Alto', local: false,
        reserva_local: false, provedor_id: 'cli-codex'},
    corretor: {completo: 'Codex · gpt-6-luna', usa: 'IA local · Qwen 3.5 0.8B', local: false, reserva_local: true,
        provedor_id: 'cli-codex'},
}));
await tick();
assert.equal(iaRodapeTarefa('assistente', 'Assistente'), 'Assistente · Codex · gpt-6-luna · esforço Alto',
    'o uso ainda não chegou: o modelo já aparece');
assert.deepEqual(rodadas[1].argv, ['clippit-correct', '--ia-uso']);
let redesenhouUso = 0;
iaRodapeTarefa('assistente', 'Assistente', () => redesenhouUso++);
assert.equal(rodadas.length, 2, 'enquanto o uso chega, não pergunta de novo');
assert.deepEqual(iaUsoBarras('assistente'), [], 'o uso ainda não chegou: sem barrinhas');
const daqui = s => Date.now() / 1000 + s;
pendentes[1].resolve(JSON.stringify({'cli-codex': {texto: 'limite 5 h: 38%', atualizado: 1, limites: [
    {nome: '5h', usado_pct: 38, reinicia_em: daqui(3 * 3600)},
    {nome: 'sem', usado_pct: 80, reinicia_em: daqui(-60)},
    {nome: '30d', usado_pct: 10, reinicia_em: null},
]}}));
await tick();
assert.equal(redesenhouUso, 1);
assert.equal(iaRodapeTarefa('assistente', 'Assistente'), 'Assistente · Codex · gpt-6-luna · esforço Alto',
    'o limite não vai mais no texto: vai em barrinhas');
assert.deepEqual(iaUsoBarras('assistente').map(l => l.nome), ['5h', '30d'], 'janela que já reiniciou não aparece');
assert.deepEqual(iaUsoBarras('corretor'), [], 'quem corrige é o modelo local: sem barrinhas do Codex');
assert.deepEqual(iaUsoBarras('nao-existe'), []);
assert.equal(iaTempoCurto(daqui(4 * 3600 + 40 * 60 + 5)), '4h 40m');
assert.equal(iaTempoCurto(daqui(24 * 3600 + 21 * 3600 + 30)), '1d 21h');
assert.equal(iaTempoCurto(daqui(35 * 60 + 5)), '35m');
assert.equal(iaTempoCurto(null), '');
assert.equal(iaTempoCurto(daqui(-5)), '');
assert.equal(iaRodapeTarefa('corretor', 'Corretor'), 'Corretor · IA local · Qwen 3.5 0.8B',
    'quem corrige é o modelo do computador: o limite do Codex não entra');
assert.equal(iaRotuloRodape('assistente'), 'Codex · gpt-6-luna · esforço Alto');
assert.equal(rodadas.length, 2, 'com o uso fresco, não pergunta de novo');

// Se o programa do uso falhar, só tenta de novo depois do prazo (nunca a cada redesenho).
reset('uso-falha');
iaRotulo('assistente');
pendentes[0].resolve(JSON.stringify({assistente: {usa: 'Codex · x', local: false, provedor_id: 'cli-codex'}}));
await tick();
iaRodapeTarefa('assistente', 'Assistente');
pendentes[1].reject(new Error('sem programa'));
await tick();
iaRodapeTarefa('assistente', 'Assistente');
iaRodapeTarefa('assistente', 'Assistente');
assert.equal(rodadas.length, 2, 'falhou: não repete em laço');
assert.equal(iaUso('', null), '', 'sem provedor, sem uso');

console.log('rótulos da IA (extensão): ok');
