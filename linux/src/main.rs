//! Stremio Fork for Linux: the desktop app (the Windows one is ../src).
//!
//! - The fork's Web UI in WebKitGTK, transparent, over mpv (libmpv's render
//!   API drawing into a GtkGLArea underneath).
//! - The Rust core shared with the phone apps (stremio-mobile/core): serves the Web UI, forwards
//!   the streaming server through the same origin, and turns the Windows
//!   shell's player protocol into mpv actions. The Web UI cannot tell it from
//!   the Windows app.
//! - The streaming server: Node.js running Stremio's server.js, started here
//!   unless one already listens on 127.0.0.1:11470 (Stremio open, Docker...).

mod mpv;

use std::cell::RefCell;
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk::prelude::*;
use javascriptcore::ValueExt;
use serde_json::Value;
use stremio_mobile::{bridge, server};
use webkit2gtk::{SettingsExt, UserContentManagerExt, WebViewExt};

const SERVER_PORT: u16 = 11470;
const SERVER_URL: &str = "http://127.0.0.1:11470";

// The core's bridge calls StremioAndroid.postMessage: here it is WebKit's
// message handler (the same API as iOS's WKWebView).
const BRIDGE_SHIM: &str = "window.StremioAndroid = { postMessage: function (m) { window.webkit.messageHandlers.stremio.postMessage(m); } };";

const CONSOLE_SHIM: &str = r#"(function () {
  var post = function (level, args) {
    try {
      var text = Array.prototype.map.call(args, function (a) {
        if (a instanceof Error) return String(a) + (a.stack ? '\n' + a.stack : '');
        if (typeof a === 'object') { try { return JSON.stringify(a); } catch (e) { return String(a); } }
        return String(a);
      }).join(' ');
      window.webkit.messageHandlers.console.postMessage(level + ': ' + text.slice(0, 2000));
    } catch (e) {}
  };
  ['error', 'warn', 'log', 'info'].forEach(function (level) {
    var original = console[level];
    console[level] = function () { post(level, arguments); return original.apply(console, arguments); };
  });
  window.addEventListener('error', function (e) { post('uncaught', [e.message + ' @ ' + e.filename + ':' + e.lineno]); });
  window.addEventListener('unhandledrejection', function (e) { post('rejection', [e.reason]); });
})();"#;

thread_local! {
    static WEB: RefCell<Option<webkit2gtk::WebView>> = const { RefCell::new(None) };
    static AREA: RefCell<Option<gtk::GLArea>> = const { RefCell::new(None) };
    static WINDOW: RefCell<Option<gtk::ApplicationWindow>> = const { RefCell::new(None) };
}

/// Where a bundled file is: next to the AppImage's files, else in the dev tree.
fn resource(relative: &str, dev: &str) -> Option<PathBuf> {
    let mut candidates = vec![];
    if let Ok(dir) = std::env::var("APPDIR") {
        candidates.push(
            Path::new(&dir)
                .join("usr/share/stremio-fork")
                .join(relative),
        );
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("../share/stremio-fork").join(relative));
            candidates.push(dir.join(dev));
        }
    }
    candidates.into_iter().find(|path| path.exists())
}

fn port_open(port: u16) -> bool {
    TcpStream::connect_timeout(
        &SocketAddr::from(([127, 0, 0, 1], port)),
        Duration::from_millis(300),
    )
    .is_ok()
}

fn data_dir() -> PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
        .unwrap_or_else(std::env::temp_dir);
    base.join("stremio-fork")
}

/// Starts server.js with the bundled node (or the system's); None when a
/// server already runs or nothing can start one.
fn start_streaming_server() -> Option<Child> {
    if port_open(SERVER_PORT) {
        eprintln!("streaming server already running on {SERVER_PORT}");
        return None;
    }
    let script = std::env::var_os("STREMIO_SERVER_JS")
        .map(PathBuf::from)
        .or_else(|| resource("server/server.js", "../../../server.js"))?;
    let node = std::env::var_os("STREMIO_NODE")
        .map(PathBuf::from)
        .or_else(|| resource("server/node", "../../../linux/build/node"))
        .unwrap_or_else(|| PathBuf::from("node"));
    let home = data_dir();
    std::fs::create_dir_all(&home).ok()?;
    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(home.join("streaming-server.log"))
        .ok()?;
    let mut command = Command::new(node);
    // SAFETY: only an async-signal-safe call between fork and exec. The server
    // ends with the app, even if the app crashes or is killed.
    unsafe {
        std::os::unix::process::CommandExt::pre_exec(&mut command, || {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
            Ok(())
        });
    }
    // server-tuning.js (next to server.js) runs it with the torrent engine
    // changes described there; without it, server.js as is.
    let tuning = script.with_file_name("server-tuning.js");
    let child = command
        .arg(if tuning.exists() { &tuning } else { &script })
        .env("STREMIO_SERVER_JS", &script)
        .env("APP_PATH", home.join("server"))
        .stdin(Stdio::null())
        .stdout(log.try_clone().ok()?)
        .stderr(log)
        .spawn()
        .map_err(|error| eprintln!("streaming server: {error}"))
        .ok()?;
    let until = Instant::now() + Duration::from_secs(20);
    while Instant::now() < until && !port_open(SERVER_PORT) {
        std::thread::sleep(Duration::from_millis(200));
    }
    Some(child)
}

// Links opened with the app (magnet:, stremio://) wait for the Web UI's
// transport (its first message), then go to ShellOpenHandler.
thread_local! {
    static PENDING_LINKS: RefCell<Option<Vec<String>>> = const { RefCell::new(Some(Vec::new())) };
}

fn open_link(uri: String) {
    let message = serde_json::json!({ "id": 1, "object": "transport", "type": 1, "args": ["open-media", uri] }).to_string();
    let waiting = PENDING_LINKS.with(|pending| match pending.borrow_mut().as_mut() {
        Some(list) => {
            list.push(message.clone());
            true
        }
        None => false,
    });
    if !waiting {
        deliver(&message);
    }
}

fn web_ready() {
    if let Some(links) = PENDING_LINKS.with(|pending| pending.borrow_mut().take()) {
        if !links.is_empty() {
            // Give the routes a moment to mount after the handshake.
            glib::timeout_add_local_once(Duration::from_millis(1500), move || {
                links.iter().for_each(|link| deliver(link))
            });
        }
    }
}

fn deliver(message: &str) {
    let script = format!(
        "window.__shellDeliver && window.__shellDeliver({})",
        serde_json::to_string(message).unwrap_or_default()
    );
    WEB.with(|web| {
        if let Some(web) = web.borrow().as_ref() {
            web.run_javascript(&script, None::<&gtk::gio::Cancellable>, |_| {});
        }
    });
}

// Picture-in-picture: the window shrinks to a small one, always on top, in
// the bottom right corner of its screen (placing it needs X11: on Wayland the
// compositor decides where it goes), and comes back as it was.
const PIP_SIZE: (i32, i32) = (480, 270);
const PIP_MARGIN: i32 = 16;

#[derive(Clone, Copy, Debug, PartialEq)]
struct PipSaved {
    size: (i32, i32),
    position: (i32, i32),
    maximized: bool,
}

thread_local! {
    static PIP: RefCell<Option<PipSaved>> = const { RefCell::new(None) };
}

/// Where the small window goes in a work area (x, y, width, height): the
/// bottom right corner, inside it even when it is smaller than the window.
fn pip_position(work: (i32, i32, i32, i32), size: (i32, i32)) -> (i32, i32) {
    let (x, y, width, height) = work;
    (
        (x + width - size.0 - PIP_MARGIN).max(x),
        (y + height - size.1 - PIP_MARGIN).max(y),
    )
}

fn is_fullscreen(window: &gtk::ApplicationWindow) -> bool {
    window
        .window()
        .map(|gdk| gdk.state().contains(gtk::gdk::WindowState::FULLSCREEN))
        .unwrap_or(false)
}

fn set_pip(window: &gtk::ApplicationWindow, on: bool) {
    let active = PIP.with(|pip| pip.borrow().is_some());
    if on && !active {
        if is_fullscreen(window) {
            window.unfullscreen();
        }
        let saved = PipSaved {
            size: window.size(),
            position: window.position(),
            maximized: window.is_maximized(),
        };
        if saved.maximized {
            window.unmaximize();
        }
        window.resize(PIP_SIZE.0, PIP_SIZE.1);
        window.set_keep_above(true);
        let work = window
            .window()
            .and_then(|gdk| gdk.display().monitor_at_window(&gdk))
            .map(|monitor| monitor.workarea());
        if let Some(work) = work {
            let (x, y) = pip_position((work.x(), work.y(), work.width(), work.height()), PIP_SIZE);
            window.move_(x, y);
        }
        PIP.with(|pip| *pip.borrow_mut() = Some(saved));
    } else if !on {
        if let Some(saved) = PIP.with(|pip| pip.borrow_mut().take()) {
            window.set_keep_above(false);
            window.move_(saved.position.0, saved.position.1);
            window.resize(saved.size.0, saved.size.1);
            if saved.maximized {
                window.maximize();
            } else {
                // Some window managers place a window that grows where they
                // like: once it has its size, it goes back where it was.
                let window = window.clone();
                glib::timeout_add_local_once(Duration::from_millis(150), move || {
                    window.move_(saved.position.0, saved.position.1);
                });
            }
        }
    }
    deliver(&bridge::pip_changed(PIP.with(|pip| pip.borrow().is_some())));
}

fn run_action(action: &Value, player: mpv::Mpv) {
    let text = |key: &str| {
        action
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    match action.get("op").and_then(Value::as_str) {
        Some("observe") => player.observe(
            &text("name"),
            action.get("format").and_then(Value::as_i64).unwrap_or(1),
        ),
        Some("set") => player.set(&text("name"), &text("value")),
        Some("command") => {
            let args: Vec<String> = action
                .get("args")
                .and_then(Value::as_array)
                .map(|args| {
                    args.iter()
                        .map(|arg| {
                            arg.as_str()
                                .map(String::from)
                                .unwrap_or_else(|| arg.to_string())
                        })
                        .collect()
                })
                .unwrap_or_default();
            if !args.is_empty() {
                player.command(&args);
            }
        }
        Some("send") => deliver(&text("message")),
        Some("open") => {
            let url = text("url");
            if url.starts_with("http://")
                || url.starts_with("https://")
                || url.starts_with("magnet:")
            {
                let _ = Command::new("xdg-open").arg(url).spawn();
            }
        }
        Some("pip") => WINDOW.with(|window| {
            if let Some(window) = window.borrow().as_ref() {
                set_pip(
                    window,
                    action.get("on").and_then(Value::as_bool).unwrap_or(false),
                );
            }
        }),
        Some("fullscreen") => WINDOW.with(|window| {
            if let Some(window) = window.borrow().as_ref() {
                if action.get("on").and_then(Value::as_bool).unwrap_or(false) {
                    // Full screen leaves picture-in-picture.
                    if PIP.with(|pip| pip.borrow().is_some()) {
                        set_pip(window, false);
                    }
                    window.fullscreen();
                } else {
                    window.unfullscreen();
                }
            }
        }),
        Some("quit") => WINDOW.with(|window| {
            if let Some(window) = window.borrow().as_ref() {
                window.close();
            }
        }),
        _ => {}
    }
}

/// mpv's events -> messages for the Web UI, on their own thread.
fn spawn_event_loop(player: mpv::Mpv) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || loop {
        let event = player.wait_event();
        let messages: Vec<String> = match event.event_id {
            mpv::EVENT_NONE => continue,
            mpv::EVENT_SHUTDOWN => break,
            mpv::EVENT_PROPERTY_CHANGE => mpv::property_text(event)
                .map(|(name, kind, value)| bridge::on_mpv_property(&name, kind, &value))
                .filter(|message| !message.is_empty())
                .into_iter()
                .collect(),
            id => serde_json::from_str::<Vec<Value>>(&bridge::on_mpv_event(id as i64))
                .unwrap_or_default()
                .into_iter()
                .map(|message| {
                    message
                        .as_str()
                        .map(String::from)
                        .unwrap_or_else(|| message.to_string())
                })
                .collect(),
        };
        if !messages.is_empty() {
            glib::MainContext::default()
                .invoke(move || messages.iter().for_each(|message| deliver(message)));
        }
    })
}

fn build_ui(app: &gtk::Application, player: mpv::Mpv, entry: String, proxy: String) {
    let window = gtk::ApplicationWindow::new(app);
    window.set_title("Stremio Fork");
    window.set_default_size(1280, 760);
    if let Some(icon) = resource("icon.png", "../../../images/stremio.png") {
        let _ = window.set_icon_from_file(icon);
    }

    // mpv underneath
    let area = gtk::GLArea::new();
    area.set_auto_render(false);
    area.set_has_alpha(false);
    let renderer: Rc<RefCell<Option<mpv::Renderer>>> = Rc::new(RefCell::new(None));
    {
        let renderer = renderer.clone();
        area.connect_realize(move |area| {
            area.make_current();
            if area.error().is_some() {
                eprintln!("OpenGL: {:?}", area.error());
                return;
            }
            let update = Box::new(|| {
                glib::MainContext::default().invoke(|| {
                    AREA.with(|area| {
                        if let Some(area) = area.borrow().as_ref() {
                            area.queue_render();
                        }
                    })
                });
            });
            *renderer.borrow_mut() = mpv::Renderer::new(player, update);
            if renderer.borrow().is_none() {
                eprintln!("mpv: no OpenGL renderer (the video will not show)");
            } else if std::env::var_os("STREMIO_FORK_DEVTOOLS").is_some() {
                eprintln!("mpv: OpenGL renderer ready");
            }
        });
    }
    {
        let renderer = renderer.clone();
        area.connect_unrealize(move |area| {
            area.make_current();
            renderer.borrow_mut().take();
        });
    }
    {
        let renderer = renderer.clone();
        type GetIntegerv = unsafe extern "C" fn(u32, *mut i32);
        let get_integerv: Rc<RefCell<Option<GetIntegerv>>> = Rc::new(RefCell::new(None));
        area.connect_render(move |area, _| {
            if let Some(renderer) = renderer.borrow().as_ref() {
                let mut lookup = get_integerv.borrow_mut();
                if lookup.is_none() {
                    // SAFETY: looked up while GTK's GL context is current.
                    let address = unsafe { mpv::gl_proc_address(c"glGetIntegerv".as_ptr()) };
                    if !address.is_null() {
                        *lookup = Some(unsafe {
                            std::mem::transmute::<*mut std::ffi::c_void, GetIntegerv>(address)
                        });
                    }
                }
                let mut fbo = 0;
                if let Some(get) = *lookup {
                    // SAFETY: GL_FRAMEBUFFER_BINDING into a valid int.
                    unsafe { get(0x8CA6, &mut fbo) };
                }
                let scale = area.scale_factor();
                renderer.render(
                    fbo,
                    area.allocated_width() * scale,
                    area.allocated_height() * scale,
                );
            }
            glib::Propagation::Stop
        });
    }

    // the Web UI on top, transparent where there is no interface
    let content = webkit2gtk::UserContentManager::new();
    content.add_script(&webkit2gtk::UserScript::new(
        BRIDGE_SHIM,
        webkit2gtk::UserContentInjectedFrames::TopFrame,
        webkit2gtk::UserScriptInjectionTime::Start,
        &[],
        &[],
    ));
    content.register_script_message_handler("stremio");
    content.connect_script_message_received(Some("stremio"), move |_, result| {
        let Some(value) = result.js_value() else {
            return;
        };
        let message = value.to_str().to_string();
        let actions: Vec<Value> =
            serde_json::from_str(&bridge::on_web_message(&message, &proxy)).unwrap_or_default();
        web_ready();
        actions.iter().for_each(|action| run_action(action, player));
    });
    // STREMIO_FORK_DEVTOOLS: the page's errors and console in the app's output.
    let devtools = std::env::var_os("STREMIO_FORK_DEVTOOLS").is_some();
    if devtools {
        content.add_script(&webkit2gtk::UserScript::new(
            CONSOLE_SHIM,
            webkit2gtk::UserContentInjectedFrames::TopFrame,
            webkit2gtk::UserScriptInjectionTime::Start,
            &[],
            &[],
        ));
        content.register_script_message_handler("console");
        content.connect_script_message_received(Some("console"), |_, result| {
            if let Some(value) = result.js_value() {
                eprintln!("[web] {}", value.to_str());
            }
        });
    }
    let web = webkit2gtk::WebView::with_user_content_manager(&content);
    web.set_background_color(&gtk::gdk::RGBA::new(0.0, 0.0, 0.0, 0.0));
    if let Some(settings) = WebViewExt::settings(&web) {
        settings.set_enable_developer_extras(devtools);
        settings.set_media_playback_requires_user_gesture(false);
        // "Play URL/Magnet link" reads the link from the clipboard.
        settings.set_javascript_can_access_clipboard(true);
        settings.set_hardware_acceleration_policy(webkit2gtk::HardwareAccelerationPolicy::Always);
    }
    web.load_uri(&entry);

    let overlay = gtk::Overlay::new();
    overlay.add(&area);
    overlay.add_overlay(&web);
    window.add(&overlay);

    WEB.with(|cell| *cell.borrow_mut() = Some(web));
    AREA.with(|cell| *cell.borrow_mut() = Some(area));
    WINDOW.with(|cell| *cell.borrow_mut() = Some(window.clone()));
    window.show_all();
}

fn main() {
    let web_dir = std::env::var_os("STREMIO_FORK_WEB")
        .map(PathBuf::from)
        .or_else(|| resource("web", "../../../../stremio-web/build"))
        .filter(|dir| dir.join("index.html").is_file());
    let Some(web_dir) = web_dir else {
        eprintln!("No Web UI build found (STREMIO_FORK_WEB=<stremio-web/build>)");
        std::process::exit(1);
    };

    let server_child = start_streaming_server();
    server::set_tv(false);
    bridge::set_picture_in_picture(true);
    let webui = match server::start(web_dir) {
        Ok(url) => url,
        Err(error) => {
            eprintln!("Web UI server: {error}");
            std::process::exit(1);
        }
    };
    server::set_backend(
        &std::env::var("STREMIO_STREAMING_SERVER").unwrap_or_else(|_| SERVER_URL.to_string()),
    );
    let entry = server::webui_entry(&webui);

    let player = mpv::Mpv::new(&[
        ("vo", "libmpv"),
        ("hwdec", "auto-safe"),
        ("idle", "yes"),
        ("keep-open", "no"),
        ("force-window", "no"),
        ("input-default-bindings", "no"),
        ("input-vo-keyboard", "no"),
        ("osc", "no"),
        ("terminal", "no"),
        ("cache", "yes"),
        ("demuxer-max-bytes", "150MiB"),
        ("demuxer-max-back-bytes", "75MiB"),
        ("sub-ass", "yes"),
        ("save-position-on-quit", "no"),
        ("tls-verify", "no"),
    ])
    .expect("libmpv");
    let events = spawn_event_loop(player);

    let app = gtk::Application::new(
        Some("io.github.batatinha.stremio"),
        gtk::gio::ApplicationFlags::HANDLES_OPEN,
    );
    let show = move |app: &gtk::Application| match WINDOW.with(|window| window.borrow().clone()) {
        Some(window) => window.present(),
        None => build_ui(app, player, entry.clone(), webui.clone()),
    };
    let show_open = show.clone();
    app.connect_activate(show);
    // `stremio-fork magnet:?…` or a link the browser hands over (stremio-fork.desktop);
    // a second launch passes it to the window already open.
    app.connect_open(move |app, files, _| {
        show_open(app);
        for file in files {
            let uri = file.uri().to_string();
            if uri.starts_with("magnet:") || uri.starts_with("stremio:") {
                open_link(uri);
            }
        }
    });
    for signal in [libc::SIGTERM, libc::SIGINT] {
        let app = app.clone();
        // Closing the window (not app.quit) frees mpv's render context, which
        // mpv_terminate_destroy waits for.
        glib::unix_signal_add_local(signal, move || {
            app.windows().iter().for_each(|window| window.close());
            if app.windows().is_empty() {
                app.quit();
            }
            glib::ControlFlow::Break
        });
    }
    app.run();

    if let Some(mut child) = server_child {
        let _ = child.kill();
    }
    // The event thread must leave mpv_wait_event before the handle goes:
    // mpv_terminate_destroy waits for it.
    player.command(&["quit".to_string()]);
    let _ = events.join();
    player.destroy();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pip_goes_to_the_bottom_right_corner() {
        // 1920x1080 with a 32 px top panel.
        assert_eq!(
            pip_position((0, 32, 1920, 1048), (480, 270)),
            (1920 - 480 - 16, 32 + 1048 - 270 - 16)
        );
    }

    #[test]
    fn pip_stays_inside_a_small_screen() {
        assert_eq!(pip_position((1920, 0, 400, 300), (480, 270)), (1920, 14));
    }
}
