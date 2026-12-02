//! End-to-end tests of the `honeyporter` binary: graceful shutdown on
//! `SIGINT`/`SIGTERM` (FR-10).
//!
//! Each test starts the binary on a free port, connects to it, sends a signal
//! with `kill` and checks the exit code and that no log line was lost.

use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

const BINARY: &str = env!("CARGO_BIN_EXE_honeyporter");

/// Upper limit for every wait, so that a broken binary fails the test instead
/// of hanging it.
const TIMEOUT: Duration = Duration::from_secs(10);

/// Temporary directory that is removed when dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "honeyporter-e2e-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Returns a port that is free right now. Another process could take it
/// before honeyporter binds it; that is unlikely enough for a test.
fn free_port() -> u16 {
    TcpListener::bind("0.0.0.0:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// Starts honeyporter on `port` with an empty config file (so that a config
/// file at the default path does not affect the test) and `args`.
fn start(dir: &TempDir, port: u16, args: &[&str]) -> Child {
    let config = dir.file("honeyporter.toml");
    fs::write(&config, "").unwrap();
    Command::new(BINARY)
        .arg("--config")
        .arg(&config)
        .arg("--port")
        .arg(port.to_string())
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

/// Sends `signal` (e.g. `TERM`) to the process.
fn send_signal(child: &Child, signal: &str) {
    let status = Command::new("kill")
        .arg(format!("-{signal}"))
        .arg(child.id().to_string())
        .status()
        .unwrap();
    assert!(status.success(), "kill -{signal} failed");
}

/// Waits for the process to exit; kills it after [`TIMEOUT`].
fn wait(child: &mut Child) -> ExitStatus {
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        if start.elapsed() > TIMEOUT {
            let _ = child.kill();
            panic!("honeyporter did not exit within {TIMEOUT:?}");
        }
        thread::sleep(Duration::from_millis(20));
    }
}

fn stderr(child: &mut Child) -> String {
    let mut stderr = String::new();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut stderr)
        .unwrap();
    stderr
}

/// Reads stdout line by line in a background thread, so that waiting for a
/// line can time out.
///
/// After the first `listening on` line, the thread stops reading until `gate`
/// is released (or dropped). Meanwhile the stdout pipe fills up and the
/// following lines stay in honeyporter's log queue.
fn stdout_lines(child: &mut Child, gate: Receiver<()>) -> Receiver<String> {
    let stdout = BufReader::new(child.stdout.take().unwrap());
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut paused = false;
        for line in stdout.lines() {
            let line = line.unwrap();
            let listening = line.contains(" INFO listening on ");
            if sender.send(line).is_err() {
                break;
            }
            if listening && !paused {
                paused = true;
                let _ = gate.recv();
            }
        }
    });
    receiver
}

/// Connects to honeyporter and reads until it closes the connection, so the
/// connection has been accepted and logged. Returns the client address.
fn connect(port: u16) -> SocketAddr {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.set_read_timeout(Some(TIMEOUT)).unwrap();
    let client = stream.local_addr().unwrap();
    let mut received = Vec::new();
    stream.read_to_end(&mut received).unwrap();
    assert!(received.is_empty());
    client
}

fn conn_suffix(client: SocketAddr, port: u16) -> String {
    format!(
        " CONN src_ip=127.0.0.1 src_port={} dst_ip=127.0.0.1 dst_port={port}",
        client.port()
    )
}

#[test]
fn sigterm_flushes_every_queued_line_and_exits_with_zero() {
    // Far more lines than fit into the stdout pipe buffer (64 KiB on Linux),
    // but fewer than the log queue holds (10 000), so honeyporter does not
    // block on backpressure.
    const CONNECTIONS: usize = 2_000;
    let dir = TempDir::new();
    let port = free_port();
    let mut child = start(&dir, port, &[]);
    let (release, gate) = mpsc::channel();
    let lines = stdout_lines(&mut child, gate);
    let listening = format!(" INFO listening on 0.0.0.0:{port}");
    loop {
        let line = lines
            .recv_timeout(TIMEOUT)
            .unwrap_or_else(|_| panic!("no listening line; stderr: {}", stderr(&mut child)));
        if line.ends_with(&listening) {
            break;
        }
    }

    let clients: Vec<SocketAddr> = (0..CONNECTIONS).map(|_| connect(port)).collect();
    // Most lines are still queued: shutdown has to write them before exiting.
    send_signal(&child, "TERM");
    release.send(()).unwrap();
    let status = wait(&mut child);

    assert_eq!(status.code(), Some(0), "stderr: {}", stderr(&mut child));
    let rest: Vec<String> = lines.iter().collect();
    assert_eq!(rest.len(), CONNECTIONS + 1, "{rest:?}");
    for (line, client) in rest.iter().zip(&clients) {
        assert!(line.ends_with(&conn_suffix(*client, port)), "{line}");
    }
    assert!(
        rest[CONNECTIONS].ends_with(" INFO received SIGTERM, shutting down"),
        "{rest:?}"
    );
}

/// Waits until the log file contains `text`.
fn wait_for_log(path: &Path, text: &str, child: &mut Child) {
    let start = Instant::now();
    while !fs::read_to_string(path).unwrap_or_default().contains(text) {
        if start.elapsed() > TIMEOUT {
            let _ = child.kill();
            panic!("{text:?} not logged; stderr: {}", stderr(child));
        }
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn sigint_logs_all_connections_to_the_log_file_and_exits_with_zero() {
    const CONNECTIONS: usize = 3;
    let dir = TempDir::new();
    let log_path = dir.file("honeyporter.log");
    let port = free_port();
    let mut child = start(&dir, port, &["--log-file", log_path.to_str().unwrap()]);
    wait_for_log(
        &log_path,
        &format!("listening on 0.0.0.0:{port}"),
        &mut child,
    );

    let clients: Vec<SocketAddr> = (0..CONNECTIONS).map(|_| connect(port)).collect();
    send_signal(&child, "INT");
    let status = wait(&mut child);

    assert_eq!(status.code(), Some(0), "stderr: {}", stderr(&mut child));
    let log = fs::read_to_string(&log_path).unwrap();
    let lines: Vec<&str> = log.lines().collect();
    // starting, listening, one line per connection, shutting down
    assert_eq!(lines.len(), CONNECTIONS + 3, "{log}");
    for (line, client) in lines[2..].iter().zip(&clients) {
        assert!(line.ends_with(&conn_suffix(*client, port)), "{line}");
    }
    assert!(
        lines[CONNECTIONS + 2].ends_with(" INFO received SIGINT, shutting down"),
        "{log}"
    );
}
