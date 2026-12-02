// Avaliado dentro do GNOME Shell. Compara uma foto (a que a captura entregou, ou um recorte dela) com duas fotos de
// referência do mesmo retângulo: __COM__, tirada com o que se quer ver (o lançador do Clippit aberto), e __SEM__, tirada
// sem ele. Devolve a diferença média por canal (0 a 255) da foto para cada referência e a das referências entre si:
// se a foto tem o lançador, a diferença para a "com" é bem menor que para a "sem".
//   __FOTO__            PNG a conferir
//   __FOTO_X__/_Y__     onde o canto de cima da foto fica na tela, em unidades do Shell (0 e 0 para a foto de um monitor
//                       inteiro que começa na origem; o canto do recorte, para um recorte)
//   __FOTO_LARGURA__    quantas unidades do Shell a foto cobre na horizontal (o tamanho do monitor, ou do recorte):
//                       com isso se sabe quantos pixels da foto valem uma unidade (telas HiDPI)
//   __X__, __Y__, __LARGURA__, __ALTURA__   o retângulo das referências, em unidades do Shell
// Sem saída útil (`erro`) quando as escalas não batem: o teste então não consegue comparar e diz por quê.
(() => {
    const {GdkPixbuf} = imports.gi;
    const carregar = caminho => {
        const p = GdkPixbuf.Pixbuf.new_from_file(caminho);
        return {largura: p.get_width(), altura: p.get_height(), canais: p.get_n_channels(), linha: p.get_rowstride(),
            dados: p.read_pixel_bytes().toArray()};
    };
    const foto = carregar('__FOTO__');
    const com = carregar('__COM__');
    const sem = carregar('__SEM__');
    const escalaFoto = foto.largura / __FOTO_LARGURA__;
    const escalaRef = com.largura / __LARGURA__;
    if (Math.abs(escalaFoto - escalaRef) > 0.01 || com.largura !== sem.largura || com.altura !== sem.altura)
        return {erro: `escalas diferentes: foto ${escalaFoto}, referência ${escalaRef}, ${com.largura}x${com.altura} contra ${sem.largura}x${sem.altura}`};
    const esc = escalaRef;
    const dx = Math.round((__X__ - __FOTO_X__) * esc);
    const dy = Math.round((__Y__ - __FOTO_Y__) * esc);
    if (dx < 0 || dy < 0 || dx + com.largura > foto.largura || dy + com.altura > foto.altura)
        return {erro: `o retângulo (${dx},${dy} ${com.largura}x${com.altura}) não cabe na foto (${foto.largura}x${foto.altura})`};
    // Diferença média por canal entre a foto (deslocada) e a referência `ref`, ou entre as duas referências.
    const medir = (a, b, ax, ay) => {
        let soma = 0;
        let n = 0;
        for (let y = 0; y < com.altura; y++) {
            for (let x = 0; x < com.largura; x++) {
                const ia = (ay + y) * a.linha + (ax + x) * a.canais;
                const ib = y * b.linha + x * b.canais;
                soma += Math.abs(a.dados[ia] - b.dados[ib]) + Math.abs(a.dados[ia + 1] - b.dados[ib + 1])
                    + Math.abs(a.dados[ia + 2] - b.dados[ib + 2]);
                n += 3;
            }
        }
        return Math.round(soma / n * 100) / 100;
    };
    return {
        comLancador: medir(foto, com, dx, dy),
        semLancador: medir(foto, sem, dx, dy),
        referencias: medir(com, sem, 0, 0),
    };
})()
