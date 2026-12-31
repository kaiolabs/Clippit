import AppKit
import ClippitDesktop
import SwiftUI

enum AIProvider: String, CaseIterable, Identifiable {
    case local = "mac-local", openai, anthropic, openrouter, gemini
    var id: String { rawValue }
    var title: String {
        switch self {
        case .local: "Local (Ollama / LM Studio / llama.cpp)"
        case .openai: "OpenAI"
        case .anthropic: "Anthropic"
        case .openrouter: "OpenRouter"
        case .gemini: "Google Gemini"
        }
    }
    var defaultModel: String {
        switch self {
        case .local: "llama3.2"
        case .openai: "gpt-4o-mini"
        case .anthropic: "claude-sonnet-4-5"
        case .openrouter: "openrouter/auto"
        case .gemini: "gemini-2.5-flash"
        }
    }
}

struct ChatMessage: Identifiable, Encodable, Sendable {
    var id = UUID()
    let role: String
    let content: String
    enum CodingKeys: String, CodingKey { case role, content }
}

@MainActor
final class AIModel: ObservableObject {
    @Published var provider: AIProvider {
        didSet {
            cancel()
            model = UserDefaults.standard.string(forKey: "aiModel.\(provider.rawValue)") ?? provider.defaultModel
            UserDefaults.standard.set(provider.rawValue, forKey: "aiProvider")
            settingsMessage = nil
        }
    }
    @Published var model: String {
        didSet { UserDefaults.standard.set(model, forKey: "aiModel.\(provider.rawValue)") }
    }
    @Published var endpoint: String {
        didSet { UserDefaults.standard.set(endpoint, forKey: "aiEndpoint") }
    }
    @Published var python: String {
        didSet { UserDefaults.standard.set(python, forKey: "aiPython") }
    }
    @Published var cloud: Bool {
        didSet {
            if !cloud { cancel() }
            UserDefaults.standard.set(cloud, forKey: "aiCloud")
        }
    }
    @Published var draft = ""
    @Published var input = ""
    @Published var action = "resumir"
    @Published private(set) var messages: [ChatMessage] = []
    @Published private(set) var output = ""
    @Published private(set) var busy = false
    @Published var error: String?
    @Published var settingsMessage: String?
    private var task: Task<Void, Never>?
    private var invocation: AIRequestProcess?
    private var generation = UUID()

    init() {
        let defaults = UserDefaults.standard
        let provider = AIProvider(rawValue: defaults.string(forKey: "aiProvider") ?? "") ?? .local
        self.provider = provider
        model = defaults.string(forKey: "aiModel.\(provider.rawValue)") ?? provider.defaultModel
        endpoint = defaults.string(forKey: "aiEndpoint") ?? "http://127.0.0.1:11434/v1"
        cloud = defaults.bool(forKey: "aiCloud")
        let candidates = ["/opt/homebrew/bin/python3", "/usr/local/bin/python3", "/usr/bin/python3"]
        python = defaults.string(forKey: "aiPython")
            ?? candidates.first(where: { FileManager.default.isExecutableFile(atPath: $0) }) ?? "/usr/bin/python3"
    }

    func saveKey(_ key: String) {
        do {
            try AIKeychain.save(key, provider: provider.rawValue)
            settingsMessage = "Chave salva no Keychain."
        } catch { settingsMessage = error.localizedDescription }
    }

    func deleteKey() {
        do {
            try AIKeychain.delete(provider: provider.rawValue)
            settingsMessage = "Chave removida do Keychain."
        } catch { settingsMessage = error.localizedDescription }
    }

    func cancel() {
        generation = UUID()
        invocation?.cancel()
        invocation = nil
        task?.cancel()
        task = nil
        busy = false
    }

    func clearChat() {
        cancel()
        messages = []
        error = nil
    }

    func send() {
        guard !busy, !draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return }
        let pending = ChatMessage(role: "user", content: draft)
        guard messages.count < 59 else {
            error = "Limite de 60 mensagens. Inicie uma nova conversa."
            return
        }
        let history = messages + [pending]
        do {
            let encoded = try JSONEncoder().encode(history)
            let values = try JSONSerialization.jsonObject(with: encoded)
            try start(["action": "chat", "messages": values]) { [weak self] response in
                self?.messages = history + [ChatMessage(role: "assistant", content: response)]
                self?.draft = ""
            }
        } catch { self.error = error.localizedDescription }
    }

    func transform() {
        guard !busy, !input.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return }
        do {
            try start(["action": action, "text": input]) { [weak self] response in self?.output = response }
        } catch { self.error = error.localizedDescription }
    }

    private func start(_ content: [String: Any], completion: @escaping @MainActor (String) -> Void) throws {
        guard provider == .local || cloud else {
            throw AIServiceError("Nuvem desligada. Ative em IA e privacidade somente se aceitar enviar o texto.")
        }
        guard python.hasPrefix("/"), FileManager.default.isExecutableFile(atPath: python) else {
            throw AIServiceError("Configure caminho absoluto de Python 3.9+ em IA e privacidade.")
        }
        let script: URL
        if let resources = Bundle.main.resourceURL,
           FileManager.default.fileExists(atPath: resources.appendingPathComponent("ai/clippit-macos-ai.py").path) {
            script = resources.appendingPathComponent("ai/clippit-macos-ai.py")
        } else {
            // Execução SwiftPM no checkout; pacote distribuído usa somente Resources.
            script = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
                .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
                .deletingLastPathComponent().appendingPathComponent("scripts/clippit-macos-ai.py")
        }
        guard FileManager.default.fileExists(atPath: script.path) else {
            throw AIServiceError("Ponte de IA ausente. Reconstrua Clippit.app.")
        }
        var request = content
        request["provider"] = provider.rawValue
        request["model"] = model
        request["endpoint"] = endpoint
        request["cloud"] = cloud
        request["key"] = provider == .local ? "" : try AIKeychain.read(provider: provider.rawValue)
        let data = try JSONSerialization.data(withJSONObject: request)
        guard data.count <= 512 * 1024 else { throw AIServiceError("Pedido acima de 512 KiB. Reduza texto ou conversa.") }
        let invocation = AIRequestProcess()
        self.invocation = invocation
        let token = UUID()
        generation = token
        let pythonURL = URL(fileURLWithPath: python)
        busy = true
        error = nil
        task = Task {
            do {
                let response = try await Task.detached {
                    try invocation.run(python: pythonURL, script: script, request: data)
                }.value
                guard generation == token, !Task.isCancelled else { return }
                struct Response: Decodable { let ok: Bool; let text: String?; let error: String? }
                let result = try JSONDecoder().decode(Response.self, from: response)
                guard result.ok, let text = result.text else {
                    throw AIServiceError(result.error ?? "Resposta inválida do backend.")
                }
                completion(text)
            } catch {
                if generation == token, !Task.isCancelled { self.error = error.localizedDescription }
            }
            if generation == token {
                busy = false
                self.invocation = nil
                task = nil
            }
        }
    }
}
