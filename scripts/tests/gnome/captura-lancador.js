// Avaliado dentro do GNOME Shell. O estado do lançador do Clippit (aberto ou não, a tela em que está, se segura o
// teclado, a opacidade e o retângulo que ocupa) e quantos grabs modais o Shell tem. Serve para ver o que acontece com
// o lançador (ou com o histórico) quando a captura de tela abre por cima dele. A resposta é um objeto (o Shell a
// devolve em JSON).
(() => {
    const ext = Main.extensionManager.lookup('clippit-corretor@clippit');
    const lancador = ext?.stateObj?._instance?._lancador;
    if (!lancador)
        return {falha: 'lancador'};
    const painel = lancador._panel;
    const [x, y] = painel ? painel.get_transformed_position() : [0, 0];
    const [w, h] = painel ? painel.get_transformed_size() : [0, 0];
    return {
        aberto: Boolean(painel),
        tela: lancador._view ?? null,
        segura: Boolean(lancador._grab),
        opacidade: painel ? painel.opacity : null,
        x: Math.round(x),
        y: Math.round(y),
        w: Math.round(w),
        h: Math.round(h),
        modais: Main.modalCount,
    };
})()
