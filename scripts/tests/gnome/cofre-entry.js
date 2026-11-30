// Define o texto do campo de entrada (__TEXTO__).
(() => {
    const ext = Main.extensionManager.lookup('clippit-corretor@clippit');
    const L = ext?.stateObj?._instance?._lancador;
    if (!L?._entry)
        return 'FALHA:entry';
    L._entry.text = '__TEXTO__';
    return 'OK';

})()