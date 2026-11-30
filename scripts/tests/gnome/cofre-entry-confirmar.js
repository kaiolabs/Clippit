// Define o campo e confirma em seguida (__TEXTO__).
(() => {
    const ext = Main.extensionManager.lookup('clippit-corretor@clippit');
    const L = ext?.stateObj?._instance?._lancador;
    if (!L?._entry)
        return 'FALHA:entry';
    L._entry.text = '__TEXTO__';
    void L._cofreConfirmarEntrada();
    return 'OK';

})()