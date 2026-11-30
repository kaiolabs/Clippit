// Alinha a UI com o cofre travado na CLI (após trava automática).
(() => {
    const ext = Main.extensionManager.lookup('clippit-corretor@clippit');
    const L = ext?.stateObj?._instance?._lancador;
    if (!L)
        return 'FALHA:lancador';
    void (async () => {
        try {
            const est = await L._cofreAtualizarEstado();
            if (!L._panel || L._view !== 'cofre')
                return;
            L._cofreEstado = est;
            if (!est?.destravado)
                L._cofreModo = 'desbloquear';
            L._cofreAplicarEntradaModo();
            L._refresh();
        } catch (_e) {}
    })();
    return 'OK';

})()