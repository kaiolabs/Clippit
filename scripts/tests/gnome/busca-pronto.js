// Avaliado dentro do GNOME Shell. Responde OK quando o índice da busca do lançador já enxerga (ou, com __SUMIU__ = 1, já não
// enxerga mais) o app de mentira __ID__: o GNOME avisa "installed-changed" quando um .desktop aparece ou some e o índice se refaz.
(() => {
    const ext = Main.extensionManager.lookup('clippit-corretor@clippit');
    const L = ext?.stateObj?._instance?._lancador;
    if (!L)
        return 'FALHA:lancador';
    const tem = L._indice.entradas().some(e => e.id === '__ID__');
    return tem === !__SUMIU__ ? 'OK' : 'AINDA';
})()
