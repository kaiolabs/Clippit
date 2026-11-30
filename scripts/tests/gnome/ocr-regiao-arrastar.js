// Avaliado dentro do GNOME Shell. Abre a sobreposição do OCR e arrasta o mouse virtual de (200,200) até (500,350),
// como a pessoa faria: a seleção vira a região, o tesseract falso lê e o texto vai para a área de transferência.
// O resultado aparece no shell.log ("ocr região: N caracteres copiados (LxA+X+Y)").
// Os eventos saem em turnos separados do laço principal: logo depois de criada, a camada ainda não tem posição
// calculada e o Shell não saberia qual ator recebe o clique (com a pessoa de verdade isso nunca acontece).
// As linhas "ocr-diag" do shell.log mostram onde o clique e os movimentos chegaram à camada e onde o Shell achava que
// o ponteiro estava; a fumaça as imprime quando a região sai diferente da esperada (no GNOME 49/50 ela saiu com um
// dos cantos em 0).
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
    const ponteiro = () => global.get_pointer().slice(0, 2).join(',');
    const monitores = Main.layoutManager.monitors.map(m => `${m.x},${m.y} ${m.width}x${m.height}`).join(' | ');
    console.log(`ocr-diag: palco ${global.stage.width}x${global.stage.height}, monitores ${monitores}`);
    // Só para registrar o que chega; o comportamento é o da própria extensão.
    const clique = ocr._press.bind(ocr);
    const movimento = ocr._motion.bind(ocr);
    ocr._press = (ev, layer) => {
        console.log(`ocr-diag: clique chegou em ${ev.get_coords().join(',')} (ponteiro do Shell ${ponteiro()})`);
        return clique(ev, layer);
    };
    ocr._motion = ev => {
        console.log(`ocr-diag: movimento chegou em ${ev.get_coords().join(',')}`);
        return movimento(ev);
    };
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
            console.log(`ocr-diag: ponteiro do Shell antes de clicar ${ponteiro()}`);
            mouse.notify_button(agora(), Clutter.BUTTON_PRIMARY, Clutter.ButtonState.PRESSED);
        } else if (passo === 3) {
            mouse.notify_absolute_motion(agora(), 350, 280);
        } else if (passo === 4) {
            mouse.notify_absolute_motion(agora(), 500, 350);
        } else {
            console.log(`ocr-diag: ponteiro do Shell antes de soltar ${ponteiro()}`);
            mouse.notify_button(agora(), Clutter.BUTTON_PRIMARY, Clutter.ButtonState.RELEASED);
            // Tira o registro: a extensão volta a usar os próprios métodos.
            delete ocr._press;
            delete ocr._motion;
            return GLib.SOURCE_REMOVE;
        }
        return GLib.SOURCE_CONTINUE;
    });
    return 'OK';
})()
