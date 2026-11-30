// Avaliado dentro do GNOME Shell (org.gnome.Shell.Eval). Uma linha só ao empacotar.
(() => {
    const fail = msg => `FALHA:${msg}`;
    const ext = Main.extensionManager.lookup('clippit-corretor@clippit');
    if (!ext || ext.state !== 1)
        return fail('extensao');
    const cor = ext.stateObj?._instance;
    const L = cor?._lancador;
    if (!L)
        return fail('lancador');
    L._selfTesting = true;
    const views = ['root', 'historico', 'ia', 'conversas', 'atividade', 'cofre', 'emoji', 'docs', 'devtools'];
    try {
        L.open('root');
        if (!L._panel)
            return fail('panel-root');
        for (const v of views) {
            if (v !== 'root')
                L._enterView(v);
            if (!L._panel || L._view !== v)
                return fail(`view-${v}`);
        }
        L._close();
        if (L._panel)
            return fail('panel-nao-fechou');
    } finally {
        L._selfTesting = false;
    }
    const btn = Main.panel.statusArea['clippit-indicador'];
    if (!btn)
        return fail('indicador');
    btn.menu.open();
    const p = GLib.build_filenamev([GLib.get_user_runtime_dir(), 'clippit', 'captura-pausada']);
    btn._pausarPor(null);
    if (!GLib.file_test(p, GLib.FileTest.EXISTS))
        return fail('pausa-arquivo');
    btn._retomarCaptura();
    if (GLib.file_test(p, GLib.FileTest.EXISTS))
        return fail('retoma-arquivo');
    return 'OK';
})()