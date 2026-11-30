// Abre ou foca a vista cofre.
(() => {
    const ext = Main.extensionManager.lookup('clippit-corretor@clippit');
    const L = ext?.stateObj?._instance?._lancador;
    if (!L)
        return 'FALHA:lancador';
    L._selfTesting = true;
    if (!L._panel)
        L.open('cofre');
    else if (L._view !== 'cofre')
        L._enterView('cofre');
    else
        void L._loadCofre(true);
    return L._view === 'cofre' ? 'OK' : 'FALHA:view';

})()