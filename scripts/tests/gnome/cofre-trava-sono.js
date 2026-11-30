// No Shell headless, emit('prepare-for-sleep', true) derruba a sessão; exercita o mesmo _travar() do sinal.
(() => {
    const ext = Main.extensionManager.lookup('clippit-corretor@clippit');
    const C = ext?.stateObj?._instance?._cofreAutoTrava;
    if (!C?._travar)
        return 'FALHA:auto';
    void C._travar();
    return 'OK';

})()