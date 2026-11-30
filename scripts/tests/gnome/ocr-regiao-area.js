// Avaliado dentro do GNOME Shell. O que a leitura do OCR deixou na área de transferência (pedido por
// ocr-regiao-estado.js): exatamente o texto lido.
(() => {
    const lido = globalThis._clippitTesteArea;
    if (lido === null || lido === undefined)
        return 'FALHA:area-sem-resposta';
    return lido === 'TEXTO OCR TESTE D2' ? 'OK' : `FALHA:area:${lido}`;
})()
