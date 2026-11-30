// Avaliado dentro do GNOME Shell. Aperta o atalho do ditado global (pw-record falso): tem que começar a gravar,
// acender o indicador e reservar o Esc para cancelar.
(() => {
    const ext = Main.extensionManager.lookup('clippit-corretor@clippit');
    const D = ext?.stateObj?._instance?._ditadoGlobal;
    if (!D)
        return 'FALHA:ditado';
    D._onAtalho(undefined, 'ditado_global');
    if (!D._rec)
        return 'FALHA:nao-gravou';
    if (!D._grabs.has('Escape'))
        return 'FALHA:sem-esc';
    return 'OK';
})()
