// Avaliado dentro do GNOME Shell. Depois de a fumaça apagar o app de mentira zzbusca-nav.desktop: nem o app nem a ação dele
// aparecem mais na busca, e os outros continuam lá.
(() => {
    const falha = msg => `FALHA:${msg}`;
    const ext = Main.extensionManager.lookup('clippit-corretor@clippit');
    const L = ext?.stateObj?._instance?._lancador;
    if (!L)
        return falha('lancador');
    L._selfTesting = true;
    try {
        L.open('root');
        const ids = q => L._itemsDoIndice(q).map(i => i.id);
        if (ids('zznav').length || ids('incognito zznav').length)
            return falha(`o app apagado ainda aparece: ${ids('zznav')} ${ids('incognito zznav')}`);
        if (L._indice.apps().some(a => a.get_id() === 'zzbusca-nav.desktop'))
            return falha('o app apagado ainda está na lista de apps');
        if (!ids('zzfiles').includes('app:zzbusca-arquivos.desktop'))
            return falha('o app que ficou sumiu junto');
        L._close();
        return 'OK';
    } catch (e) {
        return falha(`${e.message}`);
    } finally {
        L._selfTesting = false;
    }
})()
