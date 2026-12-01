// Avaliado dentro do GNOME Shell. Abre o histórico do lançador: o clippit-busca falso devolve muitas coleções.
(() => {
    const ext = Main.extensionManager.lookup('clippit-corretor@clippit');
    const L = ext?.stateObj?._instance?._lancador;
    if (!L)
        return 'FALHA:lancador';
    L._selfTesting = true;
    if (!L._panel)
        L.open('historico');
    else if (L._view !== 'historico')
        L._enterView('historico');
    return L._view === 'historico' && L._colecoesBar ? 'OK' : 'FALHA:view';
})()
