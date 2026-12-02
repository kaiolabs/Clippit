// Avaliado dentro do GNOME Shell. Devolve o PNG lido por captura-clipboard.js em base64, ou 'ESPERA' se a leitura ainda
// não terminou. Vazio quer dizer que a área de transferência não tinha imagem.
(() => {
    const clip = globalThis._clippitCapturaClip;
    return clip === null || clip === undefined ? 'ESPERA' : clip;
})()
