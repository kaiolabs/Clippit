// __ACAO__: revelar, colar, copiar, renomear, apagar (no item selecionado).
(() => {
    const ext = Main.extensionManager.lookup('clippit-corretor@clippit');
    const L = ext?.stateObj?._instance?._lancador;
    if (!L)
        return 'FALHA:lancador';
    const it = L._shown?.[L._sel];
    const c = it?.data?.cofre;
    if (!c?.id)
        return 'FALHA:sel';
    const a = '__ACAO__';
    if (a === 'revelar')
        void L._cofreRevelarSelecionado();
    else if (a === 'colar')
        void L._cofreUsarItem(c.id, true);
    else if (a === 'copiar')
        void L._cofreUsarItem(c.id, false);
    else if (a === 'renomear') {
        L._cofreAlvo = c.id;
        L._cofreIrModo('renomear');
    } else if (a === 'apagar') {
        L._cofreAlvo = c.id;
        L._cofreModo = 'apagar-confirm';
        L._refresh();
    } else
        return 'FALHA:acao';
    return 'OK';

})()