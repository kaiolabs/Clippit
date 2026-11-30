// Avaliado dentro do GNOME Shell. Conta as teclas do sistema que o ditado global e o OCR por região reservaram
// (fora o Esc do ditado): com os recursos desligados nenhuma tecla pode estar reservada.
(() => {
    const ext = Main.extensionManager.lookup('clippit-corretor@clippit');
    const cor = ext?.stateObj?._instance;
    const ditado = [...(cor?._ditadoGlobal?._grabs?.keys() ?? [])].filter(k => k !== 'Escape').length;
    const ocr = (cor?._ocrRegiao?._grabs?.size) ?? 0;
    return `ditado=${ditado} ocr=${ocr}`;
})()
