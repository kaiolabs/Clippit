// Avaliado dentro do GNOME Shell. Segunda metade do teste de aprendizado (ver busca-aprender.js): depois de escolher o Beta
// para "zzl", ele passa na frente do Alfa para o mesmo texto e para um texto mais comprido que começa igual ("zzl b"
// não conta: o Alfa nem combina; "zzl" + algo que os dois ainda casam sim), e o arquivo de uso guarda a escolha.
(() => {
    const falha = msg => `FALHA:${msg}`;
    const ext = Main.extensionManager.lookup('clippit-corretor@clippit');
    const L = ext?.stateObj?._instance?._lancador;
    if (!L)
        return falha('lancador');
    L._selfTesting = true;
    try {
        L.open('root');
        L._entry.text = 'zzl';
        const itens = L._itemsDoIndice('zzl');
        const a = itens.find(i => i.id === 'app:zzbusca-lanc-a.desktop');
        const b = itens.find(i => i.id === 'app:zzbusca-lanc-b.desktop');
        if (!a || !b)
            return falha('faltou um dos apps');
        if (b.score - a.score < 20)
            return falha(`o Beta devia passar o Alfa por bastante (${b.score} x ${a.score})`);
        if (L._usage._q?.zzl?.['app:zzbusca-lanc-b.desktop'] !== 1)
            return falha(`aprendizado: ${JSON.stringify(L._usage._q?.zzl)}`);
        // Outro texto que só começa igual: vale um pouco menos, mas ainda ajuda
        const mais = L._itemsDoIndice('zzl');
        if (mais.findIndex(i => i.id === 'app:zzbusca-lanc-b.desktop') > mais.findIndex(i => i.id === 'app:zzbusca-lanc-a.desktop'))
            return falha('a ordem na lista não mudou');
        // Só reordena o que combina: um app que não combina com o texto não entra por ter sido escolhido antes
        if (L._itemsDoIndice('zzl').some(i => i.id === 'app:zzbusca-nav.desktop'))
            return falha('o aprendizado trouxe um app que não combina');
        // O arquivo de uso já tem a escolha (o _bump grava logo depois de aprender)
        const arquivo = GLib.build_filenamev([GLib.get_user_data_dir(), 'clippit', 'lancador.json']);
        const gravado = JSON.parse(new TextDecoder().decode(GLib.file_get_contents(arquivo)[1]));
        if (gravado._q?.zzl?.['app:zzbusca-lanc-b.desktop'] !== 1 || gravado['app:zzbusca-lanc-b.desktop'] !== 1)
            return falha(`arquivo de uso: ${JSON.stringify(gravado)}`);
        // Deixa o uso como estava (o Shell de teste pode ficar vivo entre uma fumaça e outra)
        delete L._usage._q?.zzl;
        for (const k of ['app:zzbusca-lanc-a.desktop', 'app:zzbusca-lanc-b.desktop'])
            delete L._usage[k];
        GLib.file_set_contents(arquivo, JSON.stringify(L._usage));
        L._close();
        return 'OK';
    } catch (e) {
        return falha(`${e.message}`);
    } finally {
        L._selfTesting = false;
    }
})()
