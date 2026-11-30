// Lê a área de transferência (resposta em globalThis._clippitCofreClip; cofre-clipboard-check.js confere).
(() => {
    const {St} = imports.gi;
    globalThis._clippitCofreClip = null;
    St.Clipboard.get_default().get_text(St.ClipboardType.CLIPBOARD, (_c, t) => {
        globalThis._clippitCofreClip = t ?? '';
    });
    return 'OK';
})()