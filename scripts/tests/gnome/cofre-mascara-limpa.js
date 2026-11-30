// Com o campo mascarado (pedindo a senha), sair do cofre para outra tela tira a máscara e o que foi digitado.
(() => {
    const ext = Main.extensionManager.lookup('clippit-corretor@clippit');
    const L = ext?.stateObj?._instance?._lancador;
    const ct = L?._entry?.clutter_text;
    if (!ct)
        return 'FALHA:entry';
    if (L._view !== 'cofre')
        return 'FALHA:fora-do-cofre';
    if (!ct.password_char)
        return 'FALHA:sem-mascara-antes';
    L._entry.text = 'MARCA-NAO-LEMBRAR';
    L._enterView('root');
    if (ct.password_char)
        return 'FALHA:mascara-ficou';
    if (L._entry.text !== '')
        return 'FALHA:texto-ficou';
    if (L._cofreTmp && Object.keys(L._cofreTmp).length)
        return 'FALHA:senha-ficou-na-memoria';
    return 'OK';

})()
