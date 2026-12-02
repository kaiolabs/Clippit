// Avaliado dentro do GNOME Shell. Conta as janelas do clippit-captura de verdade (app_id com.clippit.Captura) e diz, de
// cada uma, se está em tela cheia, em que monitor, que retângulo ocupa e se tem o foco do teclado; junto vão os
// monitores (retângulo e escala) e a janela que tem o foco, de qualquer programa. A resposta é um objeto (o Shell a
// devolve em JSON) para o script de bash conferir.
(() => {
    const retangulo = r => ({x: r.x, y: r.y, w: r.width, h: r.height});
    const comFoco = global.display.get_focus_window();
    const janelas = global.get_window_actors()
        .map(ator => ator.meta_window)
        .filter(janela => janela.get_wm_class() === 'com.clippit.Captura')
        .map(janela => ({
            telaCheia: janela.is_fullscreen(),
            monitor: janela.get_monitor(),
            retangulo: retangulo(janela.get_frame_rect()),
            foco: janela === comFoco,
        }));
    const monitores = Main.layoutManager.monitors.map(m => ({
        ...retangulo(m),
        escala: m.geometry_scale,
    }));
    return {
        janelas,
        monitores,
        focoDe: comFoco ? comFoco.get_wm_class() : null,
    };
})()
