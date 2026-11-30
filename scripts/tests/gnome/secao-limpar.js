// Avaliado dentro do GNOME Shell. Depois de uma seção da fumaça que falhou no meio (só no modo "continuar" dos
// canários): solta o que ela possa ter deixado preso, para a seção seguinte começar limpa. A sobreposição do OCR
// segura o teclado (modal), o ditado segura o Esc e o lançador aberto seguraria o foco.
(() => {
    const inst = Main.extensionManager.lookup('clippit-corretor@clippit')?.stateObj?._instance;
    if (!inst)
        return 'FALHA:extensao';
    try {
        if (inst._ocrRegiao?._ativo)
            inst._ocrRegiao._destruirOverlay();
        if (inst._ditadoGlobal?._rec)
            inst._ditadoGlobal._cancelar(false);
        if (inst._lancador?._panel)
            inst._lancador._close();
    } catch (e) {
        return `FALHA:${e.message}`;
    }
    if (inst._ocrRegiao?._grab)
        return 'FALHA:modal-do-ocr-preso';
    return 'OK';
})()
