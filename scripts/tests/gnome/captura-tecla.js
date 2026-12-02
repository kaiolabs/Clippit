// Avaliado dentro do GNOME Shell. Aperta e solta uma tecla no teclado virtual: o Shell entrega à janela que está com o
// foco, então isto também prova que a captura recebeu o foco (se não recebeu, a tecla vai para outra janela e nada acontece).
// __TECLA__ é o nome da constante do Clutter (KEY_Escape, KEY_Return, KEY_a...); __MODS__ lista os modificadores
// apertados antes (por exemplo KEY_Control_L), separados por vírgula, ou fica vazio.
(() => {
    const {Clutter} = imports.gi;
    const teclado = Clutter.get_default_backend().get_default_seat()
        .create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
    const agora = () => GLib.get_monotonic_time();
    const tecla = Clutter['__TECLA__'];
    if (tecla === undefined)
        return 'FALHA:tecla-desconhecida';
    const mods = '__MODS__'.split(',').filter(Boolean).map(m => Clutter[m]);
    if (mods.some(m => m === undefined))
        return 'FALHA:modificador-desconhecido';
    GLib.timeout_add(GLib.PRIORITY_DEFAULT, 150, () => {
        for (const m of mods)
            teclado.notify_keyval(agora(), m, Clutter.KeyState.PRESSED);
        teclado.notify_keyval(agora(), tecla, Clutter.KeyState.PRESSED);
        teclado.notify_keyval(agora(), tecla, Clutter.KeyState.RELEASED);
        for (const m of mods.reverse())
            teclado.notify_keyval(agora(), m, Clutter.KeyState.RELEASED);
        return GLib.SOURCE_REMOVE;
    });
    return 'OK';
})()
