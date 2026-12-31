import AppKit
import ClippitDesktop
import ClippitIPC
import SwiftUI

@MainActor
final class HistoryModel: ObservableObject {
    @Published var entries: [HistoryEntry] = []
    @Published var query = ""
    @Published var selectedID: Int64?
    @Published var message: String?
    @Published var shortcutIssue: String?
    @Published var loading = false
    @Published private(set) var canLoadMore = false
    @Published var ready = false
    @Published private(set) var captureEnabled: Bool
    @Published private(set) var captureImages: Bool
    @Published var shortcut: HistoryShortcut
    @Published var openSequence = 0
    var panelOpen = false
    var sessionActive = true
    var awake = true
    var locked = false
    var onSuspend: (() -> Void)?
    var monitor: ClipboardMonitor?
    let service = DaemonProcess()
    private var refreshTask: Task<Void, Never>?
    private var revision = 0
    private var connecting = false
    private(set) var sessionGeneration = 0
    private let defaults = UserDefaults.standard

    init() {
        captureEnabled = UserDefaults.standard.bool(forKey: "captureEnabled")
        captureImages = UserDefaults.standard.object(forKey: "captureImages") as? Bool ?? true
        shortcut = HistoryShortcut(rawValue: UserDefaults.standard.string(forKey: "historyShortcut") ?? "") ?? .controlOptionC
    }

    var allowed: Bool { sessionActive && awake && !locked }

    func connect() async {
        guard !connecting else { return }
        connecting = true
        defer { connecting = false }
        do {
            let options = try await service.start()
            if let monitor {
                monitor.configure(options)
            } else {
                let client = service.client
                monitor = ClipboardMonitor(
                    pasteboard: .general,
                    options: options,
                    sourceApp: { NSWorkspace.shared.frontmostApplication?.bundleIdentifier ?? "" },
                    capture: { try await client.capture($0) }
                )
            }
            monitor?.captureImages = captureImages
            monitor?.setEnabled(captureEnabled)
            monitor?.setSuspended(!allowed)
            ready = true
            message = nil
            refresh()
        } catch {
            ready = false
            monitor?.setEnabled(false)
            message = error.localizedDescription
            await service.stop()
        }
    }

    func setCaptureEnabled(_ value: Bool) {
        captureEnabled = value
        defaults.set(value, forKey: "captureEnabled")
        monitor?.setEnabled(value && ready)
    }

    func setCaptureImages(_ value: Bool) {
        captureImages = value
        defaults.set(value, forKey: "captureImages")
        monitor?.captureImages = value
        monitor?.discardPending()
    }

    func saveShortcut(_ value: HistoryShortcut) {
        shortcut = value
        defaults.set(value.rawValue, forKey: "historyShortcut")
    }

    func updateSession() {
        sessionGeneration &+= 1
        monitor?.setSuspended(!allowed)
        revision &+= 1
        refreshTask?.cancel()
        if !allowed {
            entries = []
            canLoadMore = false
            selectedID = nil
            panelOpen = false
            onSuspend?()
        }
    }

    func poll() async {
        guard ready else { return }
        do {
            if let receipt = try await monitor?.poll() {
                if receipt.status != .ignored { message = nil }
                if receipt.status == .saved && panelOpen { refresh() }
            }
        } catch let error as ClipboardError {
            message = error.localizedDescription
        } catch IPCError.requestTooLarge {
            message = "Cópia acima do limite de tamanho; não foi guardada."
        } catch IPCError.server {
            message = "Cópia recusada pelo serviço; confira limites e espaço em disco."
        } catch {
            ready = false
            monitor?.setEnabled(false)
            message = "Captura parada: serviço indisponível. Use “Reconectar serviço” no menu."
        }
    }

    func refresh(debounce: Bool = false) {
        revision &+= 1
        let expected = revision
        let search = query
        refreshTask?.cancel()
        guard ready, allowed, panelOpen else { loading = false; return }
        loading = true
        let client = service.client
        refreshTask = Task {
            do {
                if debounce { try await Task.sleep(for: .milliseconds(180)) }
                try Task.checkCancellation()
                let result = search.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                    ? try await client.history(limit: 100)
                    : try await client.search(search, limit: 100)
                guard !Task.isCancelled, expected == revision, allowed, panelOpen else { return }
                entries = result
                canLoadMore = search.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && result.count == 100
                if !result.contains(where: { $0.id == selectedID }) { selectedID = result.first?.id }
                loading = false
            } catch is CancellationError {
                return
            } catch {
                guard expected == revision else { return }
                loading = false
                message = error.localizedDescription
            }
        }
    }

    func loadMore() {
        guard ready, allowed, panelOpen, canLoadMore, !loading else { return }
        let expected = revision
        let offset = entries.count
        loading = true
        refreshTask = Task {
            do {
                let page = try await service.client.history(limit: 100, offset: offset)
                guard !Task.isCancelled, revision == expected, panelOpen, allowed else { return }
                let existing = Set(entries.map(\.id))
                entries.append(contentsOf: page.filter { !existing.contains($0.id) })
                canLoadMore = page.count == 100
                loading = false
            } catch {
                guard revision == expected else { return }
                loading = false
                message = error.localizedDescription
            }
        }
    }

    func delete(id: Int64) async {
        guard ready, allowed else { return }
        do {
            try await service.client.delete(id: id)
            refresh()
        } catch { message = error.localizedDescription }
    }

    func configurationURL() -> URL {
        let root = ProcessInfo.processInfo.environment["CLIPPIT_CONFIG_DIR"].map { URL(fileURLWithPath: $0) }
            ?? FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
                .appendingPathComponent("clippit", isDirectory: true)
        return root.appendingPathComponent("config.toml")
    }

    func stop() async {
        ready = false
        monitor?.setEnabled(false)
        refreshTask?.cancel()
        await service.stop()
    }
}
