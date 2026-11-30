// Chama o mesmo passo que Enter na UI (_cofreConfirmarEntrada).
(() => {
    const ext = Main.extensionManager.lookup('clippit-corretor@clippit');
    const L = ext?.stateObj?._instance?._lancador;
    if (!L)
        return 'FALHA:lancador';
    void L._cofreConfirmarEntrada();
    return 'OK';

})()