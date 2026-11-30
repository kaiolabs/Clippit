// Estado visível do cofre na UI (para polling no harness).
(() => {
    const ext = Main.extensionManager.lookup('clippit-corretor@clippit');
    const L = ext?.stateObj?._instance?._lancador;
    if (!L)
        return 'FALHA:lancador';
    const m = L._cofreModo ?? 'nil';
    const n = (L._cofreItens ?? []).length;
    const rev = L._cofreRevelText ? 1 : 0;
    const est = L._cofreEstado ?? {};
    const destrav = est.destravado ? 1 : 0;
    const existe = est.existe ? 1 : 0;
    const erro = L._cofreErro ? 1 : 0;
    return `COFRE view=${L._view} modo=${m} itens=${n} rev=${rev} destrav=${destrav} existe=${existe} erro=${erro}`;

})()