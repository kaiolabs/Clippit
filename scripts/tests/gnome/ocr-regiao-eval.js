// Avaliado no Shell headless: OCR por região com retângulo fixo, tesseract falso e PNG apagado.
(() => {
    const fail = msg => `FALHA:${msg}`;
    const ext = Main.extensionManager.lookup('clippit-corretor@clippit');
    const cor = ext?.stateObj?._instance;
    const ocr = cor?._ocrRegiao;
    if (!ocr?._capturarRegiaoFixa)
        return fail('ocr');
    let out = fail('timeout');
    const loop = GLib.MainLoop.new(null, false);
    GLib.timeout_add_seconds(GLib.PRIORITY_DEFAULT, 20, () => {
        loop.quit();
        return GLib.SOURCE_REMOVE;
    });
    ocr._ultimoTextoOcr = '';
    ocr._capturarRegiaoFixa(120, 120, 240, 80).then(() => {
        if (ocr._ultimoTextoOcr !== 'TEXTO OCR TESTE D2')
            out = fail(`texto:${ocr._ultimoTextoOcr}`);
        else {
            const dir = GLib.build_filenamev([GLib.get_user_runtime_dir(), 'clippit-corretor']);
            let png = 0;
            try {
                const g = Gio.File.new_for_path(dir);
                const ch = g.enumerate_children('standard::name', Gio.FileQueryInfoFlags.NONE, null);
                let info;
                while ((info = ch.next_file(null)))
                    if ((info.get_name() ?? '').startsWith('ocr-regiao-'))
                        png += 1;
                ch.close(null);
            } catch (_e) {}
            if (png)
                out = fail(`png-${png}`);
            else if (ocr._ativo || ocr._grab)
                out = fail('modal');
            else
                out = 'OK';
        }
        loop.quit();
    }).catch(e => {
        out = fail(e.message);
        loop.quit();
    });
    loop.run();
    return out;
})()