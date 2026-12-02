// Avaliado dentro do GNOME Shell. Primeira metade do teste de aprendizado: dois apps com nomes que combinam igual com "zzl"
// (Zzl Alfa e Zzl Beta) empatam; a pessoa digita "zzl" e escolhe o Beta com Enter (o _activate de verdade, que aprende,
// conta o uso, fecha e abre o app). A segunda metade (busca-aprender-depois.js) confere que da próxima vez o Beta vem antes.
(() => {
    const falha = msg => `FALHA:${msg}`;
    const ext = Main.extensionManager.lookup('clippit-corretor@clippit');
    const L = ext?.stateObj?._instance?._lancador;
    if (!L)
        return falha('lancador');
    L._selfTesting = true;
    try {
        // Sobras de uma rodada anterior (o Shell de teste pode ficar vivo entre uma fumaça e outra)
        delete L._usage._q?.zzl;
        for (const k of ['app:zzbusca-lanc-a.desktop', 'app:zzbusca-lanc-b.desktop'])
            delete L._usage[k];
        L.open('root');
        L._entry.text = 'zzl';
        const itens = L._itemsDoIndice('zzl');
        const a = itens.find(i => i.id === 'app:zzbusca-lanc-a.desktop');
        const b = itens.find(i => i.id === 'app:zzbusca-lanc-b.desktop');
        if (!a || !b)
            return falha(`faltou um dos apps (achou: ${itens.map(i => i.id).join(' ')})`);
        if (Math.abs(a.score - b.score) > 0.5)
            return falha(`os dois deviam empatar antes de aprender (${a.score} x ${b.score})`);
        L._activate(b, false);
        if (L._panel)
            return falha('Enter tinha de fechar o lançador');
        return 'OK';
    } catch (e) {
        return falha(`${e.message}`);
    } finally {
        L._selfTesting = false;
    }
})()
