// Avaliado dentro do GNOME Shell. Depois de uma leitura: o texto certo, nenhuma imagem sobrando e nenhum modal preso.
// Também pede à área de transferência o que está nela (a resposta chega em seguida; quem confere é
// ocr-regiao-area.js).
(() => {
    const {St} = imports.gi;
    const ext = Main.extensionManager.lookup('clippit-corretor@clippit');
    const ocr = ext?.stateObj?._instance?._ocrRegiao;
    if (!ocr)
        return 'FALHA:ocr';
    if (ocr._ultimoTextoOcr !== 'TEXTO OCR TESTE D2')
        return `FALHA:texto:${ocr._ultimoTextoOcr}`;
    const dir = GLib.build_filenamev([GLib.get_user_runtime_dir(), 'clippit-corretor']);
    let png = 0;
    try {
        const ch = Gio.File.new_for_path(dir).enumerate_children('standard::name', Gio.FileQueryInfoFlags.NONE, null);
        let info;
        while ((info = ch.next_file(null)))
            if ((info.get_name() ?? '').startsWith('ocr-regiao-'))
                png += 1;
        ch.close(null);
    } catch (_e) {}
    if (png)
        return `FALHA:png-sobrando-${png}`;
    if (ocr._ativo || ocr._grab)
        return 'FALHA:modal-preso';
    globalThis._clippitTesteArea = null;
    St.Clipboard.get_default().get_text(St.ClipboardType.CLIPBOARD, (_c, t) => {
        globalThis._clippitTesteArea = t ?? '';
    });
    return 'OK';
})()
