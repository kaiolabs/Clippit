import Foundation
import Security

public enum AIKeychain {
    private static func query(provider: String) -> [String: Any] {
        [kSecClass as String: kSecClassGenericPassword,
         kSecAttrService as String: "com.clippit.macos.ai",
         kSecAttrAccount as String: provider]
    }

    public static func read(provider: String) throws -> String {
        var query = query(provider: provider)
        query[kSecReturnData as String] = true
        query[kSecMatchLimit as String] = kSecMatchLimitOne
        var value: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &value)
        if status == errSecItemNotFound { return "" }
        guard status == errSecSuccess, let data = value as? Data, let key = String(data: data, encoding: .utf8) else {
            throw AIServiceError("Keychain não liberou a chave (\(status)).")
        }
        return key
    }

    public static func save(_ key: String, provider: String) throws {
        let key = key.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !key.isEmpty, key.utf8.count <= 4096, !key.contains(where: { $0.isNewline || $0 == "\0" }) else {
            throw AIServiceError("Chave vazia ou inválida.")
        }
        let query = query(provider: provider)
        let values = [kSecValueData as String: Data(key.utf8)]
        var status = SecItemUpdate(query as CFDictionary, values as CFDictionary)
        if status == errSecItemNotFound {
            var new = query.merging(values) { _, value in value }
            new[kSecAttrAccessible as String] = kSecAttrAccessibleWhenUnlockedThisDeviceOnly
            status = SecItemAdd(new as CFDictionary, nil)
        }
        guard status == errSecSuccess else { throw AIServiceError("Não consegui salvar no Keychain (\(status)).") }
    }

    public static func delete(provider: String) throws {
        let status = SecItemDelete(query(provider: provider) as CFDictionary)
        guard status == errSecSuccess || status == errSecItemNotFound else {
            throw AIServiceError("Não consegui remover chave do Keychain (\(status)).")
        }
    }
}
