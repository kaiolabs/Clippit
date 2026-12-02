// Avaliado dentro do GNOME Shell, depois de o histórico já ter desenhado as coleções (os chips sob a busca).
// Os chips quebram em linhas dentro da barra, cada um aparece inteiro (com altura de verdade) e nada ali rola de lado.
(() => {
    const ext = Main.extensionManager.lookup('clippit-corretor@clippit');
    const L = ext?.stateObj?._instance?._lancador;
    const barra = L?._colecoesBar;
    if (!barra)
        return 'FALHA:barra';
    // O GJS escreve o tipo assim: "[0x5a97ab948770 StScrollView]". Nem a barra nem nada acima dela até o lançador rola.
    for (let a = barra; a && a !== L._panel; a = a.get_parent()) {
        if (String(a).includes('ScrollView'))
            return 'FALHA:rolagem';
    }
    if (!barra.visible || barra.width < 100 || barra.width > L._panel.width)
        return `FALHA:barra-sem-tamanho-${barra.width}`;
    const linhas = barra.get_children();
    const chips = linhas.flatMap(l => l.get_children());
    if (chips.length < 10)
        return `FALHA:chips-${chips.length}`;
    if (linhas.length < 2)
        return 'FALHA:uma-linha-so';
    for (const l of linhas) {
        if (l.x < 0 || l.x + l.width > barra.width + 1)
            return `FALHA:linha-fora-da-barra-${l.x}+${l.width}>${barra.width}`;
        for (const c of l.get_children()) {
            // Um chip pode existir e ficar com altura 0: aí ele some da tela sem erro nenhum.
            if (c.height < 12 || c.width < 20)
                return `FALHA:chip-sem-tamanho-${c.width}x${c.height}`;
            if (c.x < 0 || c.x + c.width > l.width + 1)
                return `FALHA:chip-fora-da-linha-${c.x}+${c.width}>${l.width}`;
        }
    }
    for (let i = 1; i < linhas.length; i++) {
        if (linhas[i].y < linhas[i - 1].y + linhas[i - 1].height)
            return `FALHA:linhas-sobrepostas-${i}`;
    }
    const ultima = linhas[linhas.length - 1];
    if (barra.height + 1 < ultima.y + ultima.height)
        return `FALHA:barra-cortada-${barra.height}<${ultima.y + ultima.height}`;
    return 'OK';
})()
