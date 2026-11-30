// Digita um texto (__TEXTO__) na tela inicial do lançador, onde a busca de histórico e de arquivos roda.
(() => {
    const ext = Main.extensionManager.lookup('clippit-corretor@clippit');
    const L = ext?.stateObj?._instance?._lancador;
    if (!L)
        return 'FALHA:lancador';
    L._selfTesting = true;
    if (!L._panel)
        L.open('root');
    else if (L._view !== 'root')
        L._enterView('root');
    L._entry.text = '__TEXTO__';
    return L._view === 'root' ? 'OK' : 'FALHA:view';

})()
