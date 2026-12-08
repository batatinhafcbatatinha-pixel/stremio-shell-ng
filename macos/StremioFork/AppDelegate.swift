import AppKit

final class AppDelegate: NSObject, NSApplicationDelegate {
    private var controller: MainWindowController?
    private let server = StreamingServer()
    /// Links that arrive before the window exists.
    private var earlyLinks: [String] = []
    private var signalSources: [DispatchSourceSignal] = []

    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.mainMenu = Self.mainMenu()
        // kill / Ctrl+C: closed like Cmd+Q, so the streaming server ends too.
        for number in [SIGTERM, SIGINT] {
            signal(number, SIG_IGN)
            let source = DispatchSource.makeSignalSource(signal: number, queue: .main)
            source.setEventHandler { NSApp.terminate(nil) }
            source.resume()
            signalSources.append(source)
        }
        let environment = ProcessInfo.processInfo.environment
        let webDir = environment["STREMIO_FORK_WEB"]
            ?? Bundle.main.url(forResource: "web", withExtension: nil)?.path
        guard let webDir, FileManager.default.fileExists(atPath: webDir + "/index.html") else {
            fail("No Web UI in the app (STREMIO_FORK_WEB=<stremio-web/build>)")
            return
        }
        let entry = Core.startServer(webDir: webDir)
        guard !entry.isEmpty else {
            fail("Could not start the Web UI server")
            return
        }
        _ = Core.setStreamingServer(environment["STREMIO_STREAMING_SERVER"] ?? StreamingServer.url)

        let controller = MainWindowController()
        self.controller = controller
        earlyLinks.forEach(controller.open(link:))
        earlyLinks = []
        controller.showWindow(nil)
        NSApp.activate(ignoringOtherApps: true)
        server.start { controller.load(entry: entry) }
    }

    func application(_ application: NSApplication, open urls: [URL]) {
        for url in urls where ["stremio", "magnet"].contains(url.scheme ?? "") {
            if let controller {
                controller.open(link: url.absoluteString)
                controller.showWindow(nil)
            } else {
                earlyLinks.append(url.absoluteString)
            }
        }
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { true }

    func applicationWillTerminate(_ notification: Notification) {
        controller?.shutDown()
        server.stop()
    }

    private func fail(_ message: String) {
        let alert = NSAlert()
        alert.messageText = message
        alert.runModal()
        NSApp.terminate(nil)
    }

    /// Without a menu bar, Cmd+Q, Cmd+C/V (text fields) and the full screen
    /// shortcut do nothing.
    private static func mainMenu() -> NSMenu {
        let name = "Stremio Fork"
        let menu = NSMenu()

        let appMenu = NSMenu()
        appMenu.addItem(withTitle: "About \(name)", action: #selector(NSApplication.orderFrontStandardAboutPanel(_:)), keyEquivalent: "")
        appMenu.addItem(.separator())
        appMenu.addItem(withTitle: "Hide \(name)", action: #selector(NSApplication.hide(_:)), keyEquivalent: "h")
        let others = appMenu.addItem(withTitle: "Hide Others", action: #selector(NSApplication.hideOtherApplications(_:)), keyEquivalent: "h")
        others.keyEquivalentModifierMask = [.command, .option]
        appMenu.addItem(withTitle: "Show All", action: #selector(NSApplication.unhideAllApplications(_:)), keyEquivalent: "")
        appMenu.addItem(.separator())
        appMenu.addItem(withTitle: "Quit \(name)", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")
        menu.addItem(submenu(appMenu, title: name))

        let edit = NSMenu(title: "Edit")
        edit.addItem(withTitle: "Undo", action: Selector(("undo:")), keyEquivalent: "z")
        let redo = edit.addItem(withTitle: "Redo", action: Selector(("redo:")), keyEquivalent: "z")
        redo.keyEquivalentModifierMask = [.command, .shift]
        edit.addItem(.separator())
        edit.addItem(withTitle: "Cut", action: #selector(NSText.cut(_:)), keyEquivalent: "x")
        edit.addItem(withTitle: "Copy", action: #selector(NSText.copy(_:)), keyEquivalent: "c")
        edit.addItem(withTitle: "Paste", action: #selector(NSText.paste(_:)), keyEquivalent: "v")
        edit.addItem(withTitle: "Select All", action: #selector(NSText.selectAll(_:)), keyEquivalent: "a")
        menu.addItem(submenu(edit, title: "Edit"))

        let view = NSMenu(title: "View")
        let fullScreen = view.addItem(withTitle: "Enter Full Screen", action: #selector(NSWindow.toggleFullScreen(_:)), keyEquivalent: "f")
        fullScreen.keyEquivalentModifierMask = [.command, .control]
        menu.addItem(submenu(view, title: "View"))

        let window = NSMenu(title: "Window")
        window.addItem(withTitle: "Minimize", action: #selector(NSWindow.performMiniaturize(_:)), keyEquivalent: "m")
        window.addItem(withTitle: "Zoom", action: #selector(NSWindow.performZoom(_:)), keyEquivalent: "")
        window.addItem(withTitle: "Close", action: #selector(NSWindow.performClose(_:)), keyEquivalent: "w")
        menu.addItem(submenu(window, title: "Window"))
        NSApp.windowsMenu = window
        return menu
    }

    private static func submenu(_ menu: NSMenu, title: String) -> NSMenuItem {
        let item = NSMenuItem(title: title, action: nil, keyEquivalent: "")
        item.submenu = menu
        return item
    }
}
