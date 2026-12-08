import AppKit
import Foundation
import Libmpv
import OpenGL.GL3
import QuartzCore

/// The layer mpv draws into: its render API over OpenGL (vo=libmpv), the
/// way IINA embeds it and the Linux app does with GTK. It works on every Mac,
/// virtual machines included, where Vulkan over MoltenVK aborts the process.
final class VideoLayer: CAOpenGLLayer {
    /// The GL context is ready and current: create mpv's render context.
    var onContext: ((CGLContextObj) -> Void)?
    /// Draw into the bound framebuffer (fbo, width, height).
    var onDraw: ((Int32, Int32, Int32) -> Void)?

    override init() {
        super.init()
        isAsynchronous = false
        needsDisplayOnBoundsChange = true
        backgroundColor = NSColor.black.cgColor
    }

    override init(layer: Any) { super.init(layer: layer) }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    override func copyCGLPixelFormat(forDisplayMask mask: UInt32) -> CGLPixelFormatObj {
        let profile = CGLPixelFormatAttribute(UInt32(kCGLOGLPVersion_3_2_Core.rawValue))
        let end = _CGLPixelFormatAttribute(rawValue: 0)
        // Hardware first; a machine without a GPU gets Apple's software renderer.
        let attempts: [[CGLPixelFormatAttribute]] = [
            [kCGLPFAOpenGLProfile, profile, kCGLPFADoubleBuffer, kCGLPFAAccelerated,
             kCGLPFAAllowOfflineRenderers, kCGLPFASupportsAutomaticGraphicsSwitching, end],
            [kCGLPFAOpenGLProfile, profile, kCGLPFADoubleBuffer, kCGLPFAAllowOfflineRenderers, end],
            [kCGLPFADoubleBuffer, end],
        ]
        for var attributes in attempts {
            var format: CGLPixelFormatObj?
            var count: GLint = 0
            if CGLChoosePixelFormat(&attributes, &format, &count) == kCGLNoError, let format {
                return format
            }
        }
        return super.copyCGLPixelFormat(forDisplayMask: mask)
    }

    override func copyCGLContext(forPixelFormat format: CGLPixelFormatObj) -> CGLContextObj {
        let context = super.copyCGLContext(forPixelFormat: format)
        CGLSetCurrentContext(context)
        onContext?(context)
        return context
    }

    override func canDraw(inCGLContext context: CGLContextObj, pixelFormat: CGLPixelFormatObj,
                          forLayerTime time: CFTimeInterval, displayTime: UnsafePointer<CVTimeStamp>?) -> Bool {
        true
    }

    override func draw(inCGLContext context: CGLContextObj, pixelFormat: CGLPixelFormatObj,
                       forLayerTime time: CFTimeInterval, displayTime: UnsafePointer<CVTimeStamp>?) {
        CGLSetCurrentContext(context)
        var fbo: GLint = 0
        glGetIntegerv(GLenum(GL_FRAMEBUFFER_BINDING), &fbo)
        var viewport: [GLint] = [0, 0, 0, 0]
        glGetIntegerv(GLenum(GL_VIEWPORT), &viewport)
        if let onDraw {
            onDraw(fbo, viewport[2], viewport[3])
        } else {
            glClearColor(0, 0, 0, 1)
            glClear(GLbitfield(GL_COLOR_BUFFER_BIT))
        }
        super.draw(inCGLContext: context, pixelFormat: pixelFormat, forLayerTime: time, displayTime: displayTime)
    }
}

/// The view under the Web UI that shows the video.
final class VideoView: NSView {
    let videoLayer = VideoLayer()

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        layerContentsRedrawPolicy = .duringViewResize
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    override func makeBackingLayer() -> CALayer { videoLayer }

    override func viewDidChangeBackingProperties() {
        super.viewDidChangeBackingProperties()
        videoLayer.contentsScale = window?.backingScaleFactor ?? 2
        videoLayer.setNeedsDisplay()
    }
}

/// mpv's address for OpenGL functions: the system's OpenGL framework.
private func openGLProcAddress(_ context: UnsafeMutableRawPointer?, _ name: UnsafePointer<CChar>?) -> UnsafeMutableRawPointer? {
    guard let name,
          let symbol = CFStringCreateWithCString(kCFAllocatorDefault, name, CFStringBuiltInEncodings.ASCII.rawValue),
          let framework = CFBundleGetBundleWithIdentifier("com.apple.opengl" as CFString) else { return nil }
    return CFBundleGetFunctionPointerForName(framework, symbol)
}

/// libmpv: commands and properties from the Web UI, events back to it.
final class Player {
    private var mpv: OpaquePointer?
    private var render: OpaquePointer?
    private var glContext: CGLContextObj?
    private let queue = DispatchQueue(label: "mpv-events")
    private let deliver: (String) -> Void
    private let layer: VideoLayer

    init?(view: VideoView, deliver: @escaping (String) -> Void) {
        self.deliver = deliver
        self.layer = view.videoLayer
        guard let mpv = mpv_create() else { return nil }
        self.mpv = mpv
        let options: [(String, String)] = [
            ("vo", "libmpv"),
            ("hwdec", "videotoolbox"),
            ("idle", "yes"),
            ("keep-open", "no"),
            ("input-default-bindings", "no"),
            ("input-vo-keyboard", "no"),
            ("input-media-keys", "no"),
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
        queue.async { [weak self] in self?.eventLoop() }
        guard mpv_initialize(mpv) >= 0 else {
            destroy()
            return nil
        }
        layer.onContext = { [weak self] context in self?.attach(glContext: context) }
        layer.onDraw = { [weak self] fbo, width, height in self?.draw(fbo: fbo, width: width, height: height) }
        layer.setNeedsDisplay()
    }

    /// The render context, on the layer's GL context (current here).
    private func attach(glContext context: CGLContextObj) {
        guard let mpv, render == nil else { return }
        glContext = context
        let api = strdup("opengl")
        defer { free(api) }
        var initParams = mpv_opengl_init_params(get_proc_address: openGLProcAddress, get_proc_address_ctx: nil)
        var created: OpaquePointer?
        withUnsafeMutablePointer(to: &initParams) { initPointer in
            var params = [
                mpv_render_param(type: MPV_RENDER_PARAM_API_TYPE, data: UnsafeMutableRawPointer(api)),
                mpv_render_param(type: MPV_RENDER_PARAM_OPENGL_INIT_PARAMS, data: UnsafeMutableRawPointer(initPointer)),
                mpv_render_param(),
            ]
            if mpv_render_context_create(&created, mpv, &params) < 0 {
                NSLog("mpv: no OpenGL render context (the video will not show)")
            }
        }
        guard let created else { return }
        render = created
        let target = Unmanaged.passUnretained(layer).toOpaque()
        mpv_render_context_set_update_callback(created, { context in
            guard let context else { return }
            let layer = Unmanaged<VideoLayer>.fromOpaque(context).takeUnretainedValue()
            DispatchQueue.main.async { layer.setNeedsDisplay() }
        }, target)
    }

    private func draw(fbo: Int32, width: Int32, height: Int32) {
        guard let render else {
            glClearColor(0, 0, 0, 1)
            glClear(GLbitfield(GL_COLOR_BUFFER_BIT))
            return
        }
        var target = mpv_opengl_fbo(fbo: fbo, w: width, h: height, internal_format: 0)
        var flip: CInt = 1
        withUnsafeMutablePointer(to: &target) { targetPointer in
            withUnsafeMutablePointer(to: &flip) { flipPointer in
                var params = [
                    mpv_render_param(type: MPV_RENDER_PARAM_OPENGL_FBO, data: UnsafeMutableRawPointer(targetPointer)),
                    mpv_render_param(type: MPV_RENDER_PARAM_FLIP_Y, data: UnsafeMutableRawPointer(flipPointer)),
                    mpv_render_param(),
                ]
                mpv_render_context_render(render, &params)
            }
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

    /// The render context goes first (with its GL context current), then mpv.
    func destroy() {
        layer.onDraw = nil
        layer.onContext = nil
        if let render {
            if let glContext { CGLSetCurrentContext(glContext) }
            mpv_render_context_set_update_callback(render, nil, nil)
            mpv_render_context_free(render)
            self.render = nil
        }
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
