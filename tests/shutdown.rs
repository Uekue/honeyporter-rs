//! End-to-end tests of the `honeyporter` binary: graceful shutdown on
//! `SIGINT`/`SIGTERM` (FR-10).
//!
//! Each test starts the binary on a free port, connects to it, sends a signal
//! with `kill` and checks the exit code and that no log line was lost.

mod common;

use std::fs;
use std::net::SocketAddr;
use std::sync::mpsc;

use common::*;

#[test]
fn sigterm_flushes_every_queued_line_and_exits_with_zero() {
    // Far more lines than fit into the stdout pipe buffer (64 KiB on Linux),
    // but fewer than the log queue holds (10 000), so HoneyPorter does not
    // block on backpressure.
    const CONNECTIONS: usize = 2_000;
    let dir = TempDir::new();
    let port = free_port();
    let mut child = start(&dir, port, &[]);
    let (release, gate) = mpsc::channel();
    let lines = stdout_lines(&mut child, gate);
    wait_for_line(
        &lines,
        &format!(" INFO listening on 0.0.0.0:{port}"),
        &mut child,
    );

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
