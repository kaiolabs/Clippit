// Seleciona o primeiro item de cofre na lista visível.
(() => {
    const ext = Main.extensionManager.lookup('clippit-corretor@clippit');
    const L = ext?.stateObj?._instance?._lancador;
    if (!L)
        return 'FALHA:lancador';
    if (L._entry)
        L._entry.text = '';
    L._onQuery();
    const idx = (L._shown ?? []).findIndex(it => it?.data?.cofre?.id);
    if (idx < 0)
        return 'FALHA:sem-item';
    L._sel = idx;
    L._refresh();
    return 'OK';

})()