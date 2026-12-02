// Avaliado dentro do GNOME Shell. Confere o índice da busca do lançador com os apps de mentira que a fumaça criou
// (zzbusca-*.desktop, gnome-zz*-panel.desktop): que viraram entradas do tipo certo (app, painel de Configurações escondido,
// ação), que a busca os acha pelo nome do idioma, pelo nome original, por palavra-chave, por sinônimo, e que as ações só
// aparecem quando a consulta fala delas. No fim anota no log quanto tempo o índice e a busca levaram.
(() => {
    const falha = msg => `FALHA:${msg}`;
    const ext = Main.extensionManager.lookup('clippit-corretor@clippit');
    const L = ext?.stateObj?._instance?._lancador;
    if (!L)
        return falha('lancador');
    L._selfTesting = true;
    try {
        L.open('root');
        L._indice._entradas = null; // refaz do zero para medir
        const t0 = GLib.get_monotonic_time();
        const entradas = L._indice.entradas();
        const construir = (GLib.get_monotonic_time() - t0) / 1000;
        const nossas = entradas.filter(e => e.id.includes('zzbusca') || e.id.includes('zzwifi'));
        const tipos = id => nossas.filter(e => e.id === id).map(e => e.tipo).sort().join(',');
        const esperado = {
            'zzbusca-arquivos.desktop': 'acao,app',
            'zzbusca-nav.desktop': 'acao,app',
            'zzbusca-lanc-a.desktop': 'app',
            'zzbusca-lanc-b.desktop': 'app',
            'gnome-zzbusca-panel.desktop': 'config',
            'gnome-zzwifi-panel.desktop': 'config',
        };
        for (const [id, tipo] of Object.entries(esperado)) {
            if (tipos(id) !== tipo)
                return falha(`entrada ${id}: tem "${tipos(id)}", queria "${tipo}"`);
        }
        const apps = L._indice.apps().map(a => a.get_id());
        if (!apps.includes('zzbusca-arquivos.desktop') || apps.some(id => id.startsWith('gnome-zz')))
            return falha('a lista de apps tem de ter os apps e não os painéis escondidos');

        const itens = q => L._itemsDoIndice(q);
        const ids = q => itens(q).map(i => i.id);
        const acha = (q, id) => ids(q).includes(id) ? null : falha(`"${q}" não achou ${id} (achou: ${ids(q).slice(0, 6).join(' ')})`);
        const nao = (q, prefixo) => ids(q).some(i => i.startsWith(prefixo)) ? falha(`"${q}" não devia achar ${prefixo}*`) : null;

        const info = L._indice.info('zzbusca-arquivos.desktop');
        const original = info.get_string('Name');
        const traduzido = info.get_name() !== original;
        const checagens = [
            acha(original.toLowerCase(), 'app:zzbusca-arquivos.desktop'),
            acha(info.get_name().toLowerCase(), 'app:zzbusca-arquivos.desktop'),
            acha('zzpasta', 'app:zzbusca-arquivos.desktop'), // palavra-chave do .desktop
            acha('zznav', 'app:zzbusca-nav.desktop'),
            acha('navegador zznav', 'app:zzbusca-nav.desktop'), // categoria WebBrowser
            nao('zzfiles', 'acao:'), // o nome do app sozinho não lista as ações dele
            nao('zznav', 'acao:'),
            acha('nova janela zz', 'acao:zzbusca-arquivos.desktop:nova-janela'), // nome da ação em português...
            acha('new window zz', 'acao:zzbusca-arquivos.desktop:nova-janela'), // ...e em inglês, no idioma que for
            acha('incognito zznav', 'acao:zzbusca-nav.desktop:privada'),
            acha('zzwifi wireless', 'cfg:gnome-zzwifi-panel.desktop'), // painel de Configurações achado por sinônimo
            acha('zzconexao', 'cfg:gnome-zzbusca-panel.desktop'), // palavra-chave de painel
            acha('zzpainel', 'cfg:gnome-zzbusca-panel.desktop'),
        ];
        if (traduzido) // só dá para provar o idioma cruzado quando o Shell está em português
            checagens.push(acha('zzarquivos', 'app:zzbusca-arquivos.desktop'), acha('zzfiles', 'app:zzbusca-arquivos.desktop'));
        const erro = checagens.find(Boolean);
        if (erro)
            return erro;

        const secao = (q, id) => itens(q).find(i => i.id === id)?.section;
        if (secao('zzfiles', 'app:zzbusca-arquivos.desktop') !== 'Apps')
            return falha(`seção do app: ${secao('zzfiles', 'app:zzbusca-arquivos.desktop')}`);
        if (secao('zzpainel', 'cfg:gnome-zzbusca-panel.desktop') !== 'Configurações do sistema')
            return falha('seção do painel');
        if (secao('nova janela zz', 'acao:zzbusca-arquivos.desktop:nova-janela') !== 'Ações dos apps')
            return falha('seção da ação');
        const acao = itens('nova janela zz').find(i => i.id === 'acao:zzbusca-arquivos.desktop:nova-janela');
        if (acao.title !== info.get_action_name('nova-janela') || acao.subtitle !== info.get_name())
            return falha(`título/subtítulo da ação: ${acao.title} / ${acao.subtitle}`);

        // A lista completa da tela (com o resto das fontes) funciona com o índice e é rápida.
        const raiz = L._collect('zzfiles');
        if (!raiz.some(i => i.id === 'app:zzbusca-arquivos.desktop'))
            return falha('_collect não trouxe o app');
        const t1 = GLib.get_monotonic_time();
        for (let i = 0; i < 20; i++) {
            L._collect('zzfiles');
            L._collect('janela');
        }
        const consulta = (GLib.get_monotonic_time() - t1) / 1000 / 40;
        if (consulta > 40)
            return falha(`_collect leva ${consulta.toFixed(1)} ms por tecla`);
        // Sem texto: os mais usados (os do Clippit e, se faltar, os do próprio GNOME) e as sugestões, sem erro.
        if (!Array.isArray(L._collect('')))
            return falha('tela inicial');
        console.log(`busca-fumaca: indice=${construir.toFixed(1)}ms entradas=${entradas.length} por-tecla=${consulta.toFixed(2)}ms traduzido=${traduzido}`);
        L._close();
        return 'OK';
    } catch (e) {
        return falha(`${e.message}`);
    } finally {
        L._selfTesting = false;
    }
})()
