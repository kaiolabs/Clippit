import AppKit
import ClippitDesktop
import SwiftUI

struct WorkspaceView: View {
    @ObservedObject var launcher: LauncherModel
    @ObservedObject var ai: AIModel
    @ObservedObject var ocr: OCRModel
    let openHistory: @MainActor () -> Void
    @State private var tab = 0

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Label("Clippit", systemImage: "command.square")
                    .font(.system(size: 22, weight: .semibold, design: .rounded))
                Spacer()
                Button("Histórico", systemImage: "doc.on.clipboard", action: openHistory)
            }.padding(.horizontal, 24).padding(.vertical, 18)
            TabView(selection: $tab) {
                LauncherView(model: launcher).tabItem { Label("Abrir", systemImage: "magnifyingglass") }.tag(0)
                ChatView(model: ai).tabItem { Label("Chat", systemImage: "bubble.left.and.bubble.right") }.tag(1)
                TextActionsView(model: ai).tabItem { Label("Ações de texto", systemImage: "text.badge.checkmark") }.tag(2)
                OCRView(model: ocr, useText: { ai.input = ocr.text; tab = 2 })
                    .tabItem { Label("Captura e OCR", systemImage: "viewfinder") }.tag(3)
                AISettingsView(model: ai).tabItem { Label("IA e privacidade", systemImage: "lock.shield") }.tag(4)
            }.padding(.horizontal, 16).padding(.bottom, 16)
        }
        .frame(minWidth: 760, minHeight: 580)
        .onAppear { launcher.reload(); launcher.searchFiles() }
        .onDisappear { launcher.stop() }
    }
}

private struct OCRView: View {
    @ObservedObject var model: OCRModel
    let useText: @MainActor () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text("Texto de uma imagem").font(.title2.weight(.semibold))
            Text("Reconhecimento local com Apple Vision. Capturas temporárias são apagadas após reconhecimento. "
                 + "Nada é enviado à IA automaticamente.")
                .font(.callout).foregroundStyle(.secondary)
            HStack {
                Button("Escolher imagem…", systemImage: "photo") { model.chooseImage() }.disabled(model.busy)
                Button("Capturar região…", systemImage: "viewfinder") { model.captureRegion() }.disabled(model.busy)
                if model.busy {
                    ProgressView().controlSize(.small)
                    Button("Cancelar") { model.cancel(); NSApp.unhide(nil) }
                }
            }
            ScrollView {
                Text(model.text.isEmpty ? "Escolha imagem ou selecione uma região da tela. Esc cancela seleção." : model.text)
                    .textSelection(.enabled).padding(16).frame(maxWidth: .infinity, alignment: .leading)
            }.background(.quaternary.opacity(0.4), in: RoundedRectangle(cornerRadius: 8))
            if let message = model.message { Text(message).font(.callout).foregroundStyle(.secondary) }
            HStack {
                Text("Captura exige permissão de Gravação de Tela. OCR de arquivo não exige essa permissão.")
                    .font(.caption).foregroundStyle(.secondary)
                Spacer()
                Button("Copiar texto") { copyText(model.text) }.disabled(model.text.isEmpty)
                Button("Usar em Ações de texto", action: useText).disabled(model.text.isEmpty)
            }
        }.padding(16)
    }
}

private struct LauncherView: View {
    @ObservedObject var model: LauncherModel
    @State private var selection: String?
    @FocusState private var focused: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Image(systemName: "magnifyingglass").foregroundStyle(.secondary)
                TextField("Buscar aplicativos e arquivos", text: $model.query)
                    .textFieldStyle(.plain).font(.title3).focused($focused)
                    .onSubmit { openSelection() }
                if model.loading { ProgressView().controlSize(.small) }
                Button("Atualizar", systemImage: "arrow.clockwise") { model.reload(); model.searchFiles() }
                    .labelStyle(.iconOnly)
            }.padding(12).background(.quaternary.opacity(0.4), in: RoundedRectangle(cornerRadius: 8))
            List(selection: $selection) {
                Section("Aplicativos") {
                    ForEach(model.filteredApplications) { item in row(item, symbol: "app") }
                }
                if !model.files.isEmpty {
                    Section("Arquivos nas pastas escolhidas") {
                        ForEach(model.files) { item in row(item, symbol: "doc") }
                    }
                }
            }
            .overlay {
                if !model.loading, model.filteredApplications.isEmpty, model.files.isEmpty {
                    ContentUnavailableView.search(text: model.query)
                }
            }
            if let message = model.message { Text(message).foregroundStyle(.red).font(.callout) }
            HStack(alignment: .top) {
                VStack(alignment: .leading, spacing: 4) {
                    Text("Arquivos: busca por nome, a partir de 2 caracteres. Requer indexação do Spotlight.")
                    if model.folders.isEmpty { Text("Nenhuma pasta autorizada. Só aplicativos aparecem.") }
                }.font(.caption).foregroundStyle(.secondary)
                Spacer()
                Button("Adicionar pasta…") { model.chooseFolder() }
                Button("Abrir") { openSelection() }.disabled(selectedItem == nil)
            }
            if !model.folders.isEmpty {
                ScrollView(.horizontal) {
                    HStack {
                        ForEach(model.folders, id: \.path) { folder in
                            Button {
                                model.removeFolder(folder)
                            } label: {
                                Label(folder.lastPathComponent, systemImage: "xmark.circle")
                            }
                            .help("Remover da busca: \(folder.path)")
                            .accessibilityLabel("Remover pasta \(folder.path) da busca")
                        }
                    }
                }.controlSize(.small)
            }
        }.padding(16).onAppear { focused = true }
    }

    private var selectedItem: LauncherItem? {
        let items = model.filteredApplications + model.files
        return items.first(where: { $0.id == selection }) ?? items.first
    }

    private func openSelection() {
        if let item = selectedItem { model.open(item) }
    }

    private func row(_ item: LauncherItem, symbol: String) -> some View {
        HStack(spacing: 12) {
            Image(systemName: symbol).font(.title3).foregroundStyle(.secondary).frame(width: 28)
            VStack(alignment: .leading, spacing: 3) {
                Text(item.name)
                Text(item.url.deletingLastPathComponent().path).font(.caption).foregroundStyle(.secondary).lineLimit(1)
            }
            Spacer()
        }
        .padding(.vertical, 5).contentShape(Rectangle()).tag(item.id)
        .onTapGesture(count: 2) { model.open(item) }
    }
}

private struct ChatView: View {
    @ObservedObject var model: AIModel

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("Conversa").font(.title2.weight(.semibold))
                Spacer()
                Button("Nova conversa") { model.clearChat() }
            }
            Text("Somente texto enviado por você. Sem leitura automática do clipboard, arquivos ou tela.")
                .font(.caption).foregroundStyle(.secondary)
            ScrollViewReader { proxy in
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 20) {
                        if model.messages.isEmpty {
                            ContentUnavailableView("Comece uma conversa", systemImage: "bubble.left",
                                                   description: Text("Configure um servidor local ou provedor em IA e privacidade."))
                                .frame(maxWidth: .infinity)
                        }
                        ForEach(model.messages) { message in
                            VStack(alignment: .leading, spacing: 6) {
                                HStack {
                                    Text(message.role == "user" ? "Você" : "Clippit").font(.caption.weight(.semibold))
                                    Spacer()
                                    Button("Copiar") { copyText(message.content) }.controlSize(.small)
                                }
                                Text(message.content).textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading)
                            }.padding(14)
                                .background(message.role == "user" ? Color.accentColor.opacity(0.08) : Color.clear,
                                            in: RoundedRectangle(cornerRadius: 8))
                                .id(message.id)
                        }
                    }
                }
                .onChange(of: model.messages.count) { _, _ in
                    if let last = model.messages.last { proxy.scrollTo(last.id, anchor: .bottom) }
                }
            }
            aiStatus(model)
            TextEditor(text: $model.draft).font(.body).frame(height: 82)
                .overlay(RoundedRectangle(cornerRadius: 6).stroke(.separator))
                .accessibilityLabel("Mensagem para o chat").disabled(model.busy)
            HStack {
                Text("\(model.provider.title) • \(model.model)").font(.caption).foregroundStyle(.secondary)
                Spacer()
                if model.busy { Button("Cancelar") { model.cancel() } }
                Button("Enviar") { model.send() }
                    .keyboardShortcut(.return, modifiers: .command)
                    .disabled(model.busy || model.draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
        }.padding(16)
    }
}

private struct TextActionsView: View {
    @ObservedObject var model: AIModel
    private let actions = [
        ("resumir", "Resumir"), ("traduzir", "Traduzir PT ↔ EN"), ("explicar", "Explicar"),
        ("formal", "Formalizar"), ("casual", "Tom casual"), ("curto", "Encurtar"),
        ("responder", "Escrever resposta"), ("corrigir", "Corrigir"),
    ]

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("Trabalhar com texto").font(.title2.weight(.semibold))
                Spacer()
                Picker("Ação", selection: $model.action) {
                    ForEach(actions, id: \.0) { action in Text(action.1).tag(action.0) }
                }.frame(width: 260).disabled(model.busy)
            }
            HSplitView {
                VStack(alignment: .leading) {
                    Text("Texto de entrada").font(.headline)
                    TextEditor(text: $model.input).font(.body).disabled(model.busy)
                        .accessibilityLabel("Texto para transformar")
                }.frame(minWidth: 280)
                VStack(alignment: .leading) {
                    HStack {
                        Text("Resultado").font(.headline)
                        Spacer()
                        Button("Copiar resultado") { copyText(model.output) }.disabled(model.output.isEmpty)
                    }
                    ScrollView {
                        Text(model.output.isEmpty ? "Resultado aparecerá aqui." : model.output)
                            .textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading).padding(8)
                    }
                }.frame(minWidth: 280)
            }
            aiStatus(model)
            HStack {
                Text("Nada é enviado até clicar em Executar. Revise antes de copiar.")
                    .font(.caption).foregroundStyle(.secondary)
                Spacer()
                if model.busy { Button("Cancelar") { model.cancel() } }
                Button("Executar") { model.transform() }
                    .disabled(model.busy || model.input.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
        }.padding(16)
    }
}

private struct AISettingsView: View {
    @ObservedObject var model: AIModel
    @State private var key = ""
    @State private var confirmDelete = false

    var body: some View {
        Form {
            Section("Destino do texto") {
                Picker("Provedor", selection: $model.provider) {
                    ForEach(AIProvider.allCases) { provider in Text(provider.title).tag(provider) }
                }
                TextField("Modelo", text: $model.model)
                if model.provider == .local {
                    TextField("Endpoint compatível com OpenAI", text: $model.endpoint)
                    Text("Ex.: Ollama http://127.0.0.1:11434/v1 ou LM Studio http://127.0.0.1:1234/v1. "
                         + "Inicie servidor e instale modelo fora do Clippit. Nenhum download automático.")
                        .font(.caption).foregroundStyle(.secondary)
                }
                Toggle("Permitir envio para provedores em nuvem", isOn: $model.cloud)
                Text("Nuvem envia texto e conversa ao provedor escolhido; pode haver retenção e cobrança. "
                     + "Desligar cancela pedido em andamento, mas não desfaz conteúdo já enviado. Limite: 500 pedidos/dia.")
                    .font(.caption).foregroundStyle(.secondary)
            }
            if model.provider != .local {
                Section("Chave de API") {
                    SecureField("Nova chave", text: $key)
                    HStack {
                        Button("Salvar no Keychain") { model.saveKey(key); key = "" }.disabled(key.isEmpty)
                        Button("Remover chave…", role: .destructive) { confirmDelete = true }
                    }
                    Text("Chave não aparece nos argumentos do processo, preferências ou logs. Assinatura de chat não substitui chave de API.")
                        .font(.caption).foregroundStyle(.secondary)
                }
            }
            Section("Backend local") {
                TextField("Executável Python 3.9+", text: $model.python)
                Text("Pacote usa Python instalado no Mac e camada de provedores do projeto. Não inicia ferramentas de agente. "
                     + "Conversa e textos ficam só na memória desta sessão, sem histórico persistido pelo Clippit.")
                    .font(.caption).foregroundStyle(.secondary)
            }
            if let message = model.settingsMessage { Text(message).font(.callout) }
        }
        .formStyle(.grouped)
        .onChange(of: model.provider) { _, _ in key = "" }
        .alert("Remover chave deste provedor?", isPresented: $confirmDelete) {
            Button("Remover", role: .destructive) { model.deleteKey() }
            Button("Cancelar", role: .cancel) {}
        }
    }
}

@MainActor
private func copyText(_ text: String) {
    let item = NSPasteboardItem()
    item.setString(text, forType: .string)
    item.setData(Data(), forType: .init("org.nspasteboard.TransientType"))
    NSPasteboard.general.clearContents()
    NSPasteboard.general.writeObjects([item])
}

@MainActor @ViewBuilder
private func aiStatus(_ model: AIModel) -> some View {
    if model.busy {
        HStack { ProgressView().controlSize(.small); Text("Aguardando resposta…").font(.callout) }
    }
    if let error = model.error { Text(error).font(.callout).foregroundStyle(.red).textSelection(.enabled) }
}
