// Avaliado dentro do GNOME Shell. Depois de qualquer fim de ditado: sem gravação, sem Esc reservado, sem ocupado.
(() => {
    const ext = Main.extensionManager.lookup('clippit-corretor@clippit');
    const D = ext?.stateObj?._instance?._ditadoGlobal;
    if (!D)
        return 'FALHA:ditado';
    if (D._rec)
        return 'FALHA:gravando';
    if (D._busy)
        return 'FALHA:ocupado';
    if (D._grabs.has('Escape'))
        return 'FALHA:esc-preso';
    return 'OK';
})()
