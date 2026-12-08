import AppKit
import Metal
import WebKit

/// mpv underneath, the Web UI on top (transparent where there is no
/// interface): the same layout as the Windows and Linux apps.
final class MainWindowController: NSWindowController, NSWindowDelegate, WKScriptMessageHandler, WKUIDelegate {
    private let videoView = VideoView(frame: NSRect(x: 0, y: 0, width: 1280, height: 760))
    private var web: WKWebView!
    private var player: Player?
    /// Links (stremio://, magnet:) wait for the Web UI's first message.
    private var pendingLinks: [String]? = []

    // Picture-in-picture: the window becomes a small player, always on top,
    // in the bottom right corner of its screen, and comes back as it was.
    private static let pipSize = NSSize(width: 480, height: 270)
    private static let pipMargin: CGFloat = 16
    private struct PipSaved {
        let frame: NSRect
        let level: NSWindow.Level
        let behavior: NSWindow.CollectionBehavior
    }
    private var pipSaved: PipSaved?
    /// Picture-in-picture asked in full screen: after leaving it.
    private var pipAfterFullScreen = false
    private static let frameName = "StremioForkMain"

    // The core's bridge calls StremioAndroid.postMessage: here it is WebKit's
    // message handler (as in the Linux and iOS apps).
    private static let bridgeShim =
        "window.StremioAndroid = { postMessage: function (m) { window.webkit.messageHandlers.stremio.postMessage(m); } };"

    init() {
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 1280, height: 760),
                              styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
                              backing: .buffered, defer: false)
        window.title = "Stremio Fork"
        window.titlebarAppearsTransparent = true
        window.titleVisibility = .hidden
        window.backgroundColor = .black
        window.collectionBehavior = [.fullScreenPrimary]
        window.contentMinSize = Self.pipSize
        window.isReleasedWhenClosed = false
        super.init(window: window)
        window.delegate = self
        window.center()
        window.setFrameAutosaveName(Self.frameName)
        buildContent(in: window)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    private func buildContent(in window: NSWindow) {
        let container = NSView(frame: window.contentLayoutRect)
        container.wantsLayer = true
        container.layer?.backgroundColor = NSColor.black.cgColor

        videoView.frame = container.bounds
        videoView.autoresizingMask = [.width, .height]
        container.addSubview(videoView)

        let configuration = WKWebViewConfiguration()
        configuration.mediaTypesRequiringUserActionForPlayback = []
        configuration.preferences.javaScriptCanOpenWindowsAutomatically = true
        configuration.userContentController.addUserScript(
            WKUserScript(source: Self.bridgeShim, injectionTime: .atDocumentStart, forMainFrameOnly: true))
        configuration.userContentController.add(self, name: "stremio")
        web = WKWebView(frame: container.bounds, configuration: configuration)
        web.autoresizingMask = [.width, .height]
        web.setValue(false, forKey: "drawsBackground")
        if #available(macOS 12.0, *) { web.underPageBackgroundColor = .clear }
        web.uiDelegate = self
        if ProcessInfo.processInfo.environment["STREMIO_FORK_DEVTOOLS"] != nil {
            if #available(macOS 13.3, *) { web.isInspectable = true }
        }
        container.addSubview(web)
        window.contentView = container

        Core.setPictureInPicture(true)
        // mpv draws with Vulkan over Metal (MoltenVK), which aborts the whole
        // process on a Mac without a Metal GPU (virtual machines): there the
        // app opens without video. STREMIO_FORK_NO_VIDEO does the same.
        if MTLCreateSystemDefaultDevice() == nil {
            NSLog("No Metal GPU: the app opens without video")
        } else if ProcessInfo.processInfo.environment["STREMIO_FORK_NO_VIDEO"] == nil {
            player = Player(view: videoView) { [weak self] message in self?.deliver(message) }
            if player == nil { NSLog("mpv: could not start (the video will not show)") }
        }
    }

    /// Opens the Web UI (after the streaming server is up).
    func load(entry: String) {
        guard let url = URL(string: entry) else { return }
        web.load(URLRequest(url: url))
    }

    func shutDown() {
        player?.destroy()
        player = nil
    }

    // MARK: Links

    /// `stremio://…` or `magnet:…`, to the Web UI's ShellOpenHandler.
    func open(link: String) {
        let message: [String: Any] = ["id": 1, "object": "transport", "type": 1, "args": ["open-media", link]]
        guard let data = try? JSONSerialization.data(withJSONObject: message),
              let text = String(data: data, encoding: .utf8) else { return }
        if pendingLinks != nil {
            pendingLinks?.append(text)
        } else {
            deliver(text)
        }
    }

    private func webReady() {
        guard let links = pendingLinks else { return }
        pendingLinks = nil
        guard !links.isEmpty else { return }
        // Give the routes a moment to mount after the handshake.
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) { [weak self] in
            links.forEach { self?.deliver($0) }
        }
    }

    // MARK: Web UI <-> core <-> mpv

    func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) {
        guard let text = message.body as? String else { return }
        let json = Core.onWebMessage(text)
        webReady()
        guard let actions = (try? JSONSerialization.jsonObject(with: Data(json.utf8))) as? [[String: Any]] else { return }
        actions.forEach(run)
    }

    private func run(_ action: [String: Any]) {
        guard let op = action["op"] as? String else { return }
        switch op {
        case "observe":
            player?.observe(action["name"] as? String ?? "", format: action["format"] as? Int ?? 1)
        case "set":
            player?.set(action["name"] as? String ?? "", action["value"] as? String ?? "")
        case "command":
            let args = (action["args"] as? [Any] ?? []).map { $0 as? String ?? "\($0)" }
            player?.command(args)
        case "send":
            deliver(action["message"] as? String ?? "")
        case "open":
            if let text = action["url"] as? String, let url = URL(string: text),
               ["http", "https", "magnet"].contains(url.scheme ?? "") {
                NSWorkspace.shared.open(url)
            }
        case "fullscreen":
            setFullScreen(action["on"] as? Bool ?? false)
        case "pip":
            setPictureInPicture(action["on"] as? Bool ?? false)
        case "quit":
            NSApp.terminate(nil)
        default:
            break
        }
    }

    /// A message for the Web UI (any thread).
    private func deliver(_ message: String) {
        guard !message.isEmpty,
              let data = try? JSONSerialization.data(withJSONObject: [message]),
              let array = String(data: data, encoding: .utf8) else { return }
        let script = "window.__shellDeliver && window.__shellDeliver(\(array)[0])"
        DispatchQueue.main.async { [weak self] in self?.web.evaluateJavaScript(script) }
    }

    // MARK: Full screen and picture-in-picture

    private var isFullScreen: Bool { window?.styleMask.contains(.fullScreen) ?? false }

    private func setFullScreen(_ on: Bool) {
        guard let window else { return }
        if on, pipSaved != nil { setPictureInPicture(false) }
        if on != isFullScreen { window.toggleFullScreen(nil) }
    }

    private func setPictureInPicture(_ on: Bool) {
        guard let window else { return }
        if on, pipSaved == nil {
            if isFullScreen {
                pipAfterFullScreen = true
                window.toggleFullScreen(nil)
                return
            }
            pipSaved = PipSaved(frame: window.frame, level: window.level, behavior: window.collectionBehavior)
            // The small window must not become the size the app opens with.
            window.setFrameAutosaveName("")
            let visible = (window.screen ?? NSScreen.main)?.visibleFrame ?? window.frame
            var frame = window.frameRect(forContentRect: NSRect(origin: .zero, size: Self.pipSize))
            frame.origin = Self.pipOrigin(visible: visible, size: frame.size)
            window.level = .floating
            window.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
            window.setFrame(frame, display: true, animate: true)
        } else if !on, let saved = pipSaved {
            pipSaved = nil
            window.level = saved.level
            window.collectionBehavior = saved.behavior
            window.setFrame(saved.frame, display: true, animate: true)
            window.setFrameAutosaveName(Self.frameName)
        }
        deliver(Core.pipChanged(pipSaved != nil))
    }

    /// The bottom right corner of the screen's visible area (AppKit's origin
    /// is the bottom left), inside it even on a small screen.
    static func pipOrigin(visible: NSRect, size: NSSize) -> NSPoint {
        NSPoint(x: max(visible.minX, visible.maxX - size.width - pipMargin),
                y: min(visible.maxY - size.height, visible.minY + pipMargin))
    }

    func windowDidExitFullScreen(_ notification: Notification) {
        if pipAfterFullScreen {
            pipAfterFullScreen = false
            setPictureInPicture(true)
        }
    }

    // MARK: WKUIDelegate

    /// target=_blank links (addon pages, trailers): the browser.
    func webView(_ webView: WKWebView, createWebViewWith configuration: WKWebViewConfiguration,
                 for navigationAction: WKNavigationAction, windowFeatures: WKWindowFeatures) -> WKWebView? {
        if let url = navigationAction.request.url { NSWorkspace.shared.open(url) }
        return nil
    }

    /// <input type=file> (torrent files, local subtitles).
    func webView(_ webView: WKWebView, runOpenPanelWith parameters: WKOpenPanelParameters,
                 initiatedByFrame frame: WKFrameInfo, completionHandler: @escaping ([URL]?) -> Void) {
        let panel = NSOpenPanel()
        panel.allowsMultipleSelection = parameters.allowsMultipleSelection
        panel.canChooseDirectories = false
        panel.begin { result in completionHandler(result == .OK ? panel.urls : nil) }
    }

    func webView(_ webView: WKWebView, runJavaScriptAlertPanelWithMessage message: String,
                 initiatedByFrame frame: WKFrameInfo, completionHandler: @escaping () -> Void) {
        let alert = NSAlert()
        alert.messageText = message
        alert.runModal()
        completionHandler()
    }

    func webView(_ webView: WKWebView, runJavaScriptConfirmPanelWithMessage message: String,
                 initiatedByFrame frame: WKFrameInfo, completionHandler: @escaping (Bool) -> Void) {
        let alert = NSAlert()
        alert.messageText = message
        alert.addButton(withTitle: "OK")
        alert.addButton(withTitle: NSLocalizedString("Cancel", comment: ""))
        completionHandler(alert.runModal() == .alertFirstButtonReturn)
    }
}
