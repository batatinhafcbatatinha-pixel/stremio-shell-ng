import Foundation

/// The Rust core (stremio-mobile/core, `ffi.rs`): the Web UI server and the
/// streaming server proxy, and the player protocol of the Windows shell
/// translated into actions on mpv. The Linux, Android and iOS apps use it too.
enum Core {
    private static func take(_ value: UnsafeMutablePointer<CChar>?) -> String {
        guard let value else { return "" }
        defer { sf_free_string(value) }
        return String(cString: value)
    }

    /// Serves the Web UI in `webDir`; the address to open ("" on failure).
    static func startServer(webDir: String) -> String { take(sf_start_server(webDir, false)) }
    static func setStreamingServer(_ url: String) -> Bool { sf_set_streaming_server(url) }
    static func onWebMessage(_ message: String) -> String { take(sf_on_web_message(message)) }
    static func onMpvProperty(name: String, kind: String, value: String) -> String {
        take(sf_on_mpv_property(name, kind, value))
    }
    static func onMpvEvent(_ event: Int64) -> String { take(sf_on_mpv_event(event)) }
    static func setPictureInPicture(_ supported: Bool) { sf_set_picture_in_picture(supported) }
    static func pipChanged(_ on: Bool) -> String { take(sf_pip_changed(on)) }
}
