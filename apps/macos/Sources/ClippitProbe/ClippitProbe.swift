import ClippitIPC
import Darwin
import Foundation

@main
struct ClippitProbe {
    static func main() async {
        do {
            let client = DaemonClient()
            switch Array(CommandLine.arguments.dropFirst()) {
            case [], ["--ping"]:
                try await client.ping()
                print("daemon ready")
            case ["--history"]:
                let entries = try await client.history()
                // Diagnóstico não imprime conteúdo privado do histórico.
                print("items: \(entries.count)")
            default:
                FileHandle.standardError.write(Data("Uso: clippit-macos-probe [--ping|--history]\n".utf8))
                exit(2)
            }
        } catch {
            FileHandle.standardError.write(Data("\(error.localizedDescription)\n".utf8))
            exit(1)
        }
    }
}
