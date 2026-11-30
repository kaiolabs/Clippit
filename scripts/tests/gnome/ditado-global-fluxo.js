// Fluxo ditado global com pw-record/clippit-correct falsos na base do teste.
(() => {
    const fail = msg => `FALHA:${msg}`;
    const cor = Main.extensionManager.lookup('clippit-corretor@clippit')?.stateObj?._instance;
    const D = cor?._ditadoGlobal;
    if (!D)
        return fail('sem-ditado');
    D._onAtalho(false, 'ditado_global');
    if (!D._rec)
        return fail('nao-gravou');
    D._onAtalho(false, 'ditado_global');
    return 'OK-PARCIAL';
})()