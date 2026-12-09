import Foundation

/// Stremio's streaming server (`server.js`, the one the official desktop app
/// runs) with the Node.js inside the app (Contents/Resources/server). When
/// one already answers on 11470 (Stremio open), that one is used.
final class StreamingServer {
    static let port = 11470
    static let url = "http://127.0.0.1:\(port)"

    private var process: Process?

    /// Starts it if needed, then calls `ready` on the main queue (also when
    /// it could not start: the Web UI shows the server as offline).
    func start(ready: @escaping () -> Void) {
        DispatchQueue.global(qos: .userInitiated).async {
            if !Self.answers() {
                self.launch()
                let until = Date().addingTimeInterval(20)
                while Date() < until, !Self.answers() {
                    Thread.sleep(forTimeInterval: 0.2)
                }
            }
            DispatchQueue.main.async(execute: ready)
        }
    }

    func stop() {
        if let process, process.isRunning { process.terminate() }
        process = nil
    }

    private func launch() {
        let environment = ProcessInfo.processInfo.environment
        let resources = Bundle.main.resourceURL?.appendingPathComponent("server")
        let script = environment["STREMIO_SERVER_JS"].map(URL.init(fileURLWithPath:))
            ?? resources?.appendingPathComponent("server.js")
        let node = environment["STREMIO_NODE"].map(URL.init(fileURLWithPath:))
            ?? resources?.appendingPathComponent("node")
        guard let script, let node,
              FileManager.default.isExecutableFile(atPath: node.path),
              FileManager.default.fileExists(atPath: script.path) else {
            NSLog("streaming server: no node or server.js in the app")
            return
        }
        let home = Self.dataDirectory()
        try? FileManager.default.createDirectory(at: home.appendingPathComponent("server"),
                                                 withIntermediateDirectories: true)
        let logURL = home.appendingPathComponent("streaming-server.log")
        if !FileManager.default.fileExists(atPath: logURL.path) {
            FileManager.default.createFile(atPath: logURL.path, contents: nil)
        }
        let log = try? FileHandle(forWritingTo: logURL)
        log?.seekToEndOfFile()

        // server-tuning.js (next to server.js) runs it with the torrent engine
        // changes described there; without it, server.js as is.
        let tuning = script.deletingLastPathComponent().appendingPathComponent("server-tuning.js")
        let process = Process()
        process.executableURL = node
        process.arguments = [FileManager.default.fileExists(atPath: tuning.path) ? tuning.path : script.path]
        var childEnvironment = environment
        childEnvironment["STREMIO_SERVER_JS"] = script.path
        childEnvironment["APP_PATH"] = home.appendingPathComponent("server").path
        process.environment = childEnvironment
        process.standardInput = FileHandle.nullDevice
        process.standardOutput = log ?? FileHandle.nullDevice
        process.standardError = log ?? FileHandle.nullDevice
        do {
            try process.run()
            self.process = process
        } catch {
            NSLog("streaming server: \(error.localizedDescription)")
        }
    }

    /// ~/Library/Application Support/StremioFork
    static func dataDirectory() -> URL {
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? FileManager.default.temporaryDirectory
        return base.appendingPathComponent("StremioFork")
    }

    private static func answers() -> Bool {
        let socket = Darwin.socket(AF_INET, SOCK_STREAM, 0)
        guard socket >= 0 else { return false }
        defer { close(socket) }
        var address = sockaddr_in()
        address.sin_family = sa_family_t(AF_INET)
        address.sin_port = in_port_t(UInt16(port).bigEndian)
        address.sin_addr.s_addr = inet_addr("127.0.0.1")
        let result = withUnsafePointer(to: &address) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
                connect(socket, $0, socklen_t(MemoryLayout<sockaddr_in>.size))
            }
        }
        return result == 0
    }
}
