//! Helpers for the end-to-end tests, which run the built `honeyporter`
//! binary. Each test file uses only some of them.
#![allow(dead_code, reason = "each test crate uses only some helpers")]

use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

pub const BINARY: &str = env!("CARGO_BIN_EXE_honeyporter");

/// Upper limit for every wait, so that a broken binary fails the test instead
/// of hanging it.
pub const TIMEOUT: Duration = Duration::from_secs(10);

/// Temporary directory that is removed when dropped.
pub struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new() -> Self {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "honeyporter-e2e-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    pub fn file(&self, name: &str) -> PathBuf {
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
pub fn free_port() -> u16 {
    TcpListener::bind("0.0.0.0:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// Starts honeyporter on `port` with an empty config file (so that a config
/// file at the default path does not affect the test) and `args`.
pub fn start(dir: &TempDir, port: u16, args: &[&str]) -> Child {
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
pub fn send_signal(child: &Child, signal: &str) {
    let status = Command::new("kill")
        .arg(format!("-{signal}"))
        .arg(child.id().to_string())
        .status()
        .unwrap();
    assert!(status.success(), "kill -{signal} failed");
}

/// Waits for the process to exit; kills it after [`TIMEOUT`].
pub fn wait(child: &mut Child) -> ExitStatus {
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

pub fn stderr(child: &mut Child) -> String {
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
pub fn stdout_lines(child: &mut Child, gate: Receiver<()>) -> Receiver<String> {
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
pub fn connect(port: u16) -> SocketAddr {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.set_read_timeout(Some(TIMEOUT)).unwrap();
    let client = stream.local_addr().unwrap();
    let mut received = Vec::new();
    stream.read_to_end(&mut received).unwrap();
    assert!(received.is_empty());
    client
}

pub fn conn_suffix(client: SocketAddr, port: u16) -> String {
    format!(
        " CONN src_ip=127.0.0.1 src_port={} dst_ip=127.0.0.1 dst_port={port}",
        client.port()
    )
}

/// Waits until the log file contains `text`.
pub fn wait_for_log(path: &Path, text: &str, child: &mut Child) {
    let start = Instant::now();
    while !fs::read_to_string(path).unwrap_or_default().contains(text) {
        if start.elapsed() > TIMEOUT {
            let _ = child.kill();
            panic!("{text:?} not logged; stderr: {}", stderr(child));
        }
        thread::sleep(Duration::from_millis(20));
    }
}

/// Waits for the next stdout line that contains `text` and returns it.
pub fn wait_for_line(lines: &Receiver<String>, text: &str, child: &mut Child) -> String {
    loop {
        match lines.recv_timeout(TIMEOUT) {
            Ok(line) if line.contains(text) => return line,
            Ok(_) => {}
            Err(_) => {
                let _ = child.kill();
                panic!("{text:?} not logged; stderr: {}", stderr(child));
            }
        }
    }
}
