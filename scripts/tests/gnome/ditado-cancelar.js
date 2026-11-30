// Avaliado dentro do GNOME Shell. Esc durante a gravação: nada é transcrito, o áudio some e o Esc é solto.
(() => {
    const ext = Main.extensionManager.lookup('clippit-corretor@clippit');
    const D = ext?.stateObj?._instance?._ditadoGlobal;
    if (!D?._rec)
        return 'FALHA:nao-esta-gravando';
    D._cancelar(false);
    return D._rec ? 'FALHA:continua-gravando' : D._grabs.has('Escape') ? 'FALHA:esc-preso' : 'OK';
})()
