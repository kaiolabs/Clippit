// Confere fonte-copia.json com segredo:true após colar do cofre.
(() => {
    const p = GLib.build_filenamev([GLib.get_user_runtime_dir(), 'clippit', 'fonte-copia.json']);
    let raw;
    try {
        raw = GLib.file_get_contents(p)[1];
    } catch (_e) {
        return 'FALHA:sem-arquivo';
    }
    const doc = JSON.parse(new TextDecoder().decode(raw));
    return doc.segredo ? 'OK' : 'FALHA:sem-segredo';

})()