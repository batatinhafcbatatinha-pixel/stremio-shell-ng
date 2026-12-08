import AppKit

// No storyboard: the delegate is set here, before run(), so that links the
// app is opened with (stremio://, magnet:) reach it.
let app = NSApplication.shared
let delegate = AppDelegate()
app.delegate = delegate
app.setActivationPolicy(.regular)
app.run()
