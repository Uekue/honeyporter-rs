//! End-to-end test: HoneyPorter keeps accepting connections after `accept`
//! errors (NFR-2a).
//!
//! The error is produced for real: `prlimit` lowers the open file limit of the
//! running process so that `accept` fails with `EMFILE` ("Too many open
//! files"), and raises it again afterwards.

mod common;

use std::collections::HashSet;
use std::fs;
use std::net::TcpStream;
use std::process::{Child, Command};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use common::*;

/// Sets the soft limit for open files of the process with `prlimit`.
fn set_open_file_limit(child: &Child, soft: u64) {
    let status = Command::new("prlimit")
        .arg("--pid")
        .arg(child.id().to_string())
        .arg(format!("--nofile={soft}:"))
        .status()
        .expect("prlimit (util-linux) is required for this test");
    assert!(status.success(), "prlimit failed");
}

/// Returns the current soft limit for open files of the process.
fn open_file_limit(child: &Child) -> u64 {
    let limits = fs::read_to_string(format!("/proc/{}/limits", child.id())).unwrap();
    let line = limits
        .lines()
        .find(|line| line.starts_with("Max open files"))
        .unwrap();
    line.split_whitespace().nth(3).unwrap().parse().unwrap()
}

/// Returns the file descriptor number the process gets for its next file:
/// the lowest one that is not in use.
fn next_fd(child: &Child) -> u64 {
    let used: HashSet<u64> = fs::read_dir(format!("/proc/{}/fd", child.id()))
        .unwrap()
        .map(|entry| {
            entry
                .unwrap()
                .file_name()
                .to_str()
                .unwrap()
                .parse()
                .unwrap()
        })
        .collect();
    (0..).find(|fd| !used.contains(fd)).unwrap()
}

#[test]
fn keeps_accepting_after_too_many_open_files() {
    let dir = TempDir::new();
    let port = free_port();
    let mut child = start(&dir, port, &[]);
    // The sender is dropped right away, so the reader never pauses.
    let (_, gate) = mpsc::channel();
    let lines = stdout_lines(&mut child, gate);
    wait_for_line(
        &lines,
        &format!(" INFO listening on 0.0.0.0:{port}"),
        &mut child,
    );

    // From now on, the file descriptor for an accepted connection exceeds the
    // limit: `accept` fails with EMFILE until the limit is raised again.
    let limit = open_file_limit(&child);
    set_open_file_limit(&child, next_fd(&child));
    // The handshake completes in the kernel; the connection waits in the
    // backlog until `accept` works again.
    let stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let client = stream.local_addr().unwrap();
    let warning = wait_for_line(&lines, " WARN ", &mut child);
    // Several failed attempts (one every 100 ms) without further warnings.
    thread::sleep(Duration::from_millis(500));
    set_open_file_limit(&child, limit);
    // The next lines must follow directly: no further warnings.
    let conn = lines.recv_timeout(TIMEOUT).unwrap();
    let recovery = lines.recv_timeout(TIMEOUT).unwrap();
    send_signal(&child, "TERM");
    let status = wait(&mut child);

    assert!(
        warning.contains(&format!(
            " WARN cannot accept connections on 0.0.0.0:{port}: Too many open files (os error 24); retrying every 100 ms"
        )),
        "{warning}"
    );
    assert!(conn.ends_with(&conn_suffix(client, port)), "{conn}");
    let prefix = format!(" INFO accepting connections on 0.0.0.0:{port} again after ");
    let count: u64 = recovery
        .split_once(&prefix)
        .and_then(|(_, rest)| rest.strip_suffix(" failed attempts"))
        .unwrap_or_else(|| panic!("{recovery}"))
        .parse()
        .unwrap();
    assert!(count >= 3, "{recovery}");
    assert_eq!(status.code(), Some(0), "stderr: {}", stderr(&mut child));
    // Only the shutdown line follows.
    let rest: Vec<String> = lines.iter().collect();
    assert_eq!(rest.len(), 1, "{rest:?}");
    assert!(rest[0].ends_with(" INFO received SIGTERM, shutting down"));
}
