// Avaliado dentro do GNOME Shell. Fecha o lançador (se estiver aberto) e confere que ele soltou o teclado.
(() => {
    const ext = Main.extensionManager.lookup('clippit-corretor@clippit');
    const L = ext?.stateObj?._instance?._lancador;
    if (!L)
        return 'FALHA:lancador';
    if (L._panel)
        L._close();
    return L._panel ? 'FALHA:nao-fechou' : 'OK';
})()
