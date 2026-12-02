// Avaliado dentro do GNOME Shell. Fecha o que segura o teclado do Shell (um grab modal) e atrapalharia testar um programa
// de verdade: a Visão Geral (o Shell de teste nasce com ela aberta) e qualquer menu do painel que a fumaça deixou aberto,
// como o do indicador do Clippit (smoke-eval.js o abre e não fecha). Com um grab ativo o Shell fica com todas as teclas:
// o primeiro Esc só fecha o menu, e o programa com o foco só recebe as teclas seguintes.
(() => {
    if (Main.overview.visible)
        Main.overview.hide();
    for (const item of Object.values(Main.panel.statusArea)) {
        if (item.menu?.isOpen)
            item.menu.close();
    }
    return 'OK';
})()
