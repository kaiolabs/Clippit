// Fecha o lançador com texto digitado no cofre e reabre: nada do que foi digitado pode voltar.
(() => {
    const ext = Main.extensionManager.lookup('clippit-corretor@clippit');
    const L = ext?.stateObj?._instance?._lancador;
    if (!L?._panel)
        return 'FALHA:lancador-fechado';
    if (L._view !== 'cofre')
        return 'FALHA:fora-do-cofre';
    L._entry.text = 'MARCA-NAO-LEMBRAR';
    L._close();
    if (L._saved)
        return 'FALHA:guardou-o-texto';
    L.open('root');
    const view = L._view;
    const texto = L._entry.text;
    L._close();
    return view === 'root' && texto === '' ? 'OK' : `FALHA:restaurou view=${view} texto=${texto === '' ? 'vazio' : 'presente'}`;

})()
