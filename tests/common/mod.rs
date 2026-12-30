//! Shared test helpers: a sample folder tree, a real server on a random port and a
//! small HTTP client that controls its own headers and cookies.

#![allow(dead_code)]

use std::io::{Read, Write};
use std::net::SocketAddr;
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::Arc;

use sharelan::state::{AppState, Config};
use sharelan::{configure, mounts, server};
use tempfile::TempDir;
use tokio::net::TcpListener;

/// A sample folder tree: mixed files, subfolders, unicode, a dotfile, duplicate basenames.
pub struct Tree {
    pub dir: TempDir,
}

impl Tree {
    pub fn new() -> Tree {
        let dir = TempDir::new().expect("temp dir");
        let root = dir.path();
        std::fs::create_dir_all(root.join("Documents").join("archive")).unwrap();
        std::fs::create_dir_all(root.join("Gallery")).unwrap();
        std::fs::create_dir_all(root.join("other")).unwrap();
        std::fs::write(
            root.join("Documents").join("notes.txt"),
            b"hello world\n".repeat(50),
        )
        .unwrap();
        std::fs::write(
            root.join("Documents").join("data.bin"),
            (0..=255u8).collect::<Vec<u8>>().repeat(400),
        )
        .unwrap();
        std::fs::write(
            root.join("Documents")
                .join("archive")
                .join("coffee \u{2615}.txt"),
            "unicode ok",
        )
        .unwrap();
        std::fs::write(root.join("Documents").join(".secret"), "do not include").unwrap();
        std::fs::write(root.join("other").join("notes.txt"), "other version").unwrap();
        std::fs::write(root.join("clip.mp4"), [0u8, 1, 2, 3].repeat(5000)).unwrap();
        // A small real JPEG, so the thumbnail code has something to chew on.
        let photo = root.join("Gallery").join("photo.jpg");
        std::fs::write(&photo, tiny_jpeg()).unwrap();
        Tree { dir }
    }

    pub fn path(&self, rel: &str) -> PathBuf {
        // The server reports real paths; the temp dir itself can be a symlink (macOS) or a
        // short 8.3 name (Windows).
        mounts::realpath(self.dir.path()).join(rel)
    }

    /// The four mounts the HTTP tests share.
    pub fn mount_paths(&self) -> Vec<String> {
        ["Documents", "Gallery", "other", "clip.mp4"]
            .iter()
            .map(|name| self.path(name).to_string_lossy().into_owned())
            .collect()
    }
}

/// A small real JPEG, so the thumbnail code has something to chew on.
fn tiny_jpeg() -> Vec<u8> {
    let mut out = Vec::new();
    image::DynamicImage::ImageRgb8(image::RgbImage::from_fn(40, 30, |x, y| {
        image::Rgb([(x * 6) as u8, (y * 8) as u8, 120])
    }))
    .write_to(
        &mut std::io::Cursor::new(&mut out),
        image::ImageFormat::Jpeg,
    )
    .expect("encode the test jpeg");
    out
}

/// A server on a random port, with the given mounts.
pub struct TestServer {
    pub port: u16,
    pub state: Arc<AppState>,
    handle: tokio::task::JoinHandle<()>,
}

impl TestServer {
    pub fn client(&self) -> Client {
        Client {
            port: self.port,
            cookie: None,
        }
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

/// The default configuration the tests use.
pub fn config(paths: Vec<String>) -> Config {
    Config {
        paths,
        port: 0,
        host: "127.0.0.1".to_string(),
        ip: Some("127.0.0.1".to_string()),
        code: Some("4815".to_string()),
        code_len: 4,
        max_upload: 0,
        read_only: false,
        hidden: false,
        no_qr: true,
        zip_resume_limit: 20 << 30,
        no_caffeinate: true,
    }
}

/// Start a real server on a random port.
pub async fn start(cfg: Config) -> TestServer {
    let state = configure(cfg).expect("configuration");
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    state.write(|inner| {
        inner.port = port;
        inner.base_url = format!("http://127.0.0.1:{port}");
    });
    let app = server::router(state.clone());
    let handle = tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    TestServer {
        port,
        state,
        handle,
    }
}

/// The response to a request.
pub struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Reply {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    pub fn json(&self) -> serde_json::Value {
        serde_json::from_slice(&self.body).unwrap_or(serde_json::Value::Null)
    }
}

/// A small HTTP client so the tests can control their own headers and cookies.
pub struct Client {
    pub port: u16,
    pub cookie: Option<String>,
}

impl Client {
    pub fn request(
        &mut self,
        method: &str,
        path: &str,
        body: Option<&[u8]>,
        headers: &[(&str, &str)],
    ) -> Reply {
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).expect("connect");
        let mut head = format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\n",
            self.port
        );
        for (key, value) in headers {
            head.push_str(&format!("{key}: {value}\r\n"));
        }
        if let Some(cookie) = &self.cookie {
            head.push_str(&format!("Cookie: {cookie}\r\n"));
        }
        let chunked = headers.iter().any(|(key, value)| {
            key.eq_ignore_ascii_case("transfer-encoding") && value.contains("chunked")
        });
        if let Some(payload) = body {
            if !chunked {
                head.push_str(&format!("Content-Length: {}\r\n", payload.len()));
            }
        }
        head.push_str("\r\n");
        stream.write_all(head.as_bytes()).unwrap();
        if let Some(body) = body {
            if chunked {
                stream
                    .write_all(format!("{:x}\r\n", body.len()).as_bytes())
                    .unwrap();
                stream.write_all(body).unwrap();
                stream.write_all(b"\r\n0\r\n\r\n").unwrap();
            } else {
                stream.write_all(body).unwrap();
            }
        }
        stream.flush().unwrap();

        let reply = read_reply(&mut stream);
        if let Some(set_cookie) = reply.header("set-cookie") {
            self.cookie = Some(set_cookie.split(';').next().unwrap_or("").to_string());
        }
        reply
    }

    pub fn get(&mut self, path: &str) -> Reply {
        self.request("GET", path, None, &[])
    }

    pub fn get_with(&mut self, path: &str, headers: &[(&str, &str)]) -> Reply {
        self.request("GET", path, None, headers)
    }

    pub fn head(&mut self, path: &str) -> Reply {
        self.request("HEAD", path, None, &[])
    }

    pub fn login(&mut self, code: &str) -> Reply {
        let body = format!("code={code}");
        self.request(
            "POST",
            "/login",
            Some(body.as_bytes()),
            &[("Content-Type", "application/x-www-form-urlencoded")],
        )
    }
}

/// Read one response: the header block, then the body.
fn read_reply(stream: &mut TcpStream) -> Reply {
    let mut raw = Vec::new();
    let mut chunk = [0u8; 8192];
    let split = loop {
        if let Some(position) = raw.windows(4).position(|window| window == b"\r\n\r\n") {
            break position;
        }
        let read = stream.read(&mut chunk).expect("read");
        if read == 0 {
            panic!("the connection closed before the headers were complete");
        }
        raw.extend_from_slice(&chunk[..read]);
    };
    let head = String::from_utf8_lossy(&raw[..split]).into_owned();
    let mut lines = head.lines();
    let status_line = lines.next().unwrap_or_default();
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or(0);
    let mut headers = Vec::new();
    for line in lines {
        if let Some((key, value)) = line.split_once(':') {
            headers.push((key.trim().to_string(), value.trim().to_string()));
        }
    }
    let header_of = |name: &str| -> Option<String> {
        headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.clone())
    };

    let mut body = raw[split + 4..].to_vec();
    let chunked = header_of("transfer-encoding")
        .map(|value| value.contains("chunked"))
        .unwrap_or(false);
    if chunked {
        // read until the terminating chunk
        loop {
            if body.windows(5).any(|w| w == b"0\r\n\r\n") {
                break;
            }
            let read = stream.read(&mut chunk).expect("read");
            if read == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..read]);
        }
        body = decode_chunked(&body);
    } else if let Some(length) =
        header_of("content-length").and_then(|v| v.trim().parse::<usize>().ok())
    {
        while body.len() < length {
            let read = stream.read(&mut chunk).expect("read");
            if read == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..read]);
        }
        body.truncate(length);
    } else {
        // no length: the body ends when the connection closes
        loop {
            let read = stream.read(&mut chunk).expect("read");
            if read == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..read]);
        }
    }
    Reply {
        status,
        headers,
        body,
    }
}

fn decode_chunked(body: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut rest = body;
    while let Some(pos) = rest.windows(2).position(|w| w == b"\r\n") {
        let size = match std::str::from_utf8(&rest[..pos]).ok().and_then(|text| {
            usize::from_str_radix(text.trim().split(';').next().unwrap_or(""), 16).ok()
        }) {
            Some(size) => size,
            None => break,
        };
        if size == 0 {
            break;
        }
        let start = pos + 2;
        let end = start + size;
        if end > rest.len() {
            break;
        }
        out.extend_from_slice(&rest[start..end]);
        rest = &rest[(end + 2).min(rest.len())..];
    }
    out
}

/// A state configured with the given mounts, without starting a server.
pub fn state_with(paths: Vec<String>) -> Arc<AppState> {
    configure(config(paths)).expect("configuration")
}

/// The mounts a state currently holds.
pub fn mount_names(state: &AppState) -> Vec<String> {
    state.read(|inner| inner.mounts.iter().map(|(name, _)| name.clone()).collect())
}

/// Resolve a path against the state's mounts.
pub fn resolve(state: &AppState, p: &str) -> Result<Option<PathBuf>, mounts::ResolveErr> {
    mounts::resolve(state, p)
}
