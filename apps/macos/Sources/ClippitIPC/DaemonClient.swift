import Darwin
import Foundation

public enum IPCError: Error, Equatable, LocalizedError {
    case invalidPath, invalidPage, unavailable, untrustedPeer, timedOut
    case connectionClosed, responseTooLarge, requestTooLarge, invalidResponse
    case system(Int32)
    case server(String)

    public var errorDescription: String? {
        switch self {
        case .invalidPath: "Caminho do socket inválido ou longo demais."
        case .invalidPage: "Página do histórico inválida."
        case .unavailable: "Serviço Clippit indisponível."
        case .untrustedPeer: "Não consegui verificar o usuário do serviço; não enviei dados."
        case .timedOut: "Tempo de comunicação com o serviço esgotado."
        case .connectionClosed: "Serviço encerrou conexão sem resposta completa."
        case .responseTooLarge: "Resposta do serviço excedeu limite."
        case .requestTooLarge: "Cópia acima do limite de tamanho."
        case .invalidResponse: "Resposta inválida do serviço."
        case let .system(code): "Falha de comunicação local (\(code))."
        case let .server(message): message
        }
    }
}

public struct DaemonClient: Sendable {
    public let socketPath: String
    public let timeout: TimeInterval
    public let responseLimit: Int

    public init(
        socketPath: String? = nil,
        timeout: TimeInterval = 10,
        responseLimit: Int = 32 * 1024 * 1024
    ) {
        self.socketPath = socketPath
            ?? ProcessInfo.processInfo.environment["CLIPPIT_IPC_PATH"]
            ?? "/tmp/clippit-\(geteuid())/ipc.sock"
        self.timeout = timeout
        self.responseLimit = responseLimit
    }

    public func ping() async throws {
        guard case .pong = try await request(.ping) else { throw IPCError.invalidResponse }
    }

    public func history(limit: Int = 50, offset: Int = 0) async throws -> [HistoryEntry] {
        guard (1...1000).contains(limit), offset >= 0 else { throw IPCError.invalidPage }
        guard case let .history(entries) = try await request(.history(limit: limit, offset: offset))
        else { throw IPCError.invalidResponse }
        return entries
    }

    public func search(_ query: String, limit: Int = 50) async throws -> [HistoryEntry] {
        guard (1...1000).contains(limit), query.utf8.count <= 4096 else { throw IPCError.invalidPage }
        guard case let .history(entries) = try await request(.search(query: query, limit: limit))
        else { throw IPCError.invalidResponse }
        return entries
    }

    public func entry(id: Int64) async throws -> HistoryEntry {
        guard id > 0 else { throw IPCError.invalidPage }
        guard case let .entry(entry) = try await request(.entry(id: id)) else { throw IPCError.invalidResponse }
        return entry
    }

    public func delete(id: Int64) async throws {
        guard id > 0 else { throw IPCError.invalidPage }
        guard case .ok = try await request(.delete(id: id)) else { throw IPCError.invalidResponse }
    }

    public func captureOptions() async throws -> CaptureOptions {
        guard case let .options(options) = try await request(.options) else { throw IPCError.invalidResponse }
        guard (1...262144).contains(options.maxTextBytes), (0...2097152).contains(options.maxImageBytes)
        else { throw IPCError.invalidResponse }
        return options
    }

    public func capture(_ capture: ClipboardCapture) async throws -> CaptureReceipt {
        guard (capture.text?.utf8.count ?? 0) <= 262144, (capture.imagePNG?.count ?? 0) <= 2097152
        else { throw IPCError.requestTooLarge }
        guard case let .receipt(receipt) = try await request(.capture(capture)) else { throw IPCError.invalidResponse }
        return receipt
    }

    private func request(_ request: Request) async throws -> Response {
        // BSD socket I/O nunca ocupa o MainActor da futura interface.
        try await Task.detached { try exchange(request) }.value
    }

    func exchange(_ request: Request, expectedUID: uid_t = geteuid()) throws -> Response {
        let bytes = Array(socketPath.utf8) + [UInt8(0)]
        var address = sockaddr_un()
        guard socketPath.hasPrefix("/"), !socketPath.utf8.contains(0),
              bytes.count <= MemoryLayout.size(ofValue: address.sun_path)
        else { throw IPCError.invalidPath }
        guard timeout.isFinite, timeout > 0, responseLimit > 0 else {
            throw IPCError.invalidResponse
        }
        address.sun_family = sa_family_t(AF_UNIX)
        address.sun_len = UInt8(MemoryLayout<sockaddr_un>.size)
        withUnsafeMutableBytes(of: &address.sun_path) { $0.copyBytes(from: bytes) }

        let fd = Darwin.socket(AF_UNIX, SOCK_STREAM, 0)
        guard fd >= 0 else { throw IPCError.system(errno) }
        defer { Darwin.close(fd) }
        var noSignal: Int32 = 1
        guard fcntl(fd, F_SETFD, FD_CLOEXEC) == 0,
              fcntl(fd, F_SETFL, O_NONBLOCK) == 0,
              setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &noSignal, socklen_t(MemoryLayout<Int32>.size)) == 0
        else { throw IPCError.system(errno) }

        let deadline = ProcessInfo.processInfo.systemUptime + timeout
        let connected = withUnsafePointer(to: &address) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
                Darwin.connect(fd, $0, socklen_t(MemoryLayout<sockaddr_un>.size))
            }
        }
        if connected != 0 {
            guard errno == EINPROGRESS || errno == EAGAIN || errno == EINTR else {
                throw IPCError.unavailable
            }
            try wait(fd, for: Int16(POLLOUT), until: deadline)
            var error: Int32 = 0
            var size = socklen_t(MemoryLayout<Int32>.size)
            guard getsockopt(fd, SOL_SOCKET, SO_ERROR, &error, &size) == 0, error == 0 else {
                throw IPCError.unavailable
            }
        }

        var uid: uid_t = 0
        var gid: gid_t = 0
        guard getpeereid(fd, &uid, &gid) == 0, uid == expectedUID else {
            throw IPCError.untrustedPeer
        }
        var payload = try JSONEncoder().encode(request)
        payload.append(0x0A)
        guard payload.count <= 4 * 1024 * 1024 else { throw IPCError.requestTooLarge }
        try payload.withUnsafeBytes { buffer in
            var sent = 0
            while sent < buffer.count {
                try wait(fd, for: Int16(POLLOUT), until: deadline)
                let count = Darwin.send(fd, buffer.baseAddress!.advanced(by: sent), buffer.count - sent, 0)
                if count < 0 {
                    if errno == EAGAIN || errno == EINTR { continue }
                    throw IPCError.system(errno)
                }
                guard count > 0 else { throw IPCError.connectionClosed }
                sent += count
            }
        }
        var response = Data()
        var buffer = [UInt8](repeating: 0, count: 4096)
        while true {
            try wait(fd, for: Int16(POLLIN), until: deadline)
            let count = Darwin.recv(fd, &buffer, buffer.count, 0)
            if count < 0 {
                if errno == EAGAIN || errno == EINTR { continue }
                throw IPCError.system(errno)
            }
            guard count > 0 else { throw IPCError.connectionClosed }
            let chunk = buffer.prefix(count)
            let line = chunk.prefix(while: { $0 != 0x0A })
            guard line.count <= responseLimit - response.count else { throw IPCError.responseTooLarge }
            response.append(contentsOf: line)
            if line.count < chunk.count {
                guard let decoded = try? JSONDecoder().decode(Response.self, from: response) else {
                    throw IPCError.invalidResponse
                }
                if case let .failure(message) = decoded { throw IPCError.server(message) }
                return decoded
            }
        }
    }

    private func wait(_ fd: Int32, for events: Int16, until deadline: TimeInterval) throws {
        while true {
            let remaining = deadline - ProcessInfo.processInfo.systemUptime
            guard remaining > 0 else { throw IPCError.timedOut }
            var descriptor = pollfd(fd: fd, events: events, revents: 0)
            let milliseconds = Int32(min(remaining * 1000 + 1, Double(Int32.max)))
            let result = Darwin.poll(&descriptor, 1, milliseconds)
            if result < 0 {
                if errno == EINTR { continue }
                throw IPCError.system(errno)
            }
            guard result > 0 else { throw IPCError.timedOut }
            guard descriptor.revents & Int16(POLLNVAL) == 0 else { throw IPCError.connectionClosed }
            return
        }
    }
}
