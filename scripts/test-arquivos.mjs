// Os arquivos dos passos do chat (miniatura para imagem, atalho para o resto) são calculados em dois lugares: no trecho
// @passos do core.js (extensão GNOME) e em quickshell/lib/arquivos.js. Os mesmos casos rodam nos dois: se um mudar
// sem o outro, o teste falha.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const raiz = join(dirname(fileURLToPath(import.meta.url)), '..');
const ler = (...partes) => readFileSync(join(raiz, ...partes), 'utf8');
const COMUNS = ['arquivosValidos', 'imagensDaResposta', 'rotuloDoArquivo', 'miniaturaProvisoria', 'tamanhoMiniatura', 'urlDoArquivo'];

const bloco = ler('gnome-extension', 'clippit-corretor@clippit', 'core.js').split('// @passos:begin')[1]?.split('// @passos:end')[0];
assert.ok(bloco, 'trecho @passos não encontrado no core.js');
const gnome = new Function(`${bloco}\nreturn {${COMUNS.join(', ')}};`)();
const quickshell = new Function(`${ler('quickshell', 'lib', 'arquivos.js').replace('.pragma library', '')}
return {${[...COMUNS, 'pastaDe', 'mimePorCaminho', 'DECODIFICAR_L', 'DECODIFICAR_A', 'MINI_MAX_L', 'MINI_MAX_A'].join(', ')}};`)();

const img = (caminho, extra = {}) => ({caminho, nome: caminho.split('/').pop(), tipo: 'imagem', acao: '', ...extra});

for (const [tela, h] of [['GNOME', gnome], ['Quickshell', quickshell]]) {
    const em = texto => `${tela}: ${texto}`;

    // arquivosValidos: tira o que não presta, deduplica, limita e completa o que faltou.
    for (const passo of [undefined, null, {}, {arquivos: null}, {arquivos: 'x'}, {arquivos: {}}, {arquivos: []}])
        assert.deepEqual(h.arquivosValidos(passo), [], em(`sem arquivos: ${JSON.stringify(passo)}`));
    assert.deepEqual(h.arquivosValidos({arquivos: [null, 'texto', 7, {}, {nome: 'x'}, {caminho: ''}, {caminho: '  '},
        {caminho: 'relativo/a.png'}, {caminho: 42}]}), [], em('entradas inválidas'));
    assert.deepEqual(h.arquivosValidos({arquivos: [{caminho: '/a/praia.png', nome: 'praia.png', tipo: 'imagem', acao: 'gerado'}]}),
        [img('/a/praia.png', {acao: 'gerado'})], em('entrada completa'));
    assert.deepEqual(h.arquivosValidos({arquivos: [{caminho: ' /a/b/nota.md ', tipo: 'qualquer', acao: 7}]}),
        [{caminho: '/a/b/nota.md', nome: 'nota.md', tipo: 'arquivo', acao: ''}], em('completa nome, tipo e ação'));
    assert.deepEqual(h.arquivosValidos({arquivos: [{caminho: '/a/b', nome: '  '}]})[0].nome, 'b', em('nome em branco'));
    assert.equal(h.arquivosValidos({arquivos: [img('/x/a.png'), img('/x/a.png'), {caminho: '/x/a.png', tipo: 'arquivo'}]}).length, 1,
        em('mesmo caminho uma vez só'));
    const muitos = Array.from({length: 10}, (_, i) => img(`/x/${i}.png`));
    assert.deepEqual(h.arquivosValidos({arquivos: muitos}).map(a => a.nome), muitos.slice(0, 6).map(a => a.nome), em('no máximo 6'));

    // imagensDaResposta: só as imagens, de todos os passos, sem repetir.
    for (const msg of [undefined, null, {}, {steps: null}, {steps: []}, {steps: [{}, {arquivos: []}]}])
        assert.deepEqual(h.imagensDaResposta(msg), [], em(`sem imagens: ${JSON.stringify(msg)}`));
    assert.deepEqual(h.imagensDaResposta({steps: [
        {arquivos: [img('/i/a.png'), {caminho: '/i/b.txt', tipo: 'arquivo'}]},
        {arquivos: [img('/i/a.png'), img('/i/c.jpg')]},
    ]}).map(a => a.caminho), ['/i/a.png', '/i/c.jpg'], em('imagens de vários passos'));

    // Rótulo do atalho.
    assert.equal(h.rotuloDoArquivo({nome: 'a.txt', acao: 'criado'}), 'a.txt · criado', em('rótulo com ação'));
    assert.equal(h.rotuloDoArquivo({nome: 'a.txt', acao: ''}), 'a.txt', em('rótulo sem ação'));

    // Miniatura: cabe no teto e nunca passa do tamanho natural.
    assert.deepEqual(h.tamanhoMiniatura(1672, 941), {largura: 560, altura: 315}, em('paisagem grande'));
    assert.deepEqual(h.tamanhoMiniatura(1024, 1536), {largura: 227, altura: 340}, em('retrato grande'));
    assert.deepEqual(h.tamanhoMiniatura(64, 64), {largura: 64, altura: 64}, em('ícone não estica'));
    assert.deepEqual(h.tamanhoMiniatura(560, 340), {largura: 560, altura: 340}, em('exatamente no teto'));
    assert.deepEqual(h.tamanhoMiniatura(1, 5000), {largura: 1, altura: 340}, em('nunca zero'));
    for (const [l, a] of [[0, 0], [-5, 10], [NaN, 10], [undefined, undefined], ['x', 'y'], [100, 0]])
        assert.deepEqual(h.tamanhoMiniatura(l, a), h.miniaturaProvisoria(), em(`tamanho desconhecido: ${l}x${a}`));
    assert.deepEqual(h.miniaturaProvisoria(), {largura: 560, altura: 315}, em('caixa provisória'));

    // file://: cada trecho codificado, para valer em url("...") do CSS, Image.source e xdg-open.
    const urls = {
        '/tmp/foo.png': 'file:///tmp/foo.png',
        '/tmp/a b.png': 'file:///tmp/a%20b.png',
        '/tmp/a#1.png': 'file:///tmp/a%231.png',
        '/tmp/a?x=1': 'file:///tmp/a%3Fx%3D1',
        '/tmp/100%/a.png': 'file:///tmp/100%25/a.png',
        '/tmp/o"ho.png': 'file:///tmp/o%22ho.png',
        '/tmp/(par).png': 'file:///tmp/%28par%29.png',
        "/tmp/it's*!.png": 'file:///tmp/it%27s%2A%21.png',
        '/tmp/a\\b.png': 'file:///tmp/a%5Cb.png',
        '/tmp/ação/árvore.png': 'file:///tmp/a%C3%A7%C3%A3o/%C3%A1rvore.png',
        '/': 'file:///',
    };
    for (const [caminho, url] of Object.entries(urls))
        assert.equal(h.urlDoArquivo(caminho), url, em(`url de ${caminho}`));
}

// Só do Quickshell: a pasta do chip, o tipo para o wl-copy e o tamanho em que a imagem é decodificada.
assert.equal(quickshell.pastaDe('/home/u/projeto/a.py'), '/home/u/projeto');
assert.equal(quickshell.pastaDe('/a.py'), '/');
assert.equal(quickshell.mimePorCaminho('/x/Foto.PnG'), 'image/png');
assert.equal(quickshell.mimePorCaminho('/x/a.jpg'), 'image/jpeg');
assert.equal(quickshell.mimePorCaminho('/x/a.jpeg'), 'image/jpeg');
assert.equal(quickshell.mimePorCaminho('/x/a.svg'), 'image/svg+xml');
assert.equal(quickshell.mimePorCaminho('/x/a.txt'), '');
assert.equal(quickshell.mimePorCaminho('/x/sem-extensao'), '');
assert.equal(quickshell.mimePorCaminho('/x/constructor'), '');
assert.equal(quickshell.DECODIFICAR_L, 2 * quickshell.MINI_MAX_L);
assert.equal(quickshell.DECODIFICAR_A, 2 * quickshell.MINI_MAX_A);

console.log('arquivos dos passos (GNOME e Quickshell): ok');
