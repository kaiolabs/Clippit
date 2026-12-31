import Darwin
import Foundation

public struct AIServiceError: Error, LocalizedError, Sendable {
    public let message: String
    public init(_ message: String) { self.message = message }
    public var errorDescription: String? { message }
}

/// Uma instância por pedido. Lock protege início/cancelamento entre executor e tarefa Swift.
public final class AIRequestProcess: @unchecked Sendable {
    private let lock = NSLock()
    private var process: Process?
    private var cancelled = false

    public init() {}

    public func cancel() {
        lock.lock()
        defer { lock.unlock() }
        cancelled = true
        if let process, process.isRunning {
            // Ponte não cria filhos. SIGKILL também interrompe conexão bloqueada em leitura.
            kill(process.processIdentifier, SIGKILL)
        }
    }

    public func run(python: URL, script: URL, request: Data, timeout: TimeInterval = 300) throws -> Data {
        guard request.count <= 512 * 1024 else {
            throw AIServiceError("Conversa acima de 512 KiB. Inicie uma nova conversa.")
        }
        let child = Process()
        child.executableURL = python
        child.arguments = ["-I", "-B", script.path]
        let input = Pipe()
        let output = Pipe()
        // Backend pode encerrar antes de ler: EPIPE deve virar erro, não encerrar o aplicativo.
        guard fcntl(input.fileHandleForWriting.fileDescriptor, F_SETNOSIGPIPE, 1) == 0 else {
            throw AIServiceError("Não consegui preparar canal privado de IA.")
        }
        child.standardInput = input
        child.standardOutput = output
        child.standardError = FileHandle.nullDevice
        lock.lock()
        if cancelled {
            lock.unlock()
            throw CancellationError()
        }
        do { try child.run() } catch {
            lock.unlock()
            throw AIServiceError("Não consegui iniciar Python. Configure caminho absoluto para Python 3.9+.")
        }
        process = child
        lock.unlock()
        let deadline = DispatchWorkItem { [weak self] in self?.cancel() }
        DispatchQueue.global().asyncAfter(deadline: .now() + timeout, execute: deadline)
        defer {
            deadline.cancel()
            try? input.fileHandleForWriting.close()
            try? output.fileHandleForReading.close()
            lock.lock()
            process = nil
            lock.unlock()
        }
        // Escrita em outra fila evita deadlock se o backend recusar pedido antes de ler todo stdin.
        let writer = DispatchGroup()
        writer.enter()
        DispatchQueue.global().async {
            defer { writer.leave(); try? input.fileHandleForWriting.close() }
            try? input.fileHandleForWriting.write(contentsOf: request)
        }
        var data = Data()
        do {
            while let chunk = try output.fileHandleForReading.read(upToCount: 16 * 1024), !chunk.isEmpty {
                guard data.count + chunk.count <= 1024 * 1024 else {
                    cancel()
                    throw AIServiceError("Resposta da IA acima do limite de 1 MiB.")
                }
                data.append(chunk)
            }
        } catch {
            cancel()
            child.waitUntilExit()
            writer.wait()
            throw error
        }
        child.waitUntilExit()
        writer.wait()
        lock.lock()
        let stopped = cancelled
        lock.unlock()
        if stopped { throw AIServiceError("Pedido cancelado ou tempo limite atingido.") }
        guard child.terminationStatus == 0, !data.isEmpty else {
            throw AIServiceError("Backend de IA encerrou sem resposta. Confira Python 3.9+.")
        }
        return data
    }
}
