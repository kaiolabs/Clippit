// Avaliado dentro do GNOME Shell. Abre a sobreposição do OCR e arrasta o mouse virtual de (200,200) até (500,350),
// como a pessoa faria: a seleção vira a região, o tesseract falso lê e o texto vai para a área de transferência.
// O resultado aparece no shell.log ("ocr região: N caracteres copiados (LxA+X+Y)").
// Os eventos saem em turnos separados do laço principal: logo depois de criada, a camada ainda não tem posição
// calculada e o Shell não saberia qual ator recebe o clique (com a pessoa de verdade isso nunca acontece).
(() => {
    const {Clutter} = imports.gi;
    const ext = Main.extensionManager.lookup('clippit-corretor@clippit');
    const ocr = ext?.stateObj?._instance?._ocrRegiao;
    if (!ocr)
        return 'FALHA:ocr';
    ocr._ultimoTextoOcr = '';
    ocr._abrirOverlay();
    if (!ocr._ativo || !ocr._grab || !ocr._raiz)
        return 'FALHA:nao-abriu';
    const mouse = Clutter.get_default_backend().get_default_seat()
        .create_virtual_device(Clutter.InputDeviceType.POINTER_DEVICE);
    const agora = () => GLib.get_monotonic_time();
    let passo = 0;
    GLib.timeout_add(GLib.PRIORITY_DEFAULT, 300, () => {
        passo += 1;
        // Primeiro o ponteiro chega ao ponto, só no turno seguinte o botão desce: é o que a mão faz, e no GNOME 49+
        // o clique no mesmo turno do movimento sai com o X do ponto anterior (a região começava em x=0).
        if (passo === 1) {
            mouse.notify_absolute_motion(agora(), 200, 200);
        } else if (passo === 2) {
            mouse.notify_button(agora(), Clutter.BUTTON_PRIMARY, Clutter.ButtonState.PRESSED);
        } else if (passo === 3) {
            mouse.notify_absolute_motion(agora(), 350, 280);
        } else if (passo === 4) {
            mouse.notify_absolute_motion(agora(), 500, 350);
        } else {
            mouse.notify_button(agora(), Clutter.BUTTON_PRIMARY, Clutter.ButtonState.RELEASED);
            return GLib.SOURCE_REMOVE;
        }
        return GLib.SOURCE_CONTINUE;
    });
    return 'OK';
})()
