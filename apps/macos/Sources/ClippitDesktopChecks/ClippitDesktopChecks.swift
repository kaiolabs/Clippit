import AppKit
import ClippitDesktop
import ClippitIPC
import Darwin
import ImageIO
import UniformTypeIdentifiers

private struct CheckFailure: Error, LocalizedError {
    let message: String
    var errorDescription: String? { message }
}

private func check(_ condition: Bool, _ message: String) throws {
    if !condition { throw CheckFailure(message: message) }
}

@MainActor
private final class ClipboardCheckState {
    var snapshots: [ClipboardCapture] = []
    var source = "com.example.Editor"
}

@main
struct ClippitDesktopChecks {
    @MainActor
    static func main() async {
        do {
            try await clipboardChecks()
            try lockChecks()
            let arguments = Array(CommandLine.arguments.dropFirst())
            if arguments.count == 2, arguments[0] == "--daemon" {
                try await serviceChecks(executable: URL(fileURLWithPath: arguments[1]))
            } else if !arguments.isEmpty {
                throw CheckFailure(message: "Uso: clippit-desktop-selftest [--daemon caminho]")
            }
            print("Native checks: named pasteboard, privacy, pause/session, own copies, images and locks OK")
        } catch {
            FileHandle.standardError.write(Data("Native checks failed: \(error.localizedDescription)\n".utf8))
            exit(1)
        }
    }

    private static func options(limit: Int = 262144) throws -> CaptureOptions {
        try JSONDecoder().decode(CaptureOptions.self, from: Data("""
        {"max_text_bytes":\(limit),"max_image_bytes":2097152,"capture_images":true,"ignored_apps":["bitwarden"]}
        """.utf8))
    }

    @MainActor
    private static func clipboardChecks() async throws {
        // Nunca usa NSPasteboard.general: testes não veem nem substituem o clipboard do usuário.
        let board = NSPasteboard(name: NSPasteboard.Name("com.clippit.test.\(UUID().uuidString)"))
        defer { board.releaseGlobally() }
        let state = ClipboardCheckState()
        func write(_ text: String, marker: String? = nil) {
            let item = NSPasteboardItem()
            item.setString(text, forType: .string)
            if let marker { item.setData(Data(), forType: .init(marker)) }
            board.clearContents()
            board.writeObjects([item])
        }
        write("already copied")
        let monitor = ClipboardMonitor(
            pasteboard: board, options: try options(), sourceApp: { state.source },
            capture: { snapshot in
                state.snapshots.append(snapshot)
                return try JSONDecoder().decode(CaptureReceipt.self, from: Data(#"{"id":1,"status":"saved"}"#.utf8))
            }
        )
        monitor.setEnabled(true)
        _ = try await monitor.poll()
        try check(state.snapshots.isEmpty, "startup imported old clipboard")
        write("Olá, macOS")
        _ = try await monitor.poll()
        _ = try await monitor.poll()
        try check(state.snapshots.count == 1 && state.snapshots[0].text == "Olá, macOS", "text capture or changeCount failed")
        write("never capture", marker: "org.nspasteboard.ConcealedType")
        _ = try await monitor.poll()
        state.source = "com.bitwarden.desktop"
        write("ignored app")
        _ = try await monitor.poll()
        try check(state.snapshots.count == 1, "sensitive content crossed frontend")
        state.source = "com.example.Editor"
        monitor.setEnabled(false)
        write("paused")
        monitor.setEnabled(true)
        _ = try await monitor.poll()
        monitor.setSuspended(true)
        write("locked")
        monitor.setSuspended(false)
        _ = try await monitor.poll()
        try check(state.snapshots.count == 1, "resume imported old content")
        write("missed before focus switch")
        monitor.discardPending()
        _ = try await monitor.poll()
        try check(state.snapshots.count == 1, "focus switch misattributed pending content")
        state.source = "com.clippit.macos"
        write("app query")
        _ = try await monitor.poll()
        try check(state.snapshots.count == 1, "captured own app")
        state.source = ""
        write("unknown app")
        _ = try await monitor.poll()
        try check(state.snapshots.count == 1, "unknown source was treated as known")
        state.source = "com.example.Editor"
        monitor.configure(try options(limit: 4))
        write("too large")
        do {
            _ = try await monitor.poll()
            throw CheckFailure(message: "oversized text accepted")
        } catch ClipboardError.tooLarge {}
        monitor.configure(try options())
        let png = try imageData(type: UTType.png.identifier)
        let image = NSPasteboardItem()
        image.setData(png, forType: .png)
        board.clearContents()
        board.writeObjects([image])
        _ = try await monitor.poll()
        try check(state.snapshots.count == 2 && state.snapshots.last?.imagePNG == png, "PNG capture failed")
        let tiff = NSPasteboardItem()
        tiff.setData(try imageData(type: UTType.tiff.identifier), forType: .tiff)
        board.clearContents()
        board.writeObjects([tiff])
        _ = try await monitor.poll()
        try check(state.snapshots.count == 3 && state.snapshots.last?.imagePNG != nil, "TIFF conversion failed")
        let entry = try JSONDecoder().decode(HistoryEntry.self, from: Data("""
        {"id":1,"content_type":"Text","content_text":"own copy","timestamp":"2026-12-30T12:00:00Z"}
        """.utf8))
        try monitor.copy(entry)
        _ = try await monitor.poll()
        try check(board.string(forType: .string) == "own copy", "copy failed")
        try check(state.snapshots.count == 3, "own copy was recaptured")
    }

    private static func imageData(type: String) throws -> Data {
        let bytes = Data([UInt8(0), 80, 160, 255])
        guard let provider = CGDataProvider(data: bytes as CFData),
              let image = CGImage(
                width: 1, height: 1, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: 4,
                space: CGColorSpaceCreateDeviceRGB(),
                bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.premultipliedLast.rawValue),
                provider: provider, decode: nil, shouldInterpolate: false, intent: .defaultIntent
              )
        else { throw CheckFailure(message: "could not create image fixture") }
        let data = NSMutableData()
        guard let destination = CGImageDestinationCreateWithData(data, type as CFString, 1, nil)
        else { throw CheckFailure(message: "could not encode image fixture") }
        CGImageDestinationAddImage(destination, image, nil)
        guard CGImageDestinationFinalize(destination) else { throw CheckFailure(message: "image fixture failed") }
        return data as Data
    }

    @MainActor
    private static func lockChecks() throws {
        let root = URL(fileURLWithPath: "/tmp/clippit-native-\(UUID().uuidString)", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: root) }
        let path = root.appendingPathComponent("ipc.sock").path
        var first: ApplicationLock? = try ApplicationLock(socketPath: path)
        do {
            _ = try ApplicationLock(socketPath: path)
            throw CheckFailure(message: "second app lock succeeded")
        } catch ServiceError.alreadyRunning {}
        withExtendedLifetime(first) {}
        first = nil
        let replacement = try ApplicationLock(socketPath: path)
        withExtendedLifetime(replacement) {}
    }

    @MainActor
    private static func serviceChecks(executable: URL) async throws {
        let root = URL(fileURLWithPath: "/tmp/clippit-service-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false, attributes: [.posixPermissions: 0o700])
        defer { try? FileManager.default.removeItem(at: root) }
        let client = DaemonClient(socketPath: root.appendingPathComponent("ipc/daemon.sock").path)
        var environment = ProcessInfo.processInfo.environment
        environment["CLIPPIT_DATA_DIR"] = root.appendingPathComponent("data").path
        environment["CLIPPIT_CONFIG_DIR"] = root.appendingPathComponent("config").path
        environment["CLIPPIT_APRENDIZADO"] = root.appendingPathComponent("learning").path
        let service = DaemonProcess(executable: executable, client: client, environment: environment)
        do {
            _ = try await service.start()
            let attached = DaemonProcess(executable: executable, client: client, environment: environment)
            _ = try await attached.start()
            await attached.stop()
            try await client.ping()
            let receipt = try await client.capture(ClipboardCapture(text: "Native IPC fixture"))
            try check(receipt.status == .saved, "native ingest failed")
            let results = try await client.search("Native IPC fixture")
            try check(results.count == 1, "search did not find captured item")
            guard let id = receipt.id else { throw CheckFailure(message: "missing saved ID") }
            let full = try await client.entry(id: id)
            try check(full.contentText == "Native IPC fixture", "get entry failed")
            let protected = try await client.capture(ClipboardCapture(text: "never persist", sensitive: true))
            try check(protected.status == .ignored, "daemon accepted marked content")
            let png = try imageData(type: UTType.png.identifier)
            let image = try await client.capture(ClipboardCapture(text: nil, imagePNG: png))
            guard let imageID = image.id else { throw CheckFailure(message: "image ingest failed") }
            let imageEntry = try await client.entry(id: imageID)
            try check(imageEntry.contentType == .image && imageEntry.contentData == Array(png), "image round trip failed")
            try await client.delete(id: id)
            try await client.delete(id: imageID)
            let remaining = try await client.history()
            try check(remaining.isEmpty, "delete did not remove captured items")
            await withTaskGroup(of: Void.self) { group in
                group.addTask { await service.stop() }
                group.addTask { await service.stop() }
            }
        } catch {
            await service.stop()
            throw error
        }
        print("Native lifecycle: owned daemon, capture, search, image round trip, delete and shutdown OK")
    }
}
