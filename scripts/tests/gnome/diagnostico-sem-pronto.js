// Avaliado dentro do GNOME Shell. Só diagnóstico: quando o Shell subiu mas a extensão não carregou, o que ele diz de si
// mesmo (ainda estava na animação de início? a extensão chegou a ser achada? deu erro?). Se nem isto responder, o Shell
// está travado, não só sem a extensão.
(() => {
    const ext = Main.extensionManager.lookup('clippit-corretor@clippit');
    return JSON.stringify({
        iniciando: Main.layoutManager._startingUp,
        modo: Main.sessionMode.currentMode,
        monitores: Main.layoutManager.monitors.length,
        extensao: ext ? {estado: ext.state, erro: String(ext.error ?? '')} : null,
        uuids: Main.extensionManager.getUuids?.() ?? [],
    });
})()
