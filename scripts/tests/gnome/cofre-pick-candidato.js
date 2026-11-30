// Escolhe o primeiro candidato a mover do histórico.
(() => {
    const ext = Main.extensionManager.lookup('clippit-corretor@clippit');
    const L = ext?.stateObj?._instance?._lancador;
    if (!L)
        return 'FALHA:lancador';
    const c = L._cofreCandidatos?.[0];
    if (!c)
        return 'FALHA:cand';
    L._cofrePrepararMover(c);
    return 'OK';

})()