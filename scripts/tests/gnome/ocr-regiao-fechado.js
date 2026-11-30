// Avaliado dentro do GNOME Shell. A sobreposição do OCR está fechada, sem modal preso e sem camada na tela.
(() => {
    const ext = Main.extensionManager.lookup('clippit-corretor@clippit');
    const ocr = ext?.stateObj?._instance?._ocrRegiao;
    if (!ocr)
        return 'FALHA:ocr';
    if (ocr._ativo)
        return 'FALHA:ativo';
    if (ocr._grab)
        return 'FALHA:modal-preso';
    if (ocr._raiz)
        return 'FALHA:camada-na-tela';
    return 'OK';
})()
