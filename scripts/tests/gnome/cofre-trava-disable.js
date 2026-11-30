// Desliga CofreAutoTrava (deve travar antes de marcar desligado).
(() => {
    const ext = Main.extensionManager.lookup('clippit-corretor@clippit');
    const C = ext?.stateObj?._instance;
    if (!C?._cofreAutoTrava)
        return 'FALHA:auto';
    void C._cofreAutoTrava.disable();
    return 'OK';

})()