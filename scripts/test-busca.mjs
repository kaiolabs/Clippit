#!/usr/bin/env node
// Testa o trecho @busca do core.js: o índice da busca do lançador (apps, painéis de Configurações do GNOME e ações dos
// apps), sem GNOME. Os apps abaixo são os de uma instalação comum, com os nomes como o GNOME os mostra em português e o
// nome original em inglês (que o .desktop também guarda).
//
//   node scripts/test-busca.mjs
// (CLIPPIT_CORE=/outro/core.js testa uma cópia do core.js.)

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { performance } from 'node:perf_hooks';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const source = readFileSync(process.env.CLIPPIT_CORE ?? join(root, 'gnome-extension/clippit-corretor@clippit/core.js'), 'utf8');
const block = source.split('// @busca:begin')[1].split('\n').slice(1).join('\n').split('// @busca:end')[0];
const B = new Function(`${block}
return {buscaEntrada, buscaConsultar, buscaTermos, buscaPainelDe, buscaNivel, buscaCampo, buscaDistancia, buscaEncadeado, buscaNotaDeNome,
    BUSCA_GRUPOS, BUSCA_GRUPOS_ACOES, BUSCA_CATEGORIAS, BUSCA_PAINEIS, BUSCA_MINIMO};`)();

// ---- Os apps de teste -------------------------------------------------------------------------------------------------
const app = (id, nome, extra = {}) => B.buscaEntrada({tipo: 'app', id, nome, nomeOriginal: nome, ...extra});
const painel = (id, nome, comando, extra = {}) => B.buscaEntrada({tipo: 'config', id, nome, nomeOriginal: nome, painel: B.buscaPainelDe(comando), ...extra});
const acao = (id, acaoId, nome, pai) => B.buscaEntrada({tipo: 'acao', id, acao: acaoId, nome, pai: {nome: pai, nomeOriginal: pai}});
const titulos = (lista, n = 5) => lista.slice(0, n).map(r => r.entrada.id + (r.entrada.acao ? `#${r.entrada.acao}` : ''));
const busca = (corpus, q) => B.buscaConsultar(corpus, q);
const primeiro = (corpus, q) => titulos(busca(corpus, q), 1)[0];

const corpus = [
    app('org.gnome.Nautilus.desktop', 'Arquivos', {nomeOriginal: 'Files', palavras: ['pasta', 'gerenciador', 'explorar', 'disco', 'nautilus', 'folder', 'manager'],
        categorias: 'GNOME;GTK;Utility;Core;FileManager;', executavel: 'nautilus', descricao: 'Acesse e organize arquivos'}),
    app('org.gnome.Calculator.desktop', 'Calculadora', {nomeOriginal: 'Calculator', categorias: 'GNOME;GTK;Utility;Calculator;', executavel: 'gnome-calculator'}),
    app('org.gnome.TextEditor.desktop', 'Editor de Texto', {nomeOriginal: 'Text Editor', categorias: 'GNOME;GTK;Utility;TextEditor;', executavel: 'gnome-text-editor'}),
    app('org.gnome.Terminal.desktop', 'Terminal', {categorias: 'GNOME;GTK;System;TerminalEmulator;', executavel: 'gnome-terminal'}),
    app('com.alacritty.Alacritty.desktop', 'Alacritty', {generico: 'Terminal', genericoOriginal: 'Terminal', categorias: 'System;TerminalEmulator;', executavel: 'alacritty'}),
    app('com.google.Chrome.desktop', 'Google Chrome', {generico: 'Navegador da Internet', genericoOriginal: 'Web Browser',
        categorias: 'Network;WebBrowser;', executavel: '/usr/bin/flatpak run com.google.Chrome'}),
    app('brave-browser.desktop', 'Brave Web Browser', {generico: 'Navegador da Internet', genericoOriginal: 'Web Browser', categorias: 'Network;WebBrowser;', executavel: 'brave-browser-stable'}),
    app('yad-icon-browser.desktop', 'Ícone do navegador', {nomeOriginal: 'Icon Browser', categorias: 'GTK;Development;', executavel: 'yad-icon-browser'}),
    app('code.desktop', 'Visual Studio Code', {categorias: 'Utility;TextEditor;Development;IDE;', executavel: '/usr/share/code/code'}),
    app('cursor.desktop', 'Cursor', {categorias: 'Utility;TextEditor;Development;IDE;', executavel: '/usr/share/cursor/cursor'}),
    app('factorio.desktop', 'Factorio', {categorias: 'Game;', descricao: 'Jogue no Steam'}),
    app('steam.desktop', 'Steam', {categorias: 'Network;FileTransfer;Game;', executavel: 'steam'}),
    app('org.gnome.Settings.desktop', 'Configurações', {nomeOriginal: 'Settings', categorias: 'GNOME;GTK;Settings;', executavel: 'gnome-control-center'}),
    app('nvidia-settings.desktop', 'NVIDIA X Server Settings', {executavel: 'nvidia-settings'}),
    app('org.gnome.clocks.desktop', 'Relógios', {nomeOriginal: 'Clocks', categorias: 'GNOME;GTK;Utility;Clock;', executavel: 'gnome-clocks'}),
    app('org.gnome.Weather.desktop', 'Meteorologia', {nomeOriginal: 'Weather', categorias: 'GNOME;GTK;Utility;'}),
    app('org.gnome.SystemMonitor.desktop', 'Monitor do sistema', {nomeOriginal: 'System Monitor', categorias: 'GNOME;GTK;System;Monitor;', executavel: 'gnome-system-monitor'}),
    app('org.gnome.DiskUtility.desktop', 'Discos', {nomeOriginal: 'Disks', categorias: 'GNOME;GTK;System;Filesystem;', executavel: 'gnome-disks'}),
    app('discord.desktop', 'Discord', {categorias: 'Network;InstantMessaging;', executavel: 'discord'}),
    app('org.gnome.Software.desktop', 'Programas', {nomeOriginal: 'Software', categorias: 'GNOME;GTK;System;PackageManager;', executavel: 'gnome-software'}),
    app('Software Inc..desktop', 'Software Inc.', {categorias: 'Game;'}),
    app('org.gnome.Rhythmbox3.desktop', 'Rhythmbox', {categorias: 'GNOME;GTK;AudioVideo;Audio;Player;', executavel: 'rhythmbox'}),
    app('org.gnome.Totem.desktop', 'Vídeos', {nomeOriginal: 'Videos', categorias: 'GNOME;GTK;AudioVideo;Player;Video;', executavel: 'totem'}),
    app('org.gnome.Snapshot.desktop', 'Câmera', {nomeOriginal: 'Camera', categorias: 'GNOME;GTK;AudioVideo;Video;Recorder;'}),
    app('libreoffice-writer.desktop', 'LibreOffice Writer', {categorias: 'Office;WordProcessor;', executavel: 'libreoffice --writer'}),
    app('libreoffice-calc.desktop', 'LibreOffice Calc', {categorias: 'Office;Spreadsheet;', executavel: 'libreoffice --calc'}),
    app('org.gnome.Calendar.desktop', 'Calendário', {nomeOriginal: 'Calendar', categorias: 'GNOME;GTK;Office;Calendar;'}),
    app('org.gnome.Evolution.desktop', 'Evolution', {categorias: 'GNOME;Office;Email;Calendar;ContactManagement;'}),
    app('org.gnome.FileRoller.desktop', 'File Roller', {generico: 'Gerenciador de arquivos compactados', genericoOriginal: 'Archive Manager', palavras: ['zip', 'tar', 'rar'],
        categorias: 'GTK;GNOME;Utility;Archiving;Compression;'}),
    app('org.gnome.DejaDup.desktop', 'Backups', {nomeOriginal: 'Backups', categorias: 'GNOME;GTK;Utility;Archiving;'}),
    app('dbeaver-ce.desktop', 'dbeaver-ce', {categorias: 'Development;Database;'}),
    app('org.gnome.eog.desktop', 'Visualizador de imagens', {nomeOriginal: 'Image Viewer', categorias: 'Graphics;2DGraphics;RasterGraphics;GTK;Viewer;', executavel: 'eog'}),
    app('org.gnome.Evince.desktop', 'Visualizador de documentos', {nomeOriginal: 'Document Viewer', categorias: 'GNOME;GTK;Office;Viewer;', executavel: 'evince'}),
    app('claude.desktop', 'Claude', {executavel: 'claude'}),
    painel('gnome-wifi-panel.desktop', 'Wi-Fi', 'gnome-control-center wifi', {palavras: ['Network', 'Wireless', 'Wi-Fi', 'Wifi', 'IP', 'LAN'], descricao: 'Control how you connect to Wi-Fi networks'}),
    painel('gnome-bluetooth-panel.desktop', 'Bluetooth', 'gnome-control-center bluetooth', {palavras: ['Wireless', 'Bluetooth']}),
    painel('gnome-sound-panel.desktop', 'Som', 'gnome-control-center sound', {nomeOriginal: 'Sound', palavras: ['Audio', 'Microphone']}),
    painel('gnome-display-panel.desktop', 'Telas', 'gnome-control-center display', {nomeOriginal: 'Displays'}),
    painel('gnome-keyboard-panel.desktop', 'Teclado', 'gnome-control-center keyboard', {nomeOriginal: 'Keyboard'}),
    painel('gnome-mouse-panel.desktop', 'Mouse e touchpad', 'gnome-control-center mouse', {nomeOriginal: 'Mouse & Touchpad'}),
    painel('gnome-printers-panel.desktop', 'Impressoras', 'gnome-control-center printers', {nomeOriginal: 'Printers'}),
    painel('gnome-power-panel.desktop', 'Energia', 'gnome-control-center power', {nomeOriginal: 'Power'}),
    painel('gnome-datetime-panel.desktop', 'Data e hora', 'gnome-control-center system datetime', {nomeOriginal: 'Date & Time'}),
    painel('gnome-background-panel.desktop', 'Aparência', 'gnome-control-center background', {nomeOriginal: 'Appearance'}),
    acao('com.google.Chrome.desktop', 'new-window', 'Nova janela', 'Google Chrome'),
    acao('com.google.Chrome.desktop', 'new-private-window', 'Nova janela anônima', 'Google Chrome'),
    acao('brave-browser.desktop', 'new-private-window', 'New Incognito Window', 'Brave Web Browser'),
    acao('org.gnome.Nautilus.desktop', 'new-window', 'New Window', 'Arquivos'),
    acao('libreoffice-calc.desktop', 'NewDocument', 'Nova planilha', 'LibreOffice Calc'),
    acao('steam.desktop', 'Store', 'Loja', 'Steam'),
    acao('steam.desktop', 'Settings', 'Configurações', 'Steam'),
];

// ---- Termos da consulta -----------------------------------------------------------------------------------------------
{
    const t = B.buscaTermos('  Editor DE Texto ');
    assert.deepEqual(t.termos, ['editor', 'texto'], 'a ligação "de" sai dos termos');
    assert.equal(t.frase, 'editor de texto', 'mas a frase digitada guarda a ligação');
    assert.deepEqual(B.buscaTermos('abrir chrome').moles, [true, false], '"abrir" é uma palavra de pedido');
    assert.deepEqual(B.buscaTermos('abrir').moles, [false], 'sozinha, a palavra de pedido vale como qualquer outra');
    assert.deepEqual(B.buscaTermos('configurações do wifi').termos, ['configuracoes', 'wifi']);
    assert.deepEqual(B.buscaTermos('wi-fi').termos, ['wifi'], '"-" some dentro da palavra');
    assert.deepEqual(B.buscaTermos('c++').termos, ['c++'], '"+" e "#" ficam (c++, c#)');
    assert.deepEqual(B.buscaTermos('de').termos, ['de'], 'só ligações: usa as ligações mesmo assim');
    for (const vazio of ['', '   ', '(((', '😀', '...', undefined, null])
        assert.deepEqual(B.buscaTermos(vazio).termos, [], `sem termos: ${JSON.stringify(vazio)}`);
    assert.equal(B.buscaTermos('a b c d e f g h i j k l').termos.length, 8, 'no máximo 8 termos');
}

// ---- Níveis de combinação ---------------------------------------------------------------------------------------------
{
    const nivel = (q, texto, opcoes = {}) => B.buscaNivel(q, B.buscaCampo(texto, 1, true, opcoes.nome ?? true));
    assert.equal(nivel('chrome', 'Chrome'), 100, 'igual');
    assert.equal(nivel('chr', 'Chrome'), 97, 'começo do texto (menos letras sobrando, mais pontos)');
    assert.equal(nivel('chrome', 'Google Chrome'), 80, 'começo da segunda palavra');
    assert.equal(nivel('chrome', 'Aplicativo Para Google Chrome'), 74, 'quanto mais para o fim, menos pontos');
    assert.equal(nivel('gch', 'Google Chrome'), 70, 'iniciais');
    assert.equal(nivel('vsc', 'Visual Studio Code'), 70);
    assert.equal(nivel('bd', 'Banco de Dados'), 70, 'a ligação "de" pode ser pulada');
    assert.equal(nivel('rome', 'Chrome'), 60, 'no meio do texto');
    assert.equal(nivel('crom', 'Chrome'), 45, 'um erro de digitação');
    assert.equal(nivel('crom', 'Chrome', {nome: false}), 0, 'erro de digitação só vale em nome');
    assert.equal(nivel('gch', 'Google Chrome', {nome: false}), 0, 'iniciais só valem em nome');
    assert.equal(nivel('wifi', 'Wi-Fi'), 100, 'sem o hífen');
    assert.equal(nivel('e', 'Calculadora'), 0, 'uma letra só vale como começo');
    assert.equal(nivel('c', 'Calculadora'), 90, 'começo do texto: 100 menos as letras que sobram (no máximo 20)');
    assert.equal(nivel('zz', 'Chrome'), 0);
    // Letra solta em todas as palavras, menos na última: é o que separa iniciais de coincidência.
    assert.equal(B.buscaEncadeado('code', ['controle', 'de', 'volume']), false, '"code" não é "Controle de volume"');
    assert.equal(B.buscaEncadeado('gi', ['gravar', 'um', 'arquivo', 'de', 'imagem']), false, 'não pula palavra que não é ligação');
    assert.equal(B.buscaEncadeado('dc', ['nova', 'sessao', 'do', 'claude', 'code']), false, 'ligação nunca é inicial');
    assert.equal(B.buscaEncadeado('gc', ['google', 'chrome']), true);
    assert.equal(B.buscaDistancia('abc', 'acb', 1), 1, 'letras vizinhas trocadas = 1 erro');
    assert.equal(B.buscaDistancia('abcdef', 'xyz', 1), 2, 'desiste ao passar do limite');
    assert.equal(B.buscaDistancia('chrome', 'chrome', 1), 0);
}

// ---- Nome de arquivo e de pasta ---------------------------------------------------------------------------------------
{
    const nota = B.buscaNotaDeNome;
    assert.equal(nota('clippit', 'Clippit'), 100, 'igual, sem ligar para maiúscula');
    assert.equal(nota('clip', 'Clippit'), 90, 'começo do nome');
    assert.equal(nota('relatorio', 'Relatório de vendas.pdf'), 90, 'sem acento');
    assert.equal(nota('RELATÓRIO', 'relatorio final.pdf'), 90, 'com acento e maiúscula');
    assert.equal(nota('vendas', 'Relatório de vendas.pdf'), 80, 'começo de uma palavra do nome');
    assert.equal(nota('latorio', 'Relatório de vendas.pdf'), 60, 'no meio do nome');
    assert.equal(nota('relatorio vendas', 'Relatório de vendas.pdf'), 80, 'várias palavras, em qualquer lugar do nome');
    assert.equal(nota('vendas relatorio', 'Relatório de vendas.pdf'), 80, '...e em qualquer ordem');
    assert.equal(nota('relatorio compras', 'Relatório de vendas.pdf'), 0, 'uma palavra que não aparece derruba');
    assert.equal(nota('zzzz', 'Clippit'), 0);
    assert.equal(nota('', 'Clippit'), 0);
    assert.equal(nota('.env', '.env.local'), 90, 'ponto vale');
    for (const esquisito of ['(((', '.*', '😀', 'a'.repeat(3000)])
        assert.equal(typeof nota(esquisito, 'Clippit'), 'number', `não lança com ${JSON.stringify(esquisito.slice(0, 10))}`);
}

// ---- O que a pessoa digita acha o que ela quer ------------------------------------------------------------------------
{
    // Os nomes estão em português, mas quem digita em inglês também acha (e vice-versa)
    for (const q of ['files', 'arquivos', 'nautilus', 'gerenciador de arquivos', 'explorer', 'file manager'])
        assert.equal(primeiro(corpus, q), 'org.gnome.Nautilus.desktop', `"${q}" abre o gerenciador de arquivos`);
    for (const q of ['calculadora', 'calculator', 'calc', 'contas'])
        assert.equal(primeiro(corpus, q), 'org.gnome.Calculator.desktop', `"${q}" abre a calculadora`);
    for (const q of ['text editor', 'editor de texto', 'bloco de notas', 'notepad'])
        assert.equal(primeiro(corpus, q), 'org.gnome.TextEditor.desktop', `"${q}" abre o editor de texto`);
    assert.equal(primeiro(corpus, 'monitor do sistema'), 'org.gnome.SystemMonitor.desktop');
    for (const q of ['gerenciador de tarefas', 'task manager', 'processos'])
        assert.equal(primeiro(corpus, q), 'org.gnome.SystemMonitor.desktop', `"${q}" abre o monitor do sistema`);
    assert.equal(primeiro(corpus, 'clima'), 'org.gnome.Weather.desktop');
    assert.equal(primeiro(corpus, 'weather'), 'org.gnome.Weather.desktop');
    assert.equal(primeiro(corpus, 'relogio'), 'org.gnome.clocks.desktop');
    assert.equal(primeiro(corpus, 'alarme'), 'org.gnome.clocks.desktop');
    assert.equal(primeiro(corpus, 'camera'), 'org.gnome.Snapshot.desktop', 'sem acento');
    assert.equal(primeiro(corpus, 'CÂMERA'), 'org.gnome.Snapshot.desktop', 'com acento e maiúscula');
    assert.equal(primeiro(corpus, 'calendario'), 'org.gnome.Calendar.desktop');
    assert.equal(primeiro(corpus, 'planilha'), 'libreoffice-calc.desktop', 'pela categoria do .desktop');
    assert.equal(primeiro(corpus, 'musica'), 'org.gnome.Rhythmbox3.desktop');
    assert.equal(primeiro(corpus, 'zip'), 'org.gnome.FileRoller.desktop');
    // O mesmo texto vindo de dois lugares (palavra-chave "zip" e dicionário) fica com o maior peso, não com o primeiro
    assert.ok(busca(corpus, 'zip')[0].score >= 85, 'o "zip" do dicionário não pode ser engolido pelo da palavra-chave');
    assert.ok(!titulos(busca(corpus, 'zip'), 1).includes('org.gnome.DejaDup.desktop'), 'programa de backup não é de zip');
    assert.equal(primeiro(corpus, 'pdf'), 'org.gnome.Evince.desktop');
    const loja = titulos(busca(corpus, 'loja'), 3);
    assert.ok(loja.includes('steam.desktop#Store') && loja.includes('org.gnome.Software.desktop'), '"loja" acha a ação da Steam e a loja de aplicativos');

    // O tipo do app (navegador, jogo, terminal) vale como nome: o "Ícone do navegador" não passa na frente dos navegadores
    for (const q of ['navegador', 'browser'])
        assert.ok(['com.google.Chrome.desktop', 'brave-browser.desktop'].includes(primeiro(corpus, q)), `"${q}" abre um navegador de verdade`);
    assert.ok(titulos(busca(corpus, 'internet'), 3).includes('com.google.Chrome.desktop'));
    assert.deepEqual(titulos(busca(corpus, 'jogo'), 2).sort(), ['factorio.desktop', 'steam.desktop'].sort(), '"jogo" acha os jogos');
    assert.ok(titulos(busca(corpus, 'terminal'), 2).includes('com.alacritty.Alacritty.desktop'), 'outro terminal, pelo nome genérico');
    assert.ok(titulos(busca(corpus, 'console'), 3).includes('org.gnome.Terminal.desktop'));
    assert.ok(titulos(busca(corpus, 'banco de dados'), 3).includes('dbeaver-ce.desktop'));

    // O dicionário e a categoria do .desktop valem quase como um nome genérico: passam à frente de uma palavra solta no
    // fim de outro nome ou de uma menção na descrição
    const decoys = [
        app('decoy-1.desktop', 'Visualizador de processos'),
        app('decoy-2.desktop', 'Meu aplicativo', {descricao: 'um jogo de mesa'}),
        app('decoy-3.desktop', 'Aplicativo para notas e pastas coloridas'),
    ];
    assert.equal(primeiro([...decoys, ...corpus], 'processos'), 'org.gnome.SystemMonitor.desktop', 'sinônimo do dicionário > palavra no fim de outro nome');
    const jogos = titulos(busca([...decoys, ...corpus], 'jogo'), 3);
    assert.ok(!jogos.includes('decoy-2.desktop') && jogos.includes('steam.desktop'), 'categoria Game > "jogo" na descrição de outro app');
    assert.equal(primeiro([...decoys, ...corpus], 'pastas'), 'org.gnome.Nautilus.desktop', 'categoria FileManager > palavra no fim de outro nome');

    // Só o app certo ganha a equivalência (o jogo "Software Inc." não vira loja de aplicativos)
    assert.equal(primeiro(corpus, 'loja de aplicativos'), 'org.gnome.Software.desktop');
    assert.ok(!titulos(busca(corpus, 'instalar'), 10).includes('Software Inc..desktop'));

    // Iniciais, erro de digitação, nome do executável
    assert.equal(primeiro(corpus, 'gch'), 'com.google.Chrome.desktop');
    assert.equal(primeiro(corpus, 'vsc'), 'code.desktop');
    assert.equal(primeiro(corpus, 'vscode'), 'code.desktop', 'apelido do dicionário');
    assert.equal(primeiro(corpus, 'crom'), 'com.google.Chrome.desktop');
    assert.equal(primeiro(corpus, 'chrome'), 'com.google.Chrome.desktop');
    assert.equal(primeiro(corpus, 'gnome-calculator'), 'org.gnome.Calculator.desktop', 'pelo executável');
    assert.equal(primeiro(corpus, 'discord'), 'discord.desktop');

    // Painéis de Configurações
    for (const q of ['wifi', 'wi-fi', 'wireless', 'rede sem fio'])
        assert.equal(primeiro(corpus, q), 'gnome-wifi-panel.desktop', `"${q}" abre o painel do Wi-Fi`);
    assert.equal(primeiro(corpus, 'bluetooth'), 'gnome-bluetooth-panel.desktop');
    assert.equal(busca(corpus, 'wi fi')[0].score, 100, '"wi fi" é o painel "Wi-Fi" inteiro, não duas palavras soltas');
    assert.equal(primeiro(corpus, 'blue tooth'), 'gnome-bluetooth-panel.desktop');
    for (const q of ['som', 'sound', 'volume', 'microfone'])
        assert.ok(titulos(busca(corpus, q), 2).includes('gnome-sound-panel.desktop'), `"${q}" acha o painel de som`);
    assert.equal(primeiro(corpus, 'teclado'), 'gnome-keyboard-panel.desktop');
    assert.equal(primeiro(corpus, 'impressora'), 'gnome-printers-panel.desktop');
    assert.equal(primeiro(corpus, 'bateria'), 'gnome-power-panel.desktop');
    assert.equal(primeiro(corpus, 'fuso horario'), 'gnome-datetime-panel.desktop');
    assert.equal(primeiro(corpus, 'papel de parede'), 'gnome-background-panel.desktop');
    assert.equal(primeiro(corpus, 'modo escuro'), 'gnome-background-panel.desktop');
    assert.equal(primeiro(corpus, 'resolucao'), 'gnome-display-panel.desktop');
    assert.equal(busca(corpus, 'touchpad')[0].entrada.painel, 'mouse');
    assert.equal(primeiro(corpus, 'configuracoes do wifi'), 'gnome-wifi-panel.desktop', '"configurações" é palavra de pedido');
    assert.equal(primeiro(corpus, 'ajustes de som'), 'gnome-sound-panel.desktop');
    assert.equal(primeiro(corpus, 'settings wifi'), 'gnome-wifi-panel.desktop');
    assert.equal(primeiro(corpus, 'configuracoes'), 'org.gnome.Settings.desktop', 'sozinha, é o app de Configurações');
    assert.equal(primeiro(corpus, 'abrir chrome'), 'com.google.Chrome.desktop', '"abrir" não atrapalha');
    assert.equal(primeiro(corpus, 'open calculator'), 'org.gnome.Calculator.desktop');
}

// ---- Ações dos apps ---------------------------------------------------------------------------------------------------
{
    const so = (q, tipo) => busca(corpus, q).filter(r => r.entrada.tipo === tipo);
    const nova = so('nova janela', 'acao').map(r => r.entrada.id + '#' + r.entrada.acao);
    assert.ok(nova.includes('com.google.Chrome.desktop#new-window') && nova.includes('org.gnome.Nautilus.desktop#new-window'),
        '"nova janela" acha a ação de qualquer app, em português ou inglês');
    for (const q of ['incognito', 'privada', 'janela anonima', 'private window', 'new incognito window']) {
        const ids = so(q, 'acao').map(r => r.entrada.id + '#' + r.entrada.acao);
        assert.ok(ids.includes('com.google.Chrome.desktop#new-private-window') && ids.includes('brave-browser.desktop#new-private-window'),
            `"${q}" acha a janela anônima dos dois navegadores`);
    }
    assert.equal(titulos(busca(corpus, 'chrome incognito'), 1)[0], 'com.google.Chrome.desktop#new-private-window', 'app + ação, em qualquer ordem');
    assert.equal(titulos(busca(corpus, 'incognito chrome'), 1)[0], 'com.google.Chrome.desktop#new-private-window');
    assert.equal(titulos(busca(corpus, 'steam loja'), 1)[0], 'steam.desktop#Store');
    assert.equal(busca(corpus, 'steam loja')[0].entrada.nome, 'Loja', 'a ação guarda o próprio nome (é o título na lista)');
    assert.equal(titulos(busca(corpus, 'nova planilha'), 1)[0], 'libreoffice-calc.desktop#NewDocument');
    assert.equal(titulos(busca(corpus, 'new spreadsheet'), 1)[0], 'libreoffice-calc.desktop#NewDocument');
    // Só o nome do app não traz as ações dele: elas aparecem quando a consulta fala da ação
    for (const q of ['chrome', 'google chrome', 'steam', 'libreoffice calc', 'arquivos'])
        assert.deepEqual(so(q, 'acao'), [], `"${q}" não lista as ações do app`);
    // E a ação do app não é achada pelo nome do app sozinha nem com uma palavra que não casa com nada dela
    assert.deepEqual(so('chrome zzzz', 'acao'), []);
}

// ---- Ordem e pesos ----------------------------------------------------------------------------------------------------
{
    const mini = [
        app('a.desktop', 'Gerador de senhas'),
        app('b.desktop', 'Senhas e chaves'),
        app('c.desktop', 'Cofre', {palavras: ['senhas']}),
        app('d.desktop', 'Outro', {descricao: 'Guarda senhas'}),
        app('e.desktop', 'Anotações', {categorias: 'Office;'}),
    ];
    assert.deepEqual(titulos(busca(mini, 'senhas'), 4), ['b.desktop', 'a.desktop', 'c.desktop', 'd.desktop'],
        'começo do nome > palavra no meio do nome > palavra-chave > descrição');
    const pesos = [
        app('x.desktop', 'Chrome Remote Desktop'),
        app('y.desktop', 'Navegador', {descricao: 'Abre o chrome'}),
    ];
    assert.equal(primeiro(pesos, 'chrome'), 'x.desktop', 'o nome vale mais que a descrição');
    // Uma letra: só o começo do nome (senão "e" traria tudo que tem um "e")
    for (const r of busca(corpus, 'e'))
        assert.ok(r.entrada.campos.some(c => c.w.some(p => p.startsWith('e'))), `"e" só traz quem tem palavra começando com e: ${r.entrada.id}`);
    for (const q of ['zzzz', 'qwertyuiop', 'xkcd', '999'])
        assert.deepEqual(busca(corpus, q), [], `nada para "${q}"`);
    // Várias palavras: todas precisam casar (uma palavra que não casa derruba o resultado)...
    assert.deepEqual(busca(corpus, 'chrome banana'), []);
    // ...e fraco demais não é resposta
    assert.ok(!titulos(busca(corpus, 'wi fi'), 10).includes('com.google.Chrome.desktop'));
}

// ---- Robustez ---------------------------------------------------------------------------------------------------------
{
    const feios = [
        B.buscaEntrada({tipo: 'app'}),
        B.buscaEntrada({tipo: 'app', nome: null, palavras: [null, undefined, 42, '', '   '], categorias: null, executavel: undefined}),
        B.buscaEntrada({tipo: 'acao', nome: ''}),
        B.buscaEntrada({tipo: 'config', nome: 'X', painel: 'inexistente'}),
        B.buscaEntrada({tipo: 'app', id: 7, nome: 'a'.repeat(5000)}),
    ];
    assert.equal(feios[0].campos.length, 0, 'sem textos, sem campos');
    for (const q of ['', '   ', '.*', '[a-z', '(((', '\\', '^$', 'a|b', '${x}', '\n', '😀😀', 'a'.repeat(5000), 'ç'.repeat(300), 'wi fi wi fi wi fi wi fi wi fi'])
        for (const lista of [feios, corpus])
            assert.ok(Array.isArray(B.buscaConsultar(lista, q)), `não lança com ${JSON.stringify(q.slice(0, 20))}`);
    // Caracteres de regex na consulta são só caracteres
    assert.deepEqual(busca(corpus, '.*'), []);
    assert.deepEqual(busca(corpus, '(chrome'), busca(corpus, 'chrome'), 'pontuação nas pontas não atrapalha');
    assert.equal(B.buscaPainelDe('gnome-control-center wifi'), 'wifi');
    assert.equal(B.buscaPainelDe('gnome-control-center system datetime'), 'datetime', 'o painel "system datetime" é o "datetime"');
    assert.equal(B.buscaPainelDe('gnome-control-center system'), 'system');
    assert.equal(B.buscaPainelDe('gnome-control-center --verbose sound %U'), 'sound');
    assert.equal(B.buscaPainelDe('gnome-control-center'), '');
    assert.equal(B.buscaPainelDe(undefined), '');
}

// ---- Velocidade: a tecla não pode pesar (instalação com muitos apps) ------------------------------------------------
{
    const muitos = [];
    for (let i = 0; i < 20; i++)
        for (const e of corpus)
            muitos.push(e);
    const consultas = ['c', 'ch', 'chr', 'chro', 'chrom', 'chrome', 'wifi', 'nova janela', 'editor de texto', 'zzzzzz', 'gch', 'configuracoes do wifi'];
    const t0 = performance.now();
    for (let n = 0; n < 10; n++)
        for (const q of consultas)
            B.buscaConsultar(muitos, q);
    const porConsulta = (performance.now() - t0) / (10 * consultas.length);
    assert.ok(porConsulta < 120, `${porConsulta.toFixed(1)} ms por consulta com ${muitos.length} entradas (esperado bem menos que 120)`);
}

// ---- As tabelas -------------------------------------------------------------------------------------------------------
{
    const norm = s => s.normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase();
    for (const [nome, tabela] of [['BUSCA_GRUPOS', B.BUSCA_GRUPOS], ['BUSCA_GRUPOS_ACOES', B.BUSCA_GRUPOS_ACOES]]) {
        const vistos = new Set();
        for (const [gatilhos, tambem] of tabela) {
            assert.ok(gatilhos.length && tambem.length, `${nome}: grupo sem gatilho ou sem palavras`);
            for (const g of [...gatilhos, ...tambem])
                assert.ok(typeof g === 'string' && g.trim() === g && g, `${nome}: texto inválido ${JSON.stringify(g)}`);
            const doGrupo = new Set(gatilhos.map(norm)); // "camera" e "câmera" no mesmo grupo são um gatilho só
            for (const g of doGrupo) {
                assert.ok(!vistos.has(g), `${nome}: o gatilho "${g}" aparece em dois grupos`);
                vistos.add(g);
            }
        }
    }
    for (const chave of [...Object.keys(B.BUSCA_CATEGORIAS), ...Object.keys(B.BUSCA_PAINEIS)])
        assert.equal(chave, chave.toLowerCase(), `a chave "${chave}" precisa estar em minúsculas`);
    // Todo painel das Configurações do GNOME 46 tem apelidos (se um sumir daqui, quem digita "wifi" para de achar)
    for (const p of ['about', 'applications', 'background', 'bluetooth', 'color', 'datetime', 'display', 'keyboard', 'mouse', 'multitasking',
        'network', 'notifications', 'online-accounts', 'power', 'printers', 'privacy', 'region', 'search', 'sharing', 'sound', 'system',
        'universal-access', 'users', 'wacom', 'wifi', 'wwan'])
        assert.ok(B.BUSCA_PAINEIS[p]?.length, `painel ${p} sem apelidos`);
}

console.log('test-busca: ok');
