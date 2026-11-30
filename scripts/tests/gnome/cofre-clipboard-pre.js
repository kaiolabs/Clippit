// Marca a área de transferência antes da colagem do segredo (__MARCA__).
(() => {
    const {St} = imports.gi;
    St.Clipboard.get_default().set_text(St.ClipboardType.CLIPBOARD, '__MARCA__');
    return 'OK';

})()