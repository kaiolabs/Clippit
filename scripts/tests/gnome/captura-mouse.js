// Avaliado dentro do GNOME Shell. Faz o mouse virtual seguir os PASSOS por cima da captura de tela aberta, como a mão
// de uma pessoa: cada passo é ["m", x, y] (move), ["d"] (aperta o botão esquerdo), ["u"] (solta) ou ["r"] (aperta e solta
// o direito). Um passo por turno do laço principal, porque o Shell só sabe qual janela recebe o clique depois de o
// ponteiro ter parado um instante.
//
// O primeiro movimento absoluto de um dispositivo virtual novo pode chegar com um eixo zerado (visto nos canários do GNOME
// 49/50), então o teste aquece o dispositivo e repete o primeiro destino até o Shell achar o ponteiro nele.
//
// O fim aparece em globalThis._clippitCapturaMouse ("ok" ou "falha:...") e no shell.log ("captura-diag: ...").
(() => {
    const {Clutter} = imports.gi;
    const PASSOS = __PASSOS__;
    globalThis._clippitCapturaMouse = 'andando';
    const mouse = Clutter.get_default_backend().get_default_seat()
        .create_virtual_device(Clutter.InputDeviceType.POINTER_DEVICE);
    const agora = () => GLib.get_monotonic_time();
    const ponteiro = () => global.get_pointer().slice(0, 2);
    const primeiro = PASSOS.find(p => p[0] === 'm');
    if (!primeiro)
        return 'FALHA:sem-movimento';
    let i = -1;
    let aquecimento = 0;
    let repeticoes = 0;
    GLib.timeout_add(GLib.PRIORITY_DEFAULT, 150, () => {
        if (aquecimento === 0) {
            aquecimento = 1;
            mouse.notify_absolute_motion(agora(), 50, 50);
            return GLib.SOURCE_CONTINUE;
        }
        if (aquecimento === 1) {
            aquecimento = 2;
            mouse.notify_absolute_motion(agora(), primeiro[1], primeiro[2]);
            return GLib.SOURCE_CONTINUE;
        }
        if (aquecimento === 2) {
            const [px, py] = ponteiro();
            if ((px !== primeiro[1] || py !== primeiro[2]) && repeticoes < 5) {
                repeticoes += 1;
                console.log(`captura-diag: ponteiro em ${px},${py}, não em ${primeiro[1]},${primeiro[2]}; repetindo (${repeticoes})`);
                mouse.notify_absolute_motion(agora(), primeiro[1], primeiro[2]);
                return GLib.SOURCE_CONTINUE;
            }
            aquecimento = 3;
        }
        i += 1;
        if (i >= PASSOS.length) {
            console.log(`captura-diag: fim, ponteiro em ${ponteiro().join(',')}`);
            globalThis._clippitCapturaMouse = 'ok';
            return GLib.SOURCE_REMOVE;
        }
        const [acao, x, y] = PASSOS[i];
        if (acao === 'm') {
            mouse.notify_absolute_motion(agora(), x, y);
        } else if (acao === 'd') {
            mouse.notify_button(agora(), Clutter.BUTTON_PRIMARY, Clutter.ButtonState.PRESSED);
        } else if (acao === 'u') {
            mouse.notify_button(agora(), Clutter.BUTTON_PRIMARY, Clutter.ButtonState.RELEASED);
        } else if (acao === 'r') {
            mouse.notify_button(agora(), Clutter.BUTTON_SECONDARY, Clutter.ButtonState.PRESSED);
            mouse.notify_button(agora(), Clutter.BUTTON_SECONDARY, Clutter.ButtonState.RELEASED);
        } else {
            console.log(`captura-diag: passo desconhecido ${acao}`);
            globalThis._clippitCapturaMouse = `falha:passo:${acao}`;
            return GLib.SOURCE_REMOVE;
        }
        return GLib.SOURCE_CONTINUE;
    });
    return 'OK';
})()
