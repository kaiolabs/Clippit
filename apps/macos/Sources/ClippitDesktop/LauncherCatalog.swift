import Foundation

public struct LauncherItem: Identifiable, Hashable, Sendable {
    public var id: String { url.path }
    public let url: URL
    public let name: String

    public init(url: URL, name: String) {
        self.url = url
        self.name = name
    }
}

public enum LauncherCatalog {
    public static func applications(in roots: [URL]) -> [LauncherItem] {
        var items: [LauncherItem] = []
        var seen = Set<String>()
        for root in roots {
            guard let entries = FileManager.default.enumerator(
                at: root, includingPropertiesForKeys: [.isDirectoryKey],
                options: [.skipsHiddenFiles, .skipsPackageDescendants]
            ) else { continue }
            for case let url as URL in entries {
                if Task.isCancelled { return [] }
                guard url.pathExtension.lowercased() == "app",
                      (try? url.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) == true,
                      seen.insert(url.resolvingSymlinksInPath().path).inserted else { continue }
                let name = (Bundle(url: url)?.object(forInfoDictionaryKey: "CFBundleDisplayName") as? String)
                    ?? url.deletingPathExtension().lastPathComponent
                items.append(LauncherItem(url: url, name: name))
            }
        }
        return items.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }

    public static func matching(_ items: [LauncherItem], query: String) -> [LauncherItem] {
        let query = query.trimmingCharacters(in: .whitespacesAndNewlines)
        return items.filter { query.isEmpty || $0.name.localizedStandardContains(query) }
            .sorted {
                let left = $0.name.lowercased().hasPrefix(query.lowercased())
                let right = $1.name.lowercased().hasPrefix(query.lowercased())
                if left != right { return left }
                return $0.name.localizedStandardCompare($1.name) == .orderedAscending
            }
    }
}
