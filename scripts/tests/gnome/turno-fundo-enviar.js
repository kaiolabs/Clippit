// Avaliado dentro do GNOME Shell (org.gnome.Shell.Eval). __PERGUNTA__ é trocado pelo gnome-headless.sh.
// Manda uma pergunta no chat e FECHA o lançador com a IA ainda trabalhando: o turno tem que seguir em
// segundo plano, salvar a conversa e avisar, sem mexer em widgets que já foram destruídos.
(() => {
    const ext = Main.extensionManager.lookup('clippit-corretor@clippit');
    const L = ext?.stateObj?._instance?._lancador;
    if (!L)
        return 'FALHA:lancador';
    L.open('ia');
    if (!L._panel || L._view !== 'ia')
        return 'FALHA:view-ia';
    L._send('__PERGUNTA__');
    L._close();
    return L._panel ? 'FALHA:nao-fechou' : 'OK';
})()
