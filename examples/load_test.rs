//! Simple load test for HoneyPorter: opens many TCP connections in parallel
//! and waits for each to be closed by the server.
//!
//! ```text
//! cargo run --release --example load_test -- <host:port> [connections] [threads]
//! ```
//!
//! Defaults: 10 000 connections, 50 threads. Prints the number of completed
//! and failed connections and the rate. See `docs/load-test.md` for the full
//! procedure (memory, `TIME_WAIT`, log line count).

use std::io::{ErrorKind, Read};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

const USAGE: &str = "usage: load_test <host:port> [connections] [threads]";

/// Opens one connection and reads until the server closes it.
fn connect_once(addr: SocketAddr) -> std::io::Result<()> {
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(5))?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut buf = [0; 64];
    loop {
        match stream.read(&mut buf) {
            Ok(0) => return Ok(()),
            Ok(_) => {}
            Err(err) if err.kind() == ErrorKind::ConnectionReset => return Ok(()),
            Err(err) => return Err(err),
        }
    }
}

fn parse_args() -> Result<(SocketAddr, usize, usize), String> {
    let mut args = std::env::args().skip(1);
    let addr = args
        .next()
        .ok_or(USAGE)?
        .to_socket_addrs()
        .map_err(|err| format!("invalid address: {err}"))?
        .next()
        .ok_or("address resolves to nothing")?;
    let mut number = |default: usize| -> Result<usize, String> {
        match args.next() {
            None => Ok(default),
            Some(value) => match value.parse() {
                Ok(0) | Err(_) => Err(format!("invalid number: {value}\n{USAGE}")),
                Ok(n) => Ok(n),
            },
        }
    };
    let connections = number(10_000)?;
    let threads = number(50)?;
    Ok((addr, connections, threads))
}

fn main() -> ExitCode {
    let (addr, connections, threads) = match parse_args() {
        Ok(args) => args,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::from(2);
        }
    };
    let next = Arc::new(AtomicUsize::new(0));
    let failed = Arc::new(AtomicUsize::new(0));
    let start = Instant::now();
    let workers: Vec<_> = (0..threads)
        .map(|_| {
            let next = Arc::clone(&next);
            let failed = Arc::clone(&failed);
            thread::spawn(move || {
                while next.fetch_add(1, Ordering::Relaxed) < connections {
                    if let Err(err) = connect_once(addr) {
                        // Print only the first few errors.
                        if failed.fetch_add(1, Ordering::Relaxed) < 10 {
                            eprintln!("connection failed: {err}");
                        }
                    }
                }
            })
        })
        .collect();
    for worker in workers {
        worker.join().unwrap();
    }
    let elapsed = start.elapsed();
    let failed = failed.load(Ordering::Relaxed);
    println!(
        "{} connections completed, {failed} failed in {:.1} s ({:.0} connections/s)",
        connections - failed,
        elapsed.as_secs_f64(),
        connections as f64 / elapsed.as_secs_f64()
    );
    if failed == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
