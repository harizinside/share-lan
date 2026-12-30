//! Tests that run the real `sharelan` program: stopping it, and staying responsive.

mod common;

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// The running program. Killed when the test ends, whatever happens.
struct Running {
    child: Child,
    port: u16,
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn launch(share: &Path, stdin: Stdio) -> Running {
    let port = std::net::TcpListener::bind(("127.0.0.1", 0))
        .and_then(|listener| listener.local_addr())
        .unwrap()
        .port();
    let child = Command::new(env!("CARGO_BIN_EXE_sharelan"))
        .arg(share)
        .args(["--host", "127.0.0.1", "--code", "4815", "--no-qr"])
        .args(["--no-caffeinate", "--port", &port.to_string()])
        .env("TOKIO_WORKER_THREADS", "1")
        .stdin(stdin)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let running = Running { child, port };
    let deadline = Instant::now() + Duration::from_secs(20);
    while TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(Instant::now() < deadline, "the server didn't start");
        std::thread::sleep(Duration::from_millis(50));
    }
    running
}

fn send(port: u16, path: &str) -> TcpStream {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(60)))
        .unwrap();
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    stream
}

fn big_file(dir: &Path, megabytes: u64) {
    let file = std::fs::File::create(dir.join("big.bin")).unwrap();
    file.set_len(megabytes << 20).unwrap();
}

fn share_name(dir: &Path) -> String {
    dir.file_name().unwrap().to_string_lossy().into_owned()
}

fn wait_for_exit(running: &mut Running) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while running.child.try_wait().unwrap().is_none() {
        assert!(Instant::now() < deadline, "the server is still running");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Start a download that never finishes on its own.
fn stalled_download(running: &Running, dir: &Path) -> TcpStream {
    let mut stream = send(
        running.port,
        &format!("/dl?p={}/big.bin&code=4815", share_name(dir)),
    );
    let mut start = [0u8; 12];
    stream.read_exact(&mut start).unwrap();
    assert_eq!(&start, b"HTTP/1.1 200");
    stream
}

#[test]
fn quitting_cuts_off_a_running_download() {
    let dir = tempfile::tempdir().unwrap();
    big_file(dir.path(), 200);
    let mut running = launch(dir.path(), Stdio::piped());
    let _download = stalled_download(&running, dir.path());
    let mut stdin = running.child.stdin.take().unwrap();
    stdin.write_all(b"q\n").unwrap();
    wait_for_exit(&mut running);
}

#[cfg(unix)]
#[test]
fn ctrl_c_cuts_off_a_running_download() {
    let dir = tempfile::tempdir().unwrap();
    big_file(dir.path(), 200);
    let mut running = launch(dir.path(), Stdio::null());
    let _download = stalled_download(&running, dir.path());
    // SAFETY: signals the child this test started.
    unsafe { libc::kill(running.child.id() as i32, libc::SIGINT) };
    wait_for_exit(&mut running);
}

#[test]
fn a_closed_stdin_does_not_stop_the_server() {
    let dir = tempfile::tempdir().unwrap();
    let mut running = launch(dir.path(), Stdio::null());
    std::thread::sleep(Duration::from_millis(500));
    assert!(running.child.try_wait().unwrap().is_none());
    TcpStream::connect(("127.0.0.1", running.port)).unwrap();
}

#[test]
fn an_unfinished_upload_leaves_nothing_behind() {
    let dir = tempfile::tempdir().unwrap();
    let running = launch(dir.path(), Stdio::null());
    let mut stream = TcpStream::connect(("127.0.0.1", running.port)).unwrap();
    write!(
        stream,
        "PUT /up?p={}&name=cut.bin&code=4815 HTTP/1.1\r\nHost: x\r\nContent-Length: 5000000\r\n\r\n",
        share_name(dir.path())
    )
    .unwrap();
    stream.write_all(&[7u8; 100_000]).unwrap();
    let count = || std::fs::read_dir(dir.path()).unwrap().count();
    let deadline = Instant::now() + Duration::from_secs(10);
    while count() == 0 {
        assert!(Instant::now() < deadline, "the upload never started");
        std::thread::sleep(Duration::from_millis(20));
    }
    drop(stream);
    while count() != 0 {
        assert!(Instant::now() < deadline, "the .part file was left behind");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn hashing_a_big_file_does_not_hold_up_other_requests() {
    // The program runs with a single worker thread here, so any blocking work shows.
    let dir = tempfile::tempdir().unwrap();
    big_file(dir.path(), 300);
    let running = launch(dir.path(), Stdio::null());
    let mut hash = send(
        running.port,
        &format!("/api/hash?p={}/big.bin&code=4815", share_name(dir.path())),
    );
    let hashing = std::thread::spawn(move || {
        let mut reply = String::new();
        hash.read_to_string(&mut reply).unwrap();
        assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
        Instant::now()
    });
    std::thread::sleep(Duration::from_millis(50));
    let mut reply = String::new();
    send(running.port, "/login")
        .read_to_string(&mut reply)
        .unwrap();
    let answered = Instant::now();
    assert!(reply.starts_with("HTTP/1.1 200"));
    assert!(
        answered < hashing.join().unwrap(),
        "the login page had to wait"
    );
}
