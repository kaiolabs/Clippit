pragma Singleton

import QtQuick
import Quickshell

// Who answers each AI task, with the name people read ("Codex · gpt-6-luna · esforço Baixo") instead of a fixed
// "IA local". `clippit-correct --ia-rotulos` knows (it reads the providers): it runs once and again whenever
// corretor.conf changes (Conf.values is reassigned on every change). Bindings that read `rotulos` (through
// de/nome) redraw by themselves when the answer arrives.
Singleton {
    id: root

    property var rotulos: ({})
    property bool carregando: false
    property bool pendente: false

    // The label of the task ({curto, completo, local, ferramentas, apresentacao...}), or null until it arrives.
    function de(tarefa) {
        return rotulos[tarefa] || null;
    }

    // One field ("curto", "completo", "apresentacao") of the task's label, or `fallback` ("IA") until it arrives.
    function nome(tarefa, tipo, fallback) {
        const r = rotulos[tarefa];
        const texto = r ? r[tipo || "curto"] : "";
        return texto || (fallback === undefined ? "IA" : fallback);
    }

    function atualizar() {
        if (carregando) {
            pendente = true; // the conf changed during the query: runs again when it ends
            return;
        }
        carregando = true;
        const terminou = () => {
            carregando = false;
            if (pendente) {
                pendente = false;
                atualizar();
            }
        };
        Sys.run(Sys.tool("clippit-correct").concat(["--ia-rotulos"]), null, 15).then(texto => {
            try {
                rotulos = JSON.parse(texto);
            } catch (e) {
                console.log("[clippit] rótulos da IA: " + e.message);
            }
            terminou();
        }, e => {
            console.log("[clippit] rótulos da IA: " + e.message);
            terminou();
        });
    }

    Connections {
        target: Conf
        function onValuesChanged() {
            root.atualizar();
        }
    }

    Component.onCompleted: atualizar()
}
