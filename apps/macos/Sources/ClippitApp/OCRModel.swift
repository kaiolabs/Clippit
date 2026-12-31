import AppKit
import ClippitDesktop
import Darwin
import SwiftUI
import UniformTypeIdentifiers

@MainActor
final class OCRModel: ObservableObject {
    @Published private(set) var text = ""
    @Published private(set) var busy = false
    @Published var message: String?
    private var capture: Process?
    private var directory: URL?
    private var timeout: Task<Void, Never>?
    private var task: Task<Void, Never>?
    private var generation = UUID()

    func chooseImage() {
        guard !busy else { return }
        let picker = NSOpenPanel()
        picker.allowedContentTypes = [.png, .jpeg, .tiff, .heic]
        picker.canChooseDirectories = false
        picker.allowsMultipleSelection = false
        picker.message = "Reconhecer texto localmente com Apple Vision. Imagem não será enviada à IA."
        guard picker.runModal() == .OK, let url = picker.url else { return }
        recognize(url)
    }

    func captureRegion() {
        guard !busy else { return }
        do {
            let directory = FileManager.default.temporaryDirectory.appendingPathComponent("clippit-screen-\(UUID())")
            try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: false,
                                                    attributes: [.posixPermissions: 0o700])
            self.directory = directory
            let image = directory.appendingPathComponent("region.png")
            let process = Process()
            process.executableURL = URL(fileURLWithPath: "/usr/sbin/screencapture")
            process.arguments = ["-i", "-x", "-t", "png", image.path]
            process.standardOutput = FileHandle.nullDevice
            process.standardError = FileHandle.nullDevice
            let token = UUID()
            generation = token
            process.terminationHandler = { [weak self] process in
                let status = process.terminationStatus
                Task { @MainActor in
                    guard let self, self.generation == token else { return }
                    self.timeout?.cancel()
                    self.capture = nil
                    self.busy = false
                    NSApp.unhide(nil)
                    NSApp.activate(ignoringOtherApps: true)
                    if status == 0, FileManager.default.fileExists(atPath: image.path) {
                        self.recognize(image, cleanup: directory)
                    } else {
                        self.cleanupDirectory()
                        self.message = "Captura cancelada ou sem permissão. Se necessário, permita Gravação de Tela nos Ajustes do Sistema."
                    }
                }
            }
            capture = process
            busy = true
            message = nil
            NSApp.hide(nil)
            try process.run()
            timeout = Task {
                try? await Task.sleep(for: .seconds(120))
                guard !Task.isCancelled, generation == token else { return }
                cancel()
                NSApp.unhide(nil)
                message = "Captura encerrada após 2 minutos."
            }
        } catch {
            cancel()
            NSApp.unhide(nil)
            message = error.localizedDescription
        }
    }

    func cancel() {
        generation = UUID()
        if let capture, capture.isRunning { kill(capture.processIdentifier, SIGKILL) }
        capture = nil
        timeout?.cancel()
        timeout = nil
        task?.cancel()
        task = nil
        busy = false
        cleanupDirectory()
    }

    private func cleanupDirectory() {
        if let directory { try? FileManager.default.removeItem(at: directory) }
        directory = nil
    }

    private func recognize(_ url: URL, cleanup: URL? = nil) {
        let token = UUID()
        generation = token
        busy = true
        text = ""
        message = nil
        task = Task {
            do {
                let recognized = try await Task.detached {
                    defer { if let cleanup { try? FileManager.default.removeItem(at: cleanup) } }
                    let file = try FileHandle(forReadingFrom: url)
                    defer { try? file.close() }
                    let data = try file.read(upToCount: 20 * 1024 * 1024 + 1) ?? Data()
                    guard data.count <= 20 * 1024 * 1024 else {
                        throw AIServiceError("Imagem acima de 20 MiB.")
                    }
                    return try ImageText.recognize(data)
                }.value
                guard generation == token, !Task.isCancelled else { return }
                text = recognized
            } catch {
                if generation == token, !Task.isCancelled { message = error.localizedDescription }
            }
            if generation == token {
                directory = nil
                busy = false
                task = nil
            }
        }
    }
}
