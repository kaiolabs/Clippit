import AppKit
import ClippitIPC
import Darwin

public enum ServiceError: Error, LocalizedError {
    case missingExecutable, startupFailed, alreadyRunning, unsafeDirectory
    public var errorDescription: String? {
        switch self {
        case .missingExecutable: "Serviço não encontrado no pacote. Gere Clippit.app com scripts/build-macos.py."
        case .startupFailed: "Serviço não iniciou. Confira permissões e tente reiniciar pelo menu."
        case .alreadyRunning: "Outra instância do Clippit já está aberta."
        case .unsafeDirectory: "Pasta de execução insegura; não iniciei captura."
        }
    }
}

@MainActor
public final class ApplicationLock {
    private let fd: Int32

    public init(socketPath: String) throws {
        let directory = URL(fileURLWithPath: socketPath).deletingLastPathComponent()
        let manager = FileManager.default
        if !manager.fileExists(atPath: directory.path) {
            try manager.createDirectory(at: directory, withIntermediateDirectories: false, attributes: [.posixPermissions: 0o700])
        }
        var metadata = stat()
        guard lstat(directory.path, &metadata) == 0,
              metadata.st_mode & S_IFMT == S_IFDIR,
              metadata.st_uid == geteuid(), metadata.st_mode & 0o077 == 0
        else { throw ServiceError.unsafeDirectory }
        let path = directory.appendingPathComponent("app.lock").path
        let fd = Darwin.open(path, O_RDWR | O_CREAT | O_NOFOLLOW | O_CLOEXEC, mode_t(0o600))
        guard fd >= 0 else { throw ServiceError.unsafeDirectory }
        guard fstat(fd, &metadata) == 0, metadata.st_uid == geteuid(),
              metadata.st_mode & S_IFMT == S_IFREG, metadata.st_mode & 0o077 == 0
        else { close(fd); throw ServiceError.unsafeDirectory }
        guard flock(fd, LOCK_EX | LOCK_NB) == 0 else { close(fd); throw ServiceError.alreadyRunning }
        self.fd = fd
    }

    deinit { close(fd) }
}

@MainActor
public final class DaemonProcess {
    private var process: Process?
    private var shutdown: Task<Void, Never>?
    private let executable: URL?
    private let environment: [String: String]
    public let client: DaemonClient

    public init(
        executable: URL? = nil, client: DaemonClient = DaemonClient(),
        environment: [String: String] = ProcessInfo.processInfo.environment
    ) {
        self.client = client
        self.executable = executable ?? Bundle.main.url(forAuxiliaryExecutable: "clippit-daemon")
        self.environment = environment
    }

    public func start() async throws -> CaptureOptions {
        guard shutdown == nil else { throw ServiceError.startupFailed }
        let quick = DaemonClient(socketPath: client.socketPath, timeout: 0.5)
        if (try? await quick.ping()) != nil {
            return try await client.captureOptions()
        }
        guard process?.isRunning != true else { throw ServiceError.startupFailed }
        guard let executable else { throw ServiceError.missingExecutable }
        let child = Process()
        child.executableURL = executable
        child.environment = environment.merging(["CLIPPIT_IPC_PATH": client.socketPath]) { _, new in new }
        child.standardOutput = FileHandle.nullDevice
        child.standardError = FileHandle.nullDevice
        try child.run()
        process = child
        for _ in 0..<40 {
            guard child.isRunning else { process = nil; throw ServiceError.startupFailed }
            if (try? await quick.ping()) != nil { return try await client.captureOptions() }
            try await Task.sleep(for: .milliseconds(100))
        }
        await stop()
        throw ServiceError.startupFailed
    }

    public func stop() async {
        if let shutdown { await shutdown.value; return }
        guard let child = process else { return }
        let task = Task { @MainActor in
            if child.isRunning {
                child.terminate()
                for _ in 0..<200 {
                    if !child.isRunning { break }
                    try? await Task.sleep(for: .milliseconds(50))
                }
                if child.isRunning { kill(child.processIdentifier, SIGKILL) }
            }
            // Só aguardamos filho que nós iniciamos; daemon externo nunca é encerrado.
            await Task.detached { child.waitUntilExit() }.value
        }
        shutdown = task
        await task.value
        process = nil
        shutdown = nil
    }
}
