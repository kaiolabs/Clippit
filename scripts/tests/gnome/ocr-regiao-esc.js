// Avaliado dentro do GNOME Shell. Abre a sobreposição do OCR e aperta o Esc de verdade (teclado virtual): a camada
// e o modal têm que ser soltos, senão a pessoa fica com a tela escurecida e sem teclado. O resultado é conferido
// depois por ocr-regiao-fechado.js (o evento de teclado só chega quando o Shell volta ao laço principal).
(() => {
    const {Clutter} = imports.gi;
    const ext = Main.extensionManager.lookup('clippit-corretor@clippit');
    const ocr = ext?.stateObj?._instance?._ocrRegiao;
    if (!ocr)
        return 'FALHA:ocr';
    ocr._abrirOverlay();
    if (!ocr._ativo || !ocr._grab || !ocr._raiz)
        return 'FALHA:nao-abriu';
    const teclado = Clutter.get_default_backend().get_default_seat()
        .create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
    teclado.notify_keyval(GLib.get_monotonic_time(), Clutter.KEY_Escape, Clutter.KeyState.PRESSED);
    teclado.notify_keyval(GLib.get_monotonic_time(), Clutter.KEY_Escape, Clutter.KeyState.RELEASED);
    return 'OK';
})()
