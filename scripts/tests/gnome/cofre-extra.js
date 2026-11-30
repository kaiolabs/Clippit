// Aciona um extra da lista (__ID__: cofre-novo, cofre-travar, …).
(() => {
    const ext = Main.extensionManager.lookup('clippit-corretor@clippit');
    const L = ext?.stateObj?._instance?._lancador;
    if (!L)
        return 'FALHA:lancador';
    const ex = L._cofreExtrasLista().find(x => x.id === '__ID__');
    if (!ex)
        return 'FALHA:extra';
    ex.run();
    return 'OK';

})()