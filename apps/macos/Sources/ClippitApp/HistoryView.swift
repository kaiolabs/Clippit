import AppKit
import ClippitDesktop
import ClippitIPC
import ServiceManagement
import SwiftUI

struct HistoryView: View {
    @ObservedObject var model: HistoryModel
    let useSelection: @MainActor @Sendable (Bool) -> Void
    let dismiss: @MainActor @Sendable () -> Void
    @FocusState private var searchFocused: Bool
    @State private var confirmDelete = false
    @State private var pendingDeleteID: Int64?

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 12) {
                Image(systemName: "magnifyingglass").foregroundStyle(.secondary)
                TextField("Buscar no histórico", text: $model.query)
                    .textFieldStyle(.plain)
                    .font(.system(size: 18))
                    .focused($searchFocused)
                    .onSubmit { useSelection(true) }
                    .onKeyPress(.downArrow) { moveSelection(.down); return .handled }
                    .onKeyPress(.upArrow) { moveSelection(.up); return .handled }
                    .onChange(of: model.query) { _, _ in model.refresh(debounce: true) }
                if model.loading { ProgressView().controlSize(.small) }
            }
            .padding(20)
            Divider()
            if let message = model.message ?? model.shortcutIssue {
                Text(message)
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 20).padding(.vertical, 10)
            }
            if model.entries.isEmpty {
                ContentUnavailableView(
                    model.ready ? (model.query.isEmpty ? "Histórico vazio" : "Nenhum resultado") : "Serviço indisponível",
                    systemImage: model.ready ? "doc.on.clipboard" : "exclamationmark.triangle",
                    description: Text(!model.query.isEmpty ? "Tente outra busca." : model.captureEnabled
                        ? "Copie um texto ou imagem para começar. Cópias sensíveis e acima dos limites não são guardadas."
                        : "Ative captura abaixo. Conteúdo já copiado não será importado.")
                )
                .frame(maxHeight: .infinity)
            } else {
                List(selection: $model.selectedID) {
                    ForEach(model.entries) { entry in
                        HStack(alignment: .top, spacing: 12) {
                            thumbnail(entry).frame(width: 34, height: 34)
                            VStack(alignment: .leading, spacing: 5) {
                                Text(entry.contentType == .image ? "Imagem" : String((entry.contentText ?? "Texto").prefix(500)))
                                    .lineLimit(2)
                                    .font(.system(size: 13))
                                    .frame(maxWidth: .infinity, alignment: .leading)
                                Text(entry.contentType == .image
                                     ? "\(entry.imageWidth ?? 0) × \(entry.imageHeight ?? 0) pixels"
                                     : "\(entry.contentText?.count ?? 0) caracteres")
                                    .font(.caption).foregroundStyle(.secondary)
                            }
                        }
                        .padding(.vertical, 7)
                        .tag(entry.id)
                        .contentShape(Rectangle())
                        .onTapGesture(count: 2) { model.selectedID = entry.id; useSelection(true) }
                    }
                }
                .listStyle(.inset)
                if model.canLoadMore {
                    Button("Carregar mais itens") { model.loadMore() }
                        .disabled(model.loading)
                        .padding(.bottom, 10)
                }
            }
            Divider()
            HStack(spacing: 14) {
                Toggle("Captura", isOn: Binding(
                    get: { model.captureEnabled }, set: { model.setCaptureEnabled($0) }
                ))
                .toggleStyle(.switch).controlSize(.small)
                .disabled(!model.ready)
                Spacer()
                Button {
                    pendingDeleteID = model.selectedID
                    confirmDelete = true
                } label: { Image(systemName: "trash") }
                    .accessibilityLabel("Excluir item selecionado")
                    .disabled(model.selectedID == nil || model.loading)
                Button("Copiar") { useSelection(false) }
                    .keyboardShortcut(.return, modifiers: [.command])
                    .disabled(model.selectedID == nil || model.loading)
                Button("Colar") { useSelection(true) }
                    .keyboardShortcut(.return, modifiers: [])
                    .disabled(model.selectedID == nil || model.loading)
            }
            .padding(16)
            Text("Sem Acessibilidade, o item é copiado; cole com ⌘V. Esc fecha o painel.")
                .font(.caption).foregroundStyle(.secondary)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 16).padding(.bottom, 12)
        }
        .frame(minWidth: 560, minHeight: 420)
        .onAppear { searchFocused = true }
        .onChange(of: model.openSequence) { _, _ in searchFocused = true }
        .onExitCommand(perform: dismiss)
        .alert("Excluir este item do histórico?", isPresented: $confirmDelete) {
            Button("Excluir", role: .destructive) {
                if let id = pendingDeleteID { Task { await model.delete(id: id) } }
            }
            Button("Cancelar", role: .cancel) {}
        } message: {
            Text("Esta ação não apaga cópias que você fixou anteriormente.")
        }
    }

    @ViewBuilder
    private func thumbnail(_ entry: HistoryEntry) -> some View {
        if let bytes = entry.thumbnailData, let image = NSImage(data: Data(bytes)) {
            Image(nsImage: image).resizable().scaledToFit().clipShape(RoundedRectangle(cornerRadius: 5))
        } else {
            Image(systemName: entry.contentType == .image ? "photo" : "doc.text")
                .font(.system(size: 23)).foregroundStyle(.secondary)
                .accessibilityHidden(true)
        }
    }

    private func moveSelection(_ direction: MoveCommandDirection) {
        guard !model.entries.isEmpty else { return }
        let current = model.entries.firstIndex(where: { $0.id == model.selectedID }) ?? 0
        let next: Int
        switch direction {
        case .down: next = min(current + 1, model.entries.count - 1)
        case .up: next = max(current - 1, 0)
        default: return
        }
        model.selectedID = model.entries[next].id
    }
}

struct PreferencesView: View {
    @ObservedObject var model: HistoryModel
    let setShortcut: @MainActor @Sendable (HistoryShortcut) -> Void
    let requestAccessibility: @MainActor @Sendable () -> Void
    @State private var loginStatus = SMAppService.mainApp.status
    @State private var loginMessage: String?

    var body: some View {
        Form {
            Section("Inicialização") {
                Button(loginStatus == .enabled ? "Desativar início no login" : "Iniciar no login") {
                    do {
                        if SMAppService.mainApp.status == .enabled {
                            try SMAppService.mainApp.unregister()
                        } else {
                            try SMAppService.mainApp.register()
                        }
                        loginStatus = SMAppService.mainApp.status
                        loginMessage = nil
                    } catch { loginMessage = error.localizedDescription }
                }
                if loginStatus == .requiresApproval {
                    Button("Autorizar nos Ajustes do Sistema") { SMAppService.openSystemSettingsLoginItems() }
                }
                if let loginMessage { Text(loginMessage).font(.caption).foregroundStyle(.secondary) }
            }
            Section("Histórico") {
                Toggle("Ativar captura", isOn: Binding(
                    get: { model.captureEnabled }, set: { model.setCaptureEnabled($0) }
                )).disabled(!model.ready)
                Toggle("Guardar imagens", isOn: Binding(
                    get: { model.captureImages }, set: { model.setCaptureImages($0) }
                ))
                Text("Dados ficam neste computador. Cópias marcadas como sensíveis são sempre ignoradas.")
                    .font(.caption).foregroundStyle(.secondary)
            }
            Section("Teclado e colagem") {
                Picker("Abrir histórico", selection: Binding(
                    get: { model.shortcut }, set: { value in setShortcut(value) }
                )) {
                    ForEach(HistoryShortcut.allCases) { shortcut in Text(shortcut.label).tag(shortcut) }
                }
                Button("Permitir colagem via Acessibilidade", action: requestAccessibility)
                Text("Permissão usada somente para enviar ⌘V ao aplicativo escolhido. Copiar não exige essa permissão.")
                    .font(.caption).foregroundStyle(.secondary)
            }
            Section("Privacidade e limites") {
                Text("Até 256 KiB por texto e 2 MiB por PNG, com no máximo 4096 pixels por lado. OCR manual na janela principal.")
                    .font(.callout)
                Button("Abrir config.toml") { NSWorkspace.shared.open(model.configurationURL()) }
                Text("Apps ignorados, retenção e filtros adicionais usam configuração do serviço. Reconecte pelo menu após alterar.")
                    .font(.caption).foregroundStyle(.secondary)
            }
            if let message = model.message ?? model.shortcutIssue {
                Text(message).font(.caption).foregroundStyle(.secondary)
            }
        }
        .formStyle(.grouped)
        .frame(width: 480, height: 480)
        .onAppear { loginStatus = SMAppService.mainApp.status }
    }
}
