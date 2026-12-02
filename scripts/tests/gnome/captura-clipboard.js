// Avaliado dentro do GNOME Shell. Começa a ler a imagem (image/png) que está na área de transferência; a resposta, em
// base64, aparece em globalThis._clippitCapturaClip ('' se não havia imagem), e captura-clipboard-resultado.js a devolve.
(() => {
    const {St} = imports.gi;
    globalThis._clippitCapturaClip = null;
    St.Clipboard.get_default().get_content(St.ClipboardType.CLIPBOARD, 'image/png', (_c, bytes) => {
        globalThis._clippitCapturaClip = bytes ? GLib.base64_encode(bytes.toArray()) : '';
    });
    return 'OK';
})()
