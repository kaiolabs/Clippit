// Confere que a área de transferência voltou para __MARCA__ depois da colagem.
(() => {
    const t = globalThis._clippitCofreClip;
    if (t === null || t === undefined)
        return 'FALHA:sem-leitura';
    return t === '__MARCA__' ? 'OK' : `FALHA:texto-${String(t).length}`;

})()