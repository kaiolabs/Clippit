// Avaliado dentro do GNOME Shell. Depois de um turno que pediu aprovação com o lançador fechado, o menu da
// barra tem que dizer que há algo esperando por você, e a conversa tem que reabrir com o cartão de aprovação.
(() => {
    const ext = Main.extensionManager.lookup('clippit-corretor@clippit');
    const L = ext?.stateObj?._instance?._lancador;
    if (!L)
        return 'FALHA:lancador';
    const btn = Main.panel.statusArea['clippit-indicador'];
    if (!btn)
        return 'FALHA:indicador';
    btn.menu.open();
    const menuOk = !!btn._precisaItem?.visible && /precisa/.test(btn._precisaItem.label.text);
    btn.menu.close();
    L.open('ia');
    const ultima = (L._chat ?? []).at(-1);
    const cartaoOk = !!ultima?.approve && ultima.approve.titulo === 'Rodar um teste';
    L._close();
    if (!menuOk)
        return 'FALHA:menu-sem-precisa';
    if (!cartaoOk)
        return 'FALHA:sem-cartao-de-aprovacao';
    return 'OK';
})()
