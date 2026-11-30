#!/usr/bin/env node
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const aqui = dirname(fileURLToPath(import.meta.url));
const fonte = readFileSync(join(aqui, '..', 'gnome-extension', 'clippit-corretor@clippit', 'core.js'), 'utf8');
let bloco = fonte.split('// @cofre:begin')[1]?.split('// @cofre:end')[0];
assert.ok(bloco?.trim(), 'trecho @cofre não encontrado no core.js');
bloco = bloco.replace(/^\s*\([^)]*\)\s*\n?/, '');
const api = new Function(`${bloco}
return {
  cofreValidarCriacao, cofreFaseDoEstado, cofreFormatarQuando, cofreRotuloOrigem,
  cofreFiltrarItens, cofreDeveLimparClipboard, cofreParseJsonResposta, cofreInterpretarResposta,
  cofreMensagemErro, cofreModoSenha, cofreModoTextoClaro, cofreModoConfirmacao, cofreRefHistorico,
  cofreRotuloPadraoManual, cofreRotuloPadraoHistorico, cofreProximoModoCriar, cofreExclusivo,
};`)();
const fns = api;

assert.equal(fns.cofreValidarCriacao('curta', 'curta').codigo, 'weak_passphrase');
assert.throws(() => fns.cofreParseJsonResposta('{"erro":{"codigo":"locked","mensagem":"Travado."}}'),
    e => e.codigo === 'locked' && e.cofreCli);
assert.throws(() => fns.cofreParseJsonResposta(''), e => e.codigo === 'io');
assert.throws(() => fns.cofreParseJsonResposta('{lixo'), e => e.codigo === 'io');
const ok = fns.cofreParseJsonResposta('{"existe":true,"destravado":true}');
assert.equal(ok.destravado, true);
assert.equal(fns.cofreInterpretarResposta('{"ok":true}').ok, true);
assert.equal(fns.cofreInterpretarResposta('{"erro":{"codigo":"x","mensagem":"y"}}').codigo, 'x');
assert.match(fns.cofreRotuloPadraoManual(Date.UTC(2026, 0, 15, 14, 30)), /^Segredo \d{2}\/\d{2} \d{2}:\d{2}$/);
assert.match(fns.cofreRotuloPadraoHistorico(Date.UTC(2026, 0, 15, 14, 30)), /^Do histórico \d{2}\/\d{2} \d{2}:\d{2}$/);
assert.equal(fns.cofreModoSenha('trocar2'), true);
assert.equal(fns.cofreModoTextoClaro('novo-rotulo'), true);
// O segredo a guardar é digitado/colado mascarado, como a senha; só rótulos e caminhos aparecem em claro.
assert.equal(fns.cofreModoSenha('novo-texto'), true);
assert.equal(fns.cofreModoTextoClaro('novo-texto'), false);
assert.equal(fns.cofreModoSenha('novo-rotulo'), false);
assert.equal(fns.cofreModoConfirmacao('mover-confirm'), true);
assert.equal(fns.cofreProximoModoCriar('criar1'), 'criar2');

// Criação: tamanho mínimo e confirmação igual.
assert.equal(fns.cofreValidarCriacao('12345678', '12345678').ok, true);
assert.equal(fns.cofreValidarCriacao('12345678', '12345679').codigo, 'mismatch');
assert.equal(fns.cofreValidarCriacao('', '').codigo, 'weak_passphrase');

// Fases do cofre a partir do estado do daemon.
assert.equal(fns.cofreFaseDoEstado(null), 'sem');
assert.equal(fns.cofreFaseDoEstado({existe: false}), 'sem');
assert.equal(fns.cofreFaseDoEstado({existe: true, destravado: false}), 'travado');
assert.equal(fns.cofreFaseDoEstado({existe: true, destravado: true}), 'aberto');

// A referência que vai para `clippit-cofre mover`: o id de um fixado já é "p<número>" (não vira "pp…");
// a linha do histórico é só o número e ganha o "h".
assert.equal(fns.cofreRefHistorico({fixado: true, id: 'p1699999999999'}), 'p1699999999999');
assert.equal(fns.cofreRefHistorico({id: 4521, texto: 'x'}), 'h4521');
assert.equal(fns.cofreRefHistorico({fixado: false, id: '7'}), 'h7');

// O filtro olha só o rótulo (sem acento nem maiúscula), nunca o texto guardado.
const itens = [{id: 'a', rotulo: 'Chave da API', texto: 'zzz'}, {id: 'b', rotulo: 'Senha do banco'}, {id: 'c', rotulo: 'Ação'}];
assert.deepEqual(fns.cofreFiltrarItens(itens, 'SENHA').map(i => i.id), ['b']);
assert.deepEqual(fns.cofreFiltrarItens(itens, 'acao').map(i => i.id), ['c']);
assert.deepEqual(fns.cofreFiltrarItens(itens, 'zzz'), []);
assert.equal(fns.cofreFiltrarItens(itens, '  ').length, 3);

// Limpar a área de transferência: só se ainda tem exatamente o segredo e o prazo está ligado.
// Timer atrasado (suspensão) limpa do mesmo jeito: nada aqui olha o relógio.
assert.equal(fns.cofreDeveLimparClipboard('segredo', 'segredo', 30), true);
assert.equal(fns.cofreDeveLimparClipboard('outra coisa', 'segredo', 30), false);
assert.equal(fns.cofreDeveLimparClipboard('segredo', 'segredo', 0), false);
assert.equal(fns.cofreDeveLimparClipboard(null, 'segredo', 30), false);
assert.equal(fns.cofreDeveLimparClipboard('segredo', '', 30), false);

// Uma ação do cofre por vez: o segundo Enter (ou o clique que vem junto) não repete o pedido ao daemon.
{
    const trava = {ocupado: false};
    let pedidos = 0;
    let liberar;
    const espera = new Promise(r => { liberar = r; });
    const acao = async () => { pedidos++; await espera; return 'feito'; };

    // Se a trava falhar, a segunda ação ficaria esperando `espera`: o prazo curto transforma isso numa falha clara.
    const logo = p => Promise.race([p, new Promise(r => setTimeout(() => r('não voltou na hora'), 100))]);

    const primeira = fns.cofreExclusivo(trava, acao);
    assert.equal(trava.ocupado, true);
    // Enquanto a primeira não terminou, as outras são ignoradas (devolvem undefined) e não chamam a ação.
    assert.equal(await logo(fns.cofreExclusivo(trava, acao)), undefined);
    assert.equal(await logo(fns.cofreExclusivo(trava, acao)), undefined);
    assert.equal(pedidos, 1);
    liberar();
    assert.equal(await primeira, 'feito');
    assert.equal(trava.ocupado, false);
    // Terminou: a próxima vale de novo.
    assert.equal(await fns.cofreExclusivo(trava, async () => 'outra'), 'outra');
}

// Se a ação falha, a trava é solta mesmo assim (senão o cofre ficaria mudo até reiniciar a extensão).
{
    const trava = {ocupado: false};
    await assert.rejects(fns.cofreExclusivo(trava, async () => { throw new Error('daemon fora do ar'); }), /daemon fora do ar/);
    assert.equal(trava.ocupado, false);
    assert.equal(await fns.cofreExclusivo(trava, async () => 'de novo'), 'de novo');
}

// Travas diferentes não se bloqueiam.
{
    const a = {ocupado: false};
    const b = {ocupado: false};
    let liberar;
    const espera = new Promise(r => { liberar = r; });
    const lenta = fns.cofreExclusivo(a, () => espera);
    assert.equal(await fns.cofreExclusivo(b, async () => 'livre'), 'livre');
    liberar();
    await lenta;
}

console.log('test-cofre.mjs: OK');