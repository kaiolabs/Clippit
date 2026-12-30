import Darwin
import Foundation
import XCTest
@testable import ClippitIPC

@MainActor
final class DaemonClientTests: XCTestCase {
    private func fixture(_ key: String) throws -> Data {
        let url = try XCTUnwrap(Bundle.module.url(
            forResource: "ipc-contract", withExtension: "json", subdirectory: "Fixtures"
        ))
        let values = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? [String: Any])
        return try JSONSerialization.data(
            withJSONObject: XCTUnwrap(values[key]), options: [.fragmentsAllowed, .sortedKeys]
        )
    }

    func testRequestsMatchRustContract() throws {
        let encoder = JSONEncoder()
        encoder.outputFormatting = .sortedKeys
        XCTAssertEqual(try encoder.encode(Request.ping), try fixture("ping_request"))
        XCTAssertEqual(
            try encoder.encode(Request.history(limit: 50, offset: 0)),
            try fixture("history_request")
        )
        XCTAssertEqual(
            try encoder.encode(Request.capture(ClipboardCapture(text: "Native contract fixture", sourceApp: "com.example.Editor"))),
            try fixture("capture_request")
        )
    }

    func testCaptureAndOptionsResponsesMatchRustContract() throws {
        guard case let .receipt(receipt) = try JSONDecoder().decode(Response.self, from: fixture("capture_response"))
        else { return XCTFail("Expected capture result") }
        XCTAssertEqual(receipt.id, 8)
        XCTAssertEqual(receipt.status, .saved)
        guard case let .options(options) = try JSONDecoder().decode(Response.self, from: fixture("options_response"))
        else { return XCTFail("Expected capture options") }
        XCTAssertEqual(options.maxImageBytes, 2097152)
        XCTAssertEqual(options.ignoredApps, ["bitwarden"])
    }

    func testHistoryResponseMatchesRustContract() throws {
        guard case let .history(entries) = try JSONDecoder().decode(
            Response.self, from: fixture("history_response")
        ) else { return XCTFail("Expected history") }
        XCTAssertEqual(entries.count, 1)
        XCTAssertEqual(entries[0].id, 7)
        XCTAssertEqual(entries[0].contentType, .text)
        XCTAssertEqual(entries[0].contentText, "Texto de teste — não é dado do usuário")
    }

    func testPingOverRealSocket() async throws {
        let server = try StubServer.start(response: fixture("ping_response"))
        try await DaemonClient(socketPath: server.path).ping()
        let received = await server.request.value
        XCTAssertEqual(received, Data("\"Ping\"\n".utf8))
    }

    func testHistoryOverRealSocket() async throws {
        let server = try StubServer.start(response: fixture("history_response"))
        let entries = try await DaemonClient(socketPath: server.path).history()
        XCTAssertEqual(entries.first?.id, 7)
        _ = await server.request.value
    }

    func testUntrustedPeerReceivesNoData() async throws {
        let server = try StubServer.start(response: Data("\"Pong\"".utf8))
        XCTAssertThrowsError(try DaemonClient(socketPath: server.path).exchange(
            .ping, expectedUID: geteuid() &+ 1
        )) {
            XCTAssertEqual($0 as? IPCError, .untrustedPeer)
        }
        let received = await server.request.value
        XCTAssertTrue(received.isEmpty)
    }

    func testSilentServerTimesOut() async throws {
        let server = try StubServer.start(response: Data("\"Pong\"".utf8), delay: .milliseconds(300))
        do {
            try await DaemonClient(socketPath: server.path, timeout: 0.05).ping()
            XCTFail("Expected timeout")
        } catch {
            XCTAssertEqual(error as? IPCError, .timedOut)
        }
        _ = await server.request.value
    }

    func testInvalidAndOversizedResponsesAreRejected() async throws {
        for (response, limit, expected) in [
            (Data("not JSON".utf8), 100, IPCError.invalidResponse),
            (Data(repeating: 0x61, count: 100), 16, IPCError.responseTooLarge),
        ] {
            let server = try StubServer.start(response: response)
            do {
                try await DaemonClient(socketPath: server.path, responseLimit: limit).ping()
                XCTFail("Expected rejection")
            } catch {
                XCTAssertEqual(error as? IPCError, expected)
            }
            _ = await server.request.value
        }
    }

    func testServerErrorIsReported() async throws {
        let server = try StubServer.start(response: fixture("error_response"))
        do {
            try await DaemonClient(socketPath: server.path).ping()
            XCTFail("Expected server failure")
        } catch {
            XCTAssertEqual(error as? IPCError, .server("test failure"))
        }
        _ = await server.request.value
    }

    func testExactResponseLimitAlsoWorksWithSeparateNewline() async throws {
        for splitNewline in [false, true] {
            let response = try fixture("ping_response")
            let server = try StubServer.start(response: response, splitNewline: splitNewline)
            try await DaemonClient(socketPath: server.path, responseLimit: response.count).ping()
            _ = await server.request.value
        }
    }

    func testInvalidPathsFailBeforeConnecting() async throws {
        for path in ["relative.sock", "/tmp/a\0b", "/" + String(repeating: "a", count: 104)] {
            do {
                try await DaemonClient(socketPath: path).ping()
                XCTFail("Expected invalid path")
            } catch {
                XCTAssertEqual(error as? IPCError, .invalidPath)
            }
        }
    }

    func testInvalidPageFailsBeforeConnecting() async throws {
        do {
            _ = try await DaemonClient(socketPath: "/does/not/exist").history(limit: 0)
            XCTFail("Expected invalid page")
        } catch {
            XCTAssertEqual(error as? IPCError, .invalidPage)
        }
    }
}

private struct StubServer: Sendable {
    let path: String
    let request: Task<Data, Never>

    static func start(
        response: Data, delay: Duration = .zero, splitNewline: Bool = false
    ) throws -> Self {
        let path = "/tmp/clippit-swift-\(UUID().uuidString).sock"
        var address = sockaddr_un()
        address.sun_family = sa_family_t(AF_UNIX)
        address.sun_len = UInt8(MemoryLayout<sockaddr_un>.size)
        withUnsafeMutableBytes(of: &address.sun_path) {
            $0.copyBytes(from: Array(path.utf8) + [UInt8(0)])
        }
        let fd = socket(AF_UNIX, SOCK_STREAM, 0)
        guard fd >= 0 else { throw IPCError.system(errno) }
        let result = withUnsafePointer(to: &address) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
                bind(fd, $0, socklen_t(MemoryLayout<sockaddr_un>.size))
            }
        }
        guard result == 0, listen(fd, 1) == 0 else {
            let error = errno
            close(fd)
            unlink(path)
            throw IPCError.system(error)
        }
        let request = Task.detached {
            defer { close(fd); unlink(path) }
            let client = accept(fd, nil, nil)
            guard client >= 0 else { return Data() }
            defer { close(client) }
            var noSignal: Int32 = 1
            _ = setsockopt(client, SOL_SOCKET, SO_NOSIGPIPE, &noSignal, socklen_t(MemoryLayout<Int32>.size))
            var received = Data()
            var buffer = [UInt8](repeating: 0, count: 1024)
            while !received.contains(0x0A) {
                let count = recv(client, &buffer, buffer.count, 0)
                guard count > 0 else { return received }
                received.append(contentsOf: buffer.prefix(count))
            }
            try? await Task.sleep(for: delay)
            var framed = response
            if !splitNewline { framed.append(0x0A) }
            framed.withUnsafeBytes { bytes in
                _ = send(client, bytes.baseAddress!, bytes.count, 0)
            }
            if splitNewline {
                try? await Task.sleep(for: .milliseconds(10))
                var newline: UInt8 = 0x0A
                _ = send(client, &newline, 1, 0)
            }
            return received
        }
        return Self(path: path, request: request)
    }
}
