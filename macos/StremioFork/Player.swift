import AppKit
import Foundation
import Libmpv
import QuartzCore

/// The view mpv draws into (vo=gpu-next over MoltenVK, as in the iOS app).
final class VideoView: NSView {
    let metalLayer = CAMetalLayer()

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        metalLayer.backgroundColor = NSColor.black.cgColor
        metalLayer.framebufferOnly = true
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    override func makeBackingLayer() -> CALayer { metalLayer }

    override func layout() {
        super.layout()
        updateDrawableSize()
    }

    override func viewDidChangeBackingProperties() {
        super.viewDidChangeBackingProperties()
        updateDrawableSize()
    }

    private func updateDrawableSize() {
        let scale = window?.backingScaleFactor ?? NSScreen.main?.backingScaleFactor ?? 2
        metalLayer.contentsScale = scale
        metalLayer.drawableSize = CGSize(width: max(1, bounds.width * scale), height: max(1, bounds.height * scale))
    }
}

/// libmpv: commands and properties from the Web UI, events back to it.
final class Player {
    private var mpv: OpaquePointer?
    private let queue = DispatchQueue(label: "mpv-events")
    private let deliver: (String) -> Void

    init?(view: VideoView, deliver: @escaping (String) -> Void) {
        self.deliver = deliver
        guard let mpv = mpv_create() else { return nil }
        self.mpv = mpv
        var layer = view.metalLayer
        mpv_set_option(mpv, "wid", MPV_FORMAT_INT64, &layer)
        let options: [(String, String)] = [
            ("vo", "gpu-next"),
            ("gpu-api", "vulkan"),
            ("gpu-context", "moltenvk"),
            ("hwdec", "videotoolbox"),
            ("idle", "yes"),
            ("keep-open", "no"),
            ("force-window", "yes"),
            ("input-default-bindings", "no"),
            ("input-vo-keyboard", "no"),
            ("osc", "no"),
            ("cache", "yes"),
            ("demuxer-max-bytes", "150MiB"),
            ("demuxer-max-back-bytes", "75MiB"),
            ("sub-ass", "yes"),
            ("save-position-on-quit", "no"),
            ("tls-verify", "no"),
        ]
        for (name, value) in options { mpv_set_option_string(mpv, name, value) }
        // STREMIO_FORK_DEVTOOLS: mpv's own log in the app's output.
        if ProcessInfo.processInfo.environment["STREMIO_FORK_DEVTOOLS"] != nil {
            mpv_set_option_string(mpv, "msg-level", "all=v")
            mpv_request_log_messages(mpv, "v")
        }
        // Events (and the log) flow from the start: initialising already
        // opens the video output.
        queue.async { [weak self] in self?.eventLoop() }
        guard mpv_initialize(mpv) >= 0 else {
            destroy()
            return nil
        }
    }

    func observe(_ name: String, format: Int) {
        guard let mpv else { return }
        mpv_observe_property(mpv, 0, name, mpv_format(UInt32(format)))
    }

    func set(_ name: String, _ value: String) {
        guard let mpv else { return }
        mpv_set_property_string(mpv, name, value)
    }

    /// Asynchronous: a slow loadfile never blocks the interface.
    func command(_ args: [String]) {
        guard let mpv, !args.isEmpty else { return }
        var pointers: [UnsafePointer<CChar>?] = args.map { strdup($0).map { UnsafePointer($0) } }
        pointers.append(nil)
        mpv_command_async(mpv, 0, &pointers)
        pointers.forEach { free(UnsafeMutablePointer(mutating: $0)) }
    }

    func destroy() {
        guard let mpv else { return }
        self.mpv = nil
        mpv_terminate_destroy(mpv)
    }

    private func eventLoop() {
        while let mpv, let event = mpv_wait_event(mpv, -1) {
            let id = event.pointee.event_id
            if id == MPV_EVENT_SHUTDOWN { break }
            if id == MPV_EVENT_NONE { continue }
            if id == MPV_EVENT_LOG_MESSAGE, let data = event.pointee.data {
                let log = data.assumingMemoryBound(to: mpv_event_log_message.self).pointee
                NSLog("[mpv/%@] %@", String(cString: log.prefix),
                      String(cString: log.text).trimmingCharacters(in: .newlines))
                continue
            }
            var messages: [String] = []
            if id == MPV_EVENT_PROPERTY_CHANGE, let data = event.pointee.data {
                let property = data.assumingMemoryBound(to: mpv_event_property.self).pointee
                if let (kind, value) = Player.text(of: property) {
                    let message = Core.onMpvProperty(name: String(cString: property.name), kind: kind, value: value)
                    if !message.isEmpty { messages.append(message) }
                }
            } else {
                let json = Core.onMpvEvent(Int64(id.rawValue))
                if let list = (try? JSONSerialization.jsonObject(with: Data(json.utf8))) as? [Any] {
                    for item in list {
                        if let text = item as? String {
                            messages.append(text)
                        } else if let data = try? JSONSerialization.data(withJSONObject: item),
                                  let text = String(data: data, encoding: .utf8) {
                            messages.append(text)
                        }
                    }
                }
            }
            messages.forEach(deliver)
        }
    }

    private static func text(of property: mpv_event_property) -> (String, String)? {
        guard let data = property.data else { return nil }
        switch property.format {
        case MPV_FORMAT_FLAG:
            return ("bool", data.assumingMemoryBound(to: Int32.self).pointee != 0 ? "true" : "false")
        case MPV_FORMAT_INT64:
            return ("long", String(data.assumingMemoryBound(to: Int64.self).pointee))
        case MPV_FORMAT_DOUBLE:
            return ("double", String(data.assumingMemoryBound(to: Double.self).pointee))
        case MPV_FORMAT_STRING:
            guard let text = data.assumingMemoryBound(to: UnsafePointer<CChar>?.self).pointee else { return nil }
            return ("string", String(cString: text))
        default:
            return nil
        }
    }
}
