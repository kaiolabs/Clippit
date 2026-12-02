// Avaliado dentro do GNOME Shell. Estraga de propósito o desligamento da captura na instância carregada: o `disable()`
// dela passa a lançar erro, como numa versão com defeito que ficou presa no Alt+P. A fumaça então troca o core.js e
// confere que a versão nova ficou com a tecla. Devolve "OK".
(() => {
    const instancia = Main.extensionManager.lookup('clippit-corretor@clippit')?.stateObj?._instance;
    if (!instancia?._captura)
        return 'FALHA:captura-nao-carregada';
    instancia._captura.disable = () => {
        throw new Error('erro de teste do desligamento');
    };
    return 'OK';
})()
