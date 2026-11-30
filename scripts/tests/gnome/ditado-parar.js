// Avaliado dentro do GNOME Shell. __MODO__ é trocado pelo gnome-headless.sh: "ia" manda a fala para o chat
// (como o atalho Ditar para a IA); "texto" cola no campo em foco. A transcrição vem do clippit-correct falso.
(() => {
    const ext = Main.extensionManager.lookup('clippit-corretor@clippit');
    const D = ext?.stateObj?._instance?._ditadoGlobal;
    if (!D?._rec)
        return 'FALHA:nao-esta-gravando';
    D._onAtalho('__MODO__' === 'ia' ? 'ia' : undefined, 'ditado_global');
    return D._rec ? 'FALHA:continua-gravando' : 'OK';
})()
