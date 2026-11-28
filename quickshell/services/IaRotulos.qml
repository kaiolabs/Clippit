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

    // How much of each subscription's limit is used ({"cli-codex": {texto: "limite 30 d: 38%"}}), from
    // `clippit-correct --ia-uso`. It runs when the labels arrive and every 10 minutes: asking the program takes a
    // moment, so a binding never triggers it.
    property var uso: ({})
    property bool carregandoUso: false

    function textoUso(provedorId) {
        const u = provedorId ? uso[provedorId] : null;
        return u && u.texto ? u.texto : "";
    }

    // The footer text of an AI task: where you are, who answers for real and, on subscriptions, the limit used.
    // Without the label yet, just the name of the place.
    function rodape(tarefa, nomeDoLugar) {
        const r = rotulos[tarefa];
        if (!r)
            return nomeDoLugar;
        const quem = r.usa || r.completo || r.curto || "";
        const assinatura = !r.local && !r.reserva_local;
        return [nomeDoLugar, quem, assinatura ? textoUso(r.provedor_id) : ""].filter(t => t).join(" · ");
    }

    function atualizarUso() {
        const usaAssinatura = Object.keys(rotulos).some(t => rotulos[t].provedor_id && !rotulos[t].local);
        if (carregandoUso || !usaAssinatura)
            return;
        carregandoUso = true;
        Sys.run(Sys.tool("clippit-correct").concat(["--ia-uso"]), null, 20).then(texto => {
            try {
                uso = JSON.parse(texto);
            } catch (e) {
                console.log("[clippit] uso da IA: " + e.message);
            }
            carregandoUso = false;
        }, e => {
            console.log("[clippit] uso da IA: " + e.message);
            carregandoUso = false;
        });
    }

    Timer {
        interval: 600000
        repeat: true
        running: true
        onTriggered: root.atualizarUso()
    }

    onRotulosChanged: atualizarUso()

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
