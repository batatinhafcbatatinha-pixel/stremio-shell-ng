//! Serves the bundled Web UI (the `web` folder next to the executable) on a
//! fixed loopback port. A fixed port keeps the page origin stable, so the
//! login and settings kept in the WebView's storage survive restarts.
//!
//! Requests for anything that is not a Web UI file go to the local streaming
//! server. The streaming server only sends CORS headers to Stremio's own
//! origins; through this proxy the Web UI reaches it from its own origin, and
//! the server stays closed to other sites.

use std::{
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    net::{Shutdown, TcpListener, TcpStream},
    path::{Component, Path, PathBuf},
    sync::Mutex,
    thread,
};

pub const WEB_UI_DIR: &str = "web";
pub const WEB_UI_PORT: u16 = 11480;

/// host:port of the local streaming server, once it is running.
static BACKEND: Mutex<Option<String>> = Mutex::new(None);

/// The bundled Web UI folder, when the install has one.
pub fn bundled_dir() -> Option<PathBuf> {
    let dir = std::env::current_exe().ok()?.parent()?.join(WEB_UI_DIR);
    dir.join("index.html").is_file().then_some(dir)
}

/// Points the proxy at the local streaming server (`http://127.0.0.1:11470`).
pub fn set_backend(server_url: &str) {
    let address = url::Url::parse(server_url).ok().and_then(|url| {
        let host = url.host_str()?.to_string();
        let port = url.port_or_known_default()?;
        Some(format!("{host}:{port}"))
    });
    *BACKEND.lock().unwrap() = address;
}

/// Starts serving `root` and returns the URL of the Web UI.
pub fn serve(root: PathBuf) -> io::Result<String> {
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

fn handle(mut stream: TcpStream, root: &Path) -> io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    reader.read_line(&mut request_line)?;
    let mut headers = Vec::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line.trim_end().is_empty() {
            break;
        }
        headers.push(line.trim_end().to_string());
    }

    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or_default().to_string();
    let target = parts.next().unwrap_or("/").to_string();

    if method == "GET" || method == "HEAD" {
        if let Some(path) = resolve(root, &target) {
            let body = fs::read(&path)?;
            return respond(
                &mut stream,
                "200 OK",
                content_type(&path),
                &body,
                method == "HEAD",
            );
        }
    }

    let backend = BACKEND.lock().unwrap().clone();
    match backend {
        Some(backend) => proxy(stream, reader, &backend, &request_line, &headers),
        None => respond(
            &mut stream,
            "404 Not Found",
            "text/plain",
            b"Not Found",
            method == "HEAD",
        ),
    }
}

/// Forwards one request to the streaming server and streams the answer back.
/// The connection is closed after it, so every request is forwarded.
fn proxy(
    mut client: TcpStream,
    mut client_reader: BufReader<TcpStream>,
    backend: &str,
    request_line: &str,
    headers: &[String],
) -> io::Result<()> {
    let mut server = match TcpStream::connect(backend) {
        Ok(server) => server,
        Err(_) => return respond(&mut client, "502 Bad Gateway", "text/plain", b"", false),
    };
    let mut head = request_line.trim_end().to_string();
    head.push_str("\r\n");
    for header in headers {
        let name = header
            .split(':')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        // Same origin for the server as for the page; one request per connection.
        if matches!(name.as_str(), "connection" | "origin" | "keep-alive") {
            continue;
        }
        head.push_str(header);
        head.push_str("\r\n");
    }
    head.push_str("Connection: close\r\n\r\n");
    server.write_all(head.as_bytes())?;

    // A request body (POST): what the reader already buffered, then the rest.
    let length = headers
        .iter()
        .find_map(|header| {
            let (name, value) = header.split_once(':')?;
            name.trim()
                .eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<u64>().ok())?
        })
        .unwrap_or(0);
    if length > 0 {
        io::copy(&mut (&mut client_reader).take(length), &mut server)?;
    }

    let mut buffer = vec![0u8; 256 * 1024];
    loop {
        let read = server.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        client.write_all(&buffer[..read])?;
    }
    client.flush()?;
    client.shutdown(Shutdown::Write).ok();
    Ok(())
}

fn respond(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
    head_only: bool,
) -> io::Result<()> {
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

/// Maps a request target to a file under `root` (`/` is `index.html`).
/// Paths that would leave the folder are refused.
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
    file.is_file().then_some(file)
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
        assert_eq!(resolve(&root, "/settings"), None);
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
    fn forwards_other_paths_to_the_streaming_server() {
        let backend = TcpListener::bind("127.0.0.1:0").unwrap();
        let backend_url = format!("http://{}", backend.local_addr().unwrap());
        thread::spawn(move || {
            let (mut socket, _) = backend.accept().unwrap();
            let mut request = Vec::new();
            let mut buffer = [0u8; 1024];
            while !String::from_utf8_lossy(&request).contains("{\"a\":1}") {
                let read = socket.read(&mut buffer).unwrap();
                request.extend_from_slice(&buffer[..read]);
            }
            let request = String::from_utf8_lossy(&request).to_string();
            assert!(
                request.starts_with("POST /settings HTTP/1.1\r\n"),
                "{}",
                request
            );
            assert!(
                !request.to_ascii_lowercase().contains("origin:"),
                "{}",
                request
            );
            assert!(request.contains("Connection: close\r\n"), "{}", request);
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
                .unwrap();
        });
        set_backend(&backend_url);
        let url = serve(site()).unwrap();
        let address = url.trim_start_matches("http://").trim_end_matches('/');
        let mut stream = TcpStream::connect(address).unwrap();
        stream
            .write_all(b"POST /settings HTTP/1.1\r\nHost: x\r\nOrigin: http://127.0.0.1:11480\r\nContent-Type: application/json\r\nContent-Length: 7\r\n\r\n{\"a\":1}")
            .unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        assert!(response.starts_with("HTTP/1.1 200 OK"), "{}", response);
        assert!(response.ends_with("ok"));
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
        assert!(text.starts_with("HTTP/1.1 200 OK"), "{}", text);
        assert!(text.contains("Content-Type: application/wasm"));
        assert!(response.ends_with(&[0, 97, 115, 109]));
    }
}
