import QtQuick
import QtQuick.Layouts
import "../components"
import "../services"
import ".."
import "../lib/busca.js" as Busca
import "../lib/aprovacao.js" as Aprov
import "../lib/arquivos.js" as Arquivos

// Conversation with the AI: your questions, and the answers with the steps
// (tools that ran), command outputs, "Rodar" confirmations and A/B/C choices.
Item {
    id: chat
    required property var launcher
    readonly property var l: launcher

    EmptyState {
        anchors.centerIn: parent
        visible: l.chat.length === 0
        icon: "sparkles"
        title: "Pergunte qualquer coisa"
        // What the screen promises comes from the chosen model (one that only chats does not "see the system").
        sub: IaRotulos.nome("chat", "apresentacao", "Escreva sua pergunta e aperte Enter. Ela lembra da conversa.")
            + "\n@ anexa app, arquivo ou print · " + Conf.label("ditado", "+") + " para falar"
    }

    Flickable {
        id: flick
        anchors.fill: parent
        visible: l.chat.length > 0
        clip: true
        contentHeight: col.implicitHeight + 24
        boundsBehavior: Flickable.StopAtBounds
        // Follows the end only if you were already there (scrolling up to read stays put).
        property bool follow: true
        onContentYChanged: follow = contentY + height >= contentHeight - 60
        onContentHeightChanged: if (follow)
            contentY = Math.max(0, contentHeight - height)

        ColumnLayout {
            id: col
            x: Theme.pad
            y: 6
            width: flick.width - 2 * Theme.pad
            spacing: 14

            // A count, not the array: reassigning `l.chat` on every streamed update would
            // destroy and rebuild every bubble (and drop the text selection).
            Repeater {
                model: l.chat.length
                delegate: Loader {
                    id: msg
                    required property int index
                    readonly property var modelData: l.chat[index]
                    Layout.fillWidth: true
                    sourceComponent: modelData.role === "user" ? userBubble : aiBlock
                }
            }
        }
    }

    Component {
        id: userBubble
        Item {
            implicitHeight: bubble.implicitHeight
            Rectangle {
                id: bubble
                anchors.right: parent.right
                width: Math.min(parent.width * 0.8, bubbleText.implicitWidth + 24)
                implicitHeight: bubbleText.implicitHeight + 16
                radius: Theme.r4
                color: Theme.accentSoft
                Text {
                    id: bubbleText
                    anchors.fill: parent
                    anchors.margins: 8
                    anchors.leftMargin: 12
                    anchors.rightMargin: 12
                    wrapMode: Text.WrapAnywhere
                    textFormat: Text.StyledText
                    color: Theme.text
                    font.family: Theme.font
                    font.pointSize: Theme.body
                    text: {
                        const m = parent.parent.parent.modelData;
                        let mk = Busca.esc(m.text);
                        for (const a of m.attachments || [])
                            mk = mk.split(Busca.esc("@" + a.nome)).join("<b><font color=\"" + Theme.accent + "\">" + Busca.esc("@" + a.nome) + "</font></b>");
                        return mk;
                    }
                }
            }
        }
    }

    Component {
        id: aiBlock
        ColumnLayout {
            id: block
            readonly property var m: parent.modelData
            readonly property var live: m.pending ? (m.live || {passos: [], pensando: true}) : null
            readonly property var steps: m.pending ? (live.passos || []) : (m.steps || [])
            spacing: 8

            // One row per step, in a model that only grows: the live status is a new array at every poll (and each new
            // step would be a new model), and rebuilding the rows would reload their thumbnails.
            ListModel {
                id: linhas
            }
            readonly property int total: steps.length
            onTotalChanged: {
                while (linhas.count < total)
                    linhas.append({n: linhas.count});
                while (linhas.count > total)
                    linhas.remove(linhas.count - 1);
            }

            // Steps: a ring while the tool runs, ✓ and the time when it ends.
            Repeater {
                model: linhas
                delegate: ColumnLayout {
                    id: passo
                    required property int index
                    readonly property var modelData: block.steps[index] || ({})
                    readonly property var anexos: Arquivos.arquivosValidos(modelData)
                    Layout.fillWidth: true
                    spacing: 6

                    Rectangle {
                        Layout.fillWidth: true
                        implicitHeight: 30
                        radius: Theme.r3
                        color: Theme.surface
                        RowLayout {
                            anchors.fill: parent
                            anchors.leftMargin: 10
                            anchors.rightMargin: 10
                            spacing: 10
                            Ring {
                                visible: modelData.estado === "rodando"
                            }
                            Icon {
                                visible: modelData.estado !== "rodando"
                                size: 14
                                // "info": a notice that is not an error (e.g. the model only chats, no tools).
                                name: modelData.estado === "erro" ? "triangle-alert" : modelData.estado === "espera" ? "circle-help"
                                    : modelData.estado === "info" ? "info" : "check"
                                tone: modelData.estado === "erro" ? "err" : modelData.estado === "espera" || modelData.estado === "info" ? "acc" : "ok"
                            }
                            Txt {
                                text: modelData.titulo || ""
                                size: "small"
                                strong: true
                                color: Theme.text
                            }
                            Txt {
                                Layout.fillWidth: true
                                text: modelData.detalhe || modelData.resumo || ""
                                size: "small"
                                elide: Text.ElideRight
                            }
                            Txt {
                                visible: modelData.segundos !== undefined
                                text: String(modelData.segundos).replace(".", ",") + " s"
                                size: "tiny"
                            }
                        }
                    }

                    // What the step made: the image as a thumbnail, any other file as a chip.
                    Repeater {
                        model: passo.anexos.length
                        delegate: Loader {
                            required property int index
                            readonly property var modelData: passo.anexos[index] || ({})
                            Layout.fillWidth: true
                            Layout.leftMargin: 34   // under the step's title, past its icon
                            sourceComponent: modelData.tipo === "imagem" ? passoImagem : passoArquivo
                        }
                    }
                }
            }
            RowLayout {
                visible: !!block.m.pending && block.live.pensando !== false && !block.live.texto
                spacing: 10
                Layout.leftMargin: 10
                Ring {}
                Txt {
                    size: "small"
                    font.italic: true
                    text: {
                        const secs = Math.floor(block.m.elapsed || 0);
                        return block.steps.length ? "Juntando o que encontrei…" : "Pensando" + (secs > 2 ? " · " + secs + " s" : "…");
                    }
                }
            }

            // Command outputs
            Repeater {
                model: block.m.pending ? [] : (block.m.outputs || [])
                delegate: OutBox {
                    required property var modelData
                    Layout.fillWidth: true
                    out: modelData
                }
            }

            Text {
                Layout.fillWidth: true
                visible: text !== ""
                wrapMode: Text.WordWrap
                textFormat: Text.RichText
                color: Theme.text
                font.family: Theme.font
                font.pointSize: Theme.body
                onLinkActivated: link => {
                    if (Busca.isWebUrl(link))
                        Qt.openUrlExternally(link);
                }
                text: {
                    if (block.m.pending)
                        return Busca.mdToHtml(block.live.texto || "");
                    const src = (block.m.sources || []).length ? "<br><br><font color=\"" + Theme.text2 + "\" size=\"2\">Fontes</font><br>"
                        + block.m.sources.map(u => Busca.isWebUrl(u) ? "<a href=\"" + Busca.esc(u) + "\"><font color=\"" + Theme.accent + "\" size=\"2\">"
                            + Busca.esc(u) + "</font></a>" : Busca.esc(u)).join("<br>") : "";
                    return Busca.mdToHtml(block.m.text || "") + src;
                }
            }

            // Agent approval: title, monospace detail, one button per option (Enter = first).
            ColumnLayout {
                visible: !block.m.pending && !!block.m.approve
                Layout.fillWidth: true
                spacing: 6
                Txt {
                    Layout.fillWidth: true
                    text: block.m.approve ? block.m.approve.titulo : ""
                    strong: true
                    wrapMode: Text.WordWrap
                }
                Rectangle {
                    Layout.fillWidth: true
                    implicitHeight: det.implicitHeight + 16
                    radius: Theme.r3
                    color: Theme.code
                    Text {
                        id: det
                        anchors.fill: parent
                        anchors.margins: 8
                        anchors.leftMargin: 10
                        width: parent.width - 20
                        text: block.m.approve ? (block.m.approve.detalhe || "") : ""
                        textFormat: Text.PlainText
                        font.family: "monospace"
                        font.pointSize: Theme.small
                        color: "#c8c8cc"
                        wrapMode: Text.WrapAnywhere
                    }
                }
                Txt {
                    visible: !!block.m.approveState
                    text: Aprov.approveStateLabel(block.m.approveState)
                    size: "tiny"
                }
                RowLayout {
                    visible: Aprov.approveOffersButtons(block.m)
                    spacing: 8
                    Repeater {
                        model: block.m.approve && Aprov.approveOffersButtons(block.m) ? block.m.approve.opcoes : []
                        delegate: Btn {
                            required property var modelData
                            required property int index
                            text: index === 0 ? modelData.rotulo + "  ↵" : modelData.rotulo
                            primary: index === 0
                            onClicked: chat.l.approve(block.m, modelData.id)
                        }
                    }
                }
            }

            // Command that changes something: shown, waits for "Rodar" (or Enter).
            ColumnLayout {
                visible: !block.m.pending && !!block.m.confirm
                Layout.fillWidth: true
                spacing: 6
                OutBox {
                    Layout.fillWidth: true
                    out: ({comando: block.m.confirm || "", hideOutput: true})
                }
                Txt {
                    visible: !!block.m.confirmState
                    text: block.m.confirmState === "ok" ? "Autorizado." : "Cancelado."
                    size: "tiny"
                }
                RowLayout {
                    visible: !block.m.confirmState
                    spacing: 8
                    Btn {
                        text: "Rodar  ↵"
                        primary: true
                        onClicked: chat.l.confirm(block.m, true)
                    }
                    Btn {
                        text: "Cancelar"
                        onClicked: chat.l.confirm(block.m, false)
                    }
                }
            }

            // AI question with options: A, B, C… (arrows + Enter, click, or write something else).
            ColumnLayout {
                visible: !block.m.pending && !!block.m.choice
                Layout.fillWidth: true
                spacing: 4
                readonly property bool open: block.m.choiceAnswered === undefined
                Repeater {
                    model: block.m.choice ? block.m.choice.opcoes : []
                    delegate: Rectangle {
                        id: opt
                        required property var modelData
                        required property int index
                        readonly property bool open: block.m.choiceAnswered === undefined
                        readonly property bool chosen: block.m.choiceAnswered === index
                        Layout.fillWidth: true
                        implicitHeight: optRow.implicitHeight + 16
                        radius: Theme.r3
                        color: open && index === (block.m.choiceSel || 0) ? Theme.accentSoft : Theme.surface
                        opacity: open || chosen ? 1 : 0.43
                        RowLayout {
                            id: optRow
                            anchors.fill: parent
                            anchors.margins: 8
                            anchors.leftMargin: 10
                            spacing: 10
                            Keycap {
                                text: opt.chosen ? "✓" : Busca.LETTERS[opt.index]
                                tint: Theme.accent
                                fill: Theme.accentSoft
                            }
                            Txt {
                                Layout.fillWidth: true
                                text: opt.modelData
                                wrapMode: Text.WordWrap
                            }
                        }
                        MouseArea {
                            anchors.fill: parent
                            enabled: opt.open
                            hoverEnabled: true
                            onEntered: if ((block.m.choiceSel || 0) !== opt.index)
                                chat.l.moveChoice(block.m, opt.index - (block.m.choiceSel || 0))
                            onClicked: chat.l.answerChoice(block.m, opt.index)
                        }
                    }
                }
                Txt {
                    text: parent.open ? "↑↓ escolher · Enter responde · ou escreva outra resposta"
                        : block.m.choiceAnswered === "texto" ? "Respondido com outro texto." : ""
                    visible: text !== ""
                    size: "tiny"
                }
            }
        }
    }

    // An image a step made: a thumbnail that opens in the default viewer. If it cannot be loaded (the file is gone)
    // it becomes the dimmed chip. A Loader does not fill required properties, so the file comes from its `modelData`.
    Component {
        id: passoImagem
        Item {
            id: foto
            readonly property var arquivo: parent.modelData
            readonly property string arquivoUrl: Arquivos.urlDoArquivo(arquivo.caminho)
            readonly property bool falhou: img.status === Image.Error
            // The real size once decoded; until then a placeholder box, so the scroll does not jump when it loads.
            readonly property var mini: img.status === Image.Ready
                ? Arquivos.tamanhoMiniatura(img.implicitWidth, img.implicitHeight) : Arquivos.miniaturaProvisoria()
            width: parent.width
            implicitHeight: falhou ? ausente.implicitHeight : mini.altura

            Rectangle {
                visible: !foto.falhou
                width: foto.mini.largura
                height: foto.mini.altura
                color: Theme.code
                Image {
                    id: img
                    anchors.fill: parent
                    asynchronous: true
                    smooth: true
                    // The box already has the image's proportions. Not PreserveAspectFit: with a sourceSize it would
                    // enlarge a small image to that size when decoding.
                    fillMode: Image.Stretch
                    source: foto.arquivoUrl
                    sourceSize: Qt.size(Arquivos.DECODIFICAR_L, Arquivos.DECODIFICAR_A)
                }
                Rectangle {
                    anchors.fill: parent
                    color: "transparent"
                    border.width: 1
                    border.color: toque.containsMouse ? Theme.accent : Theme.line
                }
                MouseArea {
                    id: toque
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: {
                        Sys.openUri(foto.arquivoUrl);
                        chat.l.close();
                    }
                }
            }
            ArquivoChip {
                id: ausente
                visible: foto.falhou
                width: Math.min(parent.width, implicitWidth)
                ativo: false
                icone: "image"
                rotulo: foto.arquivo.nome + " (arquivo não encontrado)"
            }
        }
    }

    // Any other file a step created or edited: a click opens its FOLDER, never the file (a script or a .desktop the
    // agent wrote must not run from a click).
    Component {
        id: passoArquivo
        Item {
            id: anexo
            readonly property var arquivo: parent.modelData
            implicitHeight: chip.implicitHeight
            ArquivoChip {
                id: chip
                width: Math.min(parent.width, implicitWidth)
                rotulo: Arquivos.rotuloDoArquivo(anexo.arquivo)
                onAberto: {
                    Sys.openUri(Arquivos.urlDoArquivo(Arquivos.pastaDe(anexo.arquivo.caminho)));
                    chat.l.close();
                }
            }
        }
    }

    component ArquivoChip: Rectangle {
        property string rotulo: ""
        property string icone: "file-text"
        // A dimmed chip (the file is gone) does not react to the click.
        property bool ativo: true
        signal aberto

        implicitWidth: chipRow.implicitWidth + 18
        implicitHeight: chipRow.implicitHeight + 12
        radius: Theme.r2
        color: !ativo ? "transparent" : area.containsMouse ? Theme.hover : Theme.surface
        border.width: 1
        border.color: ativo && area.containsMouse ? Theme.accent : Theme.line
        RowLayout {
            id: chipRow
            anchors.fill: parent
            anchors.margins: 8
            anchors.leftMargin: 10
            spacing: 8
            Icon {
                name: icone
                size: 14
            }
            Txt {
                Layout.fillWidth: true
                text: rotulo
                size: "small"
                color: ativo ? Theme.text : Theme.text3
                elide: Text.ElideMiddle
            }
        }
        MouseArea {
            id: area
            anchors.fill: parent
            enabled: ativo
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            onClicked: aberto()
        }
    }

    component OutBox: Rectangle {
        property var out: ({})
        implicitHeight: outCol.implicitHeight + 16
        radius: Theme.r3
        color: Theme.code
        ColumnLayout {
            id: outCol
            anchors.fill: parent
            anchors.margins: 8
            anchors.leftMargin: 10
            spacing: 4
            Text {
                Layout.fillWidth: true
                text: "$ " + (parent.parent.out.comando || "")
                textFormat: Text.PlainText
                font.family: "monospace"
                font.pointSize: Theme.small
                color: Theme.accent
                wrapMode: Text.WrapAnywhere
            }
            Text {
                visible: !parent.parent.out.hideOutput
                textFormat: Text.PlainText
                Layout.fillWidth: true
                font.family: "monospace"
                font.pointSize: Theme.small
                color: "#c8c8cc"
                wrapMode: Text.WrapAnywhere
                text: {
                    let lines = (parent.parent.out.saida || "(sem saída)").split("\n");
                    if (lines.length > 14)
                        lines = lines.slice(0, 6).concat(["… " + (lines.length - 12) + " linhas …"], lines.slice(-6));
                    return lines.join("\n");
                }
            }
            Txt {
                visible: !parent.parent.out.hideOutput
                size: "tiny"
                color: parent.parent.out.codigo === 0 ? Theme.text3 : Theme.danger
                text: (parent.parent.out.codigo === 0 ? "concluído" : "saiu com código " + parent.parent.out.codigo) + " · "
                    + String(parent.parent.out.segundos || 0).replace(".", ",") + " s"
            }
        }
    }
}
