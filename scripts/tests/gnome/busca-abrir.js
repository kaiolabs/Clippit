// Avaliado dentro do GNOME Shell. Abre de verdade, pelo item da lista, um app, um painel de Configurações escondido e uma ação
// de app. Cada um é um .desktop de mentira que só cria um arquivo (zzbusca-app, zzbusca-painel, zzbusca-acao) na pasta de
// execução: a fumaça confere que os arquivos apareceram.
(() => {
    const falha = msg => `FALHA:${msg}`;
    const ext = Main.extensionManager.lookup('clippit-corretor@clippit');
    const L = ext?.stateObj?._instance?._lancador;
    if (!L)
        return falha('lancador');
    L._selfTesting = true;
    try {
        L.open('root');
        const pega = (q, id) => L._itemsDoIndice(q).find(i => i.id === id);
        const quer = [
            [pega('zzfiles', 'app:zzbusca-arquivos.desktop'), 'app'],
            [pega('zzpainel', 'cfg:gnome-zzbusca-panel.desktop'), 'painel'],
            [pega('nova janela zz', 'acao:zzbusca-arquivos.desktop:nova-janela'), 'acao'],
        ];
        for (const [item, nome] of quer) {
            if (!item)
                return falha(`item ${nome} não está na lista`);
            item.run();
        }
        L._close();
        return 'OK';
    } catch (e) {
        return falha(`${e.message}`);
    } finally {
        L._selfTesting = false;
    }
})()
