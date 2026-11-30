// Confere que o ditado global está ligado à extensão (fumaça leve; o fluxo completo usa pw-record-falso.sh).
(() => {
    const cor = Main.extensionManager.lookup('clippit-corretor@clippit')?.stateObj?._instance;
    const D = cor?._ditadoGlobal;
    return D ? 'OK' : 'FALHA:sem-ditado';
})()