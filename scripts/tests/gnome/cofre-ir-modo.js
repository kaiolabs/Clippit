// __MODO__ — ex.: criar1, novo-texto, desbloquear
(() => {
    const ext = Main.extensionManager.lookup('clippit-corretor@clippit');
    const L = ext?.stateObj?._instance?._lancador;
    if (!L)
        return 'FALHA:lancador';
    L._cofreIrModo('__MODO__');
    return 'OK';

})()