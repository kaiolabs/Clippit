import AppKit
import ClippitDesktop
import SwiftUI

@MainActor
final class LauncherModel: ObservableObject {
    @Published var query = "" { didSet { searchFiles() } }
    @Published private(set) var applications: [LauncherItem] = []
    @Published private(set) var files: [LauncherItem] = []
    @Published private(set) var folders: [URL]
    @Published var message: String?
    @Published private(set) var loading = false
    private var catalogTask: Task<Void, Never>?
    private var metadata: NSMetadataQuery?
    private var observer: NSObjectProtocol?
    private var debounce: Task<Void, Never>?
    private var fileGeneration = UUID()

    init() {
        folders = (UserDefaults.standard.stringArray(forKey: "launcherFolders") ?? [])
            .map { URL(fileURLWithPath: $0, isDirectory: true) }
    }

    var filteredApplications: [LauncherItem] {
        Array(LauncherCatalog.matching(applications, query: query).prefix(80))
    }

    func reload() {
        catalogTask?.cancel()
        loading = true
        let roots = [URL(fileURLWithPath: "/Applications", isDirectory: true),
                     URL(fileURLWithPath: "/System/Applications", isDirectory: true),
                     FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Applications")]
        catalogTask = Task {
            let worker = Task.detached { LauncherCatalog.applications(in: roots) }
            let items = await withTaskCancellationHandler { await worker.value } onCancel: { worker.cancel() }
            guard !Task.isCancelled else { return }
            applications = items
            loading = false
        }
    }

    func chooseFolder() {
        let picker = NSOpenPanel()
        picker.canChooseFiles = false
        picker.canChooseDirectories = true
        picker.allowsMultipleSelection = true
        picker.message = "Buscar nomes de arquivos somente nestas pastas. Conteúdo não será lido nem enviado à IA."
        guard picker.runModal() == .OK else { return }
        for url in picker.urls where !folders.contains(url) { folders.append(url) }
        saveFolders()
    }

    func removeFolder(_ url: URL) {
        folders.removeAll { $0 == url }
        saveFolders()
    }

    private func saveFolders() {
        UserDefaults.standard.set(folders.map(\.path), forKey: "launcherFolders")
        searchFiles()
    }

    func open(_ item: LauncherItem) {
        if !NSWorkspace.shared.open(item.url) { message = "Não consegui abrir \(item.name)." }
    }

    func stop() {
        debounce?.cancel()
        catalogTask?.cancel()
        stopMetadata()
        files = []
    }

    private func stopMetadata() {
        fileGeneration = UUID()
        metadata?.stop()
        metadata = nil
        if let observer { NotificationCenter.default.removeObserver(observer) }
        observer = nil
    }

    func searchFiles() {
        debounce?.cancel()
        stopMetadata()
        files = []
        let term = query.trimmingCharacters(in: .whitespacesAndNewlines)
        guard term.count >= 2, !folders.isEmpty else { return }
        let token = fileGeneration
        debounce = Task {
            try? await Task.sleep(for: .milliseconds(180))
            guard !Task.isCancelled else { return }
            let search = NSMetadataQuery()
            search.searchScopes = folders.map(\.path)
            // Argumento de formato é literal: nomes não viram expressão Spotlight.
            search.predicate = NSPredicate(format: "%K CONTAINS[cd] %@", NSMetadataItemFSNameKey, term)
            metadata = search
            observer = NotificationCenter.default.addObserver(
                forName: .NSMetadataQueryDidFinishGathering, object: search, queue: .main
            ) { [weak self] _ in
                Task { @MainActor in self?.collectFiles(token: token) }
            }
            if !search.start() { message = "Spotlight indisponível. Confira indexação das pastas escolhidas." }
        }
    }

    private func collectFiles(token: UUID) {
        guard token == fileGeneration, let search = metadata else { return }
        search.disableUpdates()
        defer { stopMetadata() }
        var found: [LauncherItem] = []
        for index in 0..<search.resultCount {
            guard let item = search.result(at: index) as? NSMetadataItem,
                  let path = item.value(forAttribute: NSMetadataItemPathKey) as? String else { continue }
            let url = URL(fileURLWithPath: path).standardizedFileURL
            // Defesa adicional contra resultados fora do escopo e links para outras pastas.
            let resolved = url.resolvingSymlinksInPath().path
            guard folders.contains(where: {
                let root = $0.resolvingSymlinksInPath().path
                return resolved.hasPrefix(root == "/" ? "/" : root + "/")
            }), !url.pathComponents.contains(where: { $0.hasPrefix(".") }),
            !url.pathComponents.contains(where: { $0.lowercased().hasSuffix(".app") }) else { continue }
            found.append(LauncherItem(url: url, name: url.lastPathComponent))
            if found.count == 80 { break }
        }
        files = found.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }
}
