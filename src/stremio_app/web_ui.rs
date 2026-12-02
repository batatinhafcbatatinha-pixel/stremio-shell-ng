//! Serves the bundled Web UI (the `web` folder next to the executable) on a
//! fixed loopback port. A fixed port keeps the page origin stable, so the
//! login and settings kept in the WebView's storage survive restarts.

use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    path::{Component, Path, PathBuf},
    thread,
};

pub const WEB_UI_DIR: &str = "web";
pub const WEB_UI_PORT: u16 = 11480;

/// The bundled Web UI folder, when the install has one.
pub fn bundled_dir() -> Option<PathBuf> {
    let dir = std::env::current_exe().ok()?.parent()?.join(WEB_UI_DIR);
    dir.join("index.html").is_file().then_some(dir)
}

/// Starts serving `root` and returns the URL of the Web UI.
pub fn serve(root: PathBuf) -> std::io::Result<String> {
    let listener = TcpListener::bind(("127.0.0.1", WEB_UI_PORT))
        .or_else(|_| TcpListener::bind(("127.0.0.1", 0)))?;
    let port = listener.local_addr()?.port();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let root = root.clone();
            thread::spawn(move || {
                handle(stream, &root).ok();
            });
        }
    });
    Ok(format!("http://127.0.0.1:{port}/"))
}

fn handle(mut stream: TcpStream, root: &Path) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    reader.read_line(&mut request_line)?;
    // Drain the headers: nothing in them changes the answer.
    let mut line = String::new();
    while reader.read_line(&mut line)? > 2 {
        line.clear();
    }

    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or_default();
    let target = parts.next().unwrap_or("/");
    if method != "GET" && method != "HEAD" {
        return respond(&mut stream, "405 Method Not Allowed", "text/plain", b"", true);
    }

    match resolve(root, target) {
        Some(path) => {
            let body = fs::read(&path)?;
            respond(&mut stream, "200 OK", content_type(&path), &body, method == "HEAD")
        }
        None => respond(&mut stream, "404 Not Found", "text/plain", b"Not Found", method == "HEAD"),
    }
}

fn respond(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
    head_only: bool,
) -> std::io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    if !head_only {
        stream.write_all(body)?;
    }
    stream.flush()
}

/// Maps a request target to a file under `root`. Paths that would leave the
/// folder are refused; unknown paths without an extension get `index.html`.
fn resolve(root: &Path, target: &str) -> Option<PathBuf> {
    let path = target.split(['?', '#']).next().unwrap_or("/");
    let path = urlencoding::decode(path).ok()?;
    let mut file = root.to_path_buf();
    for component in Path::new(path.trim_start_matches('/')).components() {
        match component {
            Component::Normal(part) => file.push(part),
            Component::CurDir => {}
            _ => return None,
        }
    }
    if file.is_dir() {
        file.push("index.html");
    }
    if file.is_file() {
        Some(file)
    } else if file.extension().is_none() {
        Some(root.join("index.html")).filter(|index| index.is_file())
    } else {
        None
    }
}

fn content_type(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("html") => "text/html; charset=utf-8",
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json" | "map") => "application/json",
        Some("webmanifest") => "application/manifest+json",
        Some("wasm") => "application/wasm",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("gif") => "image/gif",
        Some("ico") => "image/x-icon",
        Some("woff") => "font/woff",
        Some("woff2") => "font/woff2",
        Some("ttf") => "font/ttf",
        Some("txt") => "text/plain; charset=utf-8",
        Some("glsl") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn site() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("web-ui-test-{}", std::process::id()));
        fs::create_dir_all(dir.join("assets")).unwrap();
        fs::write(dir.join("index.html"), "<html>index</html>").unwrap();
        fs::write(dir.join("assets").join("app.wasm"), [0, 97, 115, 109]).unwrap();
        fs::write(dir.join("assets").join("a b.js"), "x").unwrap();
        dir
    }

    #[test]
    fn resolves_files_and_spa_routes() {
        let root = site();
        assert_eq!(resolve(&root, "/"), Some(root.join("index.html")));
        assert_eq!(
            resolve(&root, "/assets/app.wasm?v=1"),
            Some(root.join("assets").join("app.wasm"))
        );
        assert_eq!(
            resolve(&root, "/assets/a%20b.js"),
            Some(root.join("assets").join("a b.js"))
        );
        assert_eq!(resolve(&root, "/player/abc"), Some(root.join("index.html")));
        assert_eq!(resolve(&root, "/missing.js"), None);
    }

    #[test]
    fn refuses_paths_outside_the_folder() {
        let root = site();
        assert_eq!(resolve(&root, "/../secret.txt"), None);
        assert_eq!(resolve(&root, "/assets/..%2F..%2Fsecret.txt"), None);
        assert_eq!(resolve(&root, "/C:/Windows/win.ini"), None);
    }

    #[test]
    fn serves_over_http() {
        let root = site();
        let url = serve(root).unwrap();
        let address = url.trim_start_matches("http://").trim_end_matches('/');
        let mut stream = TcpStream::connect(address).unwrap();
        stream
            .write_all(b"GET /assets/app.wasm HTTP/1.1\r\nHost: x\r\n\r\n")
            .unwrap();
        let mut response = Vec::new();
        stream.read_to_end(&mut response).unwrap();
        let text = String::from_utf8_lossy(&response);
        assert!(text.starts_with("HTTP/1.1 200 OK"), "{text}");
        assert!(text.contains("Content-Type: application/wasm"));
        assert!(response.ends_with(&[0, 97, 115, 109]));
    }
}
