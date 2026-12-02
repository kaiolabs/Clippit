// Avaliado dentro do GNOME Shell. Fotografa um retângulo da tela, do jeito que a pessoa vê (com o lançador do Clippit e
// o que mais estiver aberto), num PNG: é a foto de referência para comparar com a que a captura entrega. __X__, __Y__,
// __LARGURA__ e __ALTURA__ são o retângulo em unidades do Shell; __ARQUIVO__, o PNG. A foto sai em seguida (o Shell
// grava depois de responder): quem chama espera o arquivo ficar completo.
(() => {
    const {Shell, Gio} = imports.gi;
    const stream = Gio.File.new_for_path('__ARQUIVO__').replace(null, false, Gio.FileCreateFlags.NONE, null);
    new Shell.Screenshot().screenshot_area(__X__, __Y__, __LARGURA__, __ALTURA__, stream, (o, res) => {
        try {
            o.screenshot_area_finish(res);
        } catch (_e) {}
        stream.close(null);
    });
    return 'OK';
})()
