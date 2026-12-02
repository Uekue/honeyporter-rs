//! TCP listeners: accept every connection, log it and close it immediately.
//!
//! No data is read from or written to a connection. Only completed TCP
//! handshakes are seen; half-open connections (SYN scans) never reach
//! `accept`.

use std::fmt;
use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::pin::pin;
use std::time::{Duration, Instant};

use tokio::net::TcpListener;
use tokio::task::JoinSet;

use crate::logging::log_connection;

/// Pause after a failed `accept` before trying again, so that a persistent
/// error (e.g. too many open files) does not cause a busy loop.
const ACCEPT_ERROR_PAUSE: Duration = Duration::from_millis(100);

/// While `accept` keeps failing, a reminder warning is logged at most this
/// often (instead of one warning per failed attempt).
const ACCEPT_ERROR_REMINDER: Duration = Duration::from_secs(60);

/// Ports could not be bound.
#[derive(Debug)]
pub enum BindError {
    /// A port could not be bound (default mode: startup stops at the first
    /// such port).
    Port {
        /// Address that could not be bound.
        addr: SocketAddr,
        /// Underlying I/O error.
        source: io::Error,
    },
    /// In "continue on bind error" mode, not a single port could be bound.
    NoPort,
}

impl fmt::Display for BindError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Port { addr, source } => write!(f, "cannot listen on {addr}: {source}"),
            Self::NoPort => write!(f, "no port could be bound"),
        }
    }
}

impl std::error::Error for BindError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Port { source, .. } => Some(source),
            Self::NoPort => None,
        }
    }
}

/// Binds a listener on all IPv4 addresses (`0.0.0.0`) for every port.
///
/// If a port cannot be bound (in use, no permission):
/// - by default, binding stops with [`BindError::Port`];
/// - with `continue_on_bind_error`, the port is skipped with a warning
///   (FR-11). If no port can be bound at all, [`BindError::NoPort`] is
///   returned (FR-11a).
///
/// # Errors
///
/// See above.
pub async fn bind_all(
    ports: &[u16],
    continue_on_bind_error: bool,
) -> Result<Vec<TcpListener>, BindError> {
    let mut listeners = Vec::with_capacity(ports.len());
    for &port in ports {
        let addr = SocketAddr::from((Ipv4Addr::UNSPECIFIED, port));
        match TcpListener::bind(addr).await {
            Ok(listener) => {
                tracing::info!("listening on {}", listener.local_addr().unwrap_or(addr));
                listeners.push(listener);
            }
            Err(source) if continue_on_bind_error => {
                tracing::warn!("skipping port {port}: cannot listen on {addr}: {source}");
            }
            Err(source) => return Err(BindError::Port { addr, source }),
        }
    }
    if listeners.is_empty() {
        return Err(BindError::NoPort);
    }
    Ok(listeners)
}

/// Every listener task has ended although no shutdown was requested; this
/// only happens if they all failed (panicked).
#[derive(Debug)]
pub struct ListenersStopped;

impl fmt::Display for ListenersStopped {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "all listeners stopped unexpectedly")
    }
}

impl std::error::Error for ListenersStopped {}

/// Serves all listeners, each in its own task, until `shutdown` completes
/// (FR-10).
///
/// On shutdown, all listener tasks are stopped and awaited before this
/// function returns. The listeners are closed, so no further connection is
/// accepted, and every connection accepted before has been logged, i.e. its
/// line is in the log queue.
///
/// # Errors
///
/// Returns [`ListenersStopped`] if every listener task has ended before
/// `shutdown` completed. A single failed task is logged and the others keep
/// running.
pub async fn run(
    listeners: Vec<TcpListener>,
    shutdown: impl Future<Output = ()>,
) -> Result<(), ListenersStopped> {
    let mut tasks = JoinSet::new();
    for listener in listeners {
        tasks.spawn(serve(listener));
    }
    let mut shutdown = pin!(shutdown);
    loop {
        tokio::select! {
            () = &mut shutdown => break,
            result = tasks.join_next() => match result {
                Some(Err(err)) => tracing::error!("listener task failed: {err}"),
                Some(Ok(())) => {}
                None => return Err(ListenersStopped),
            },
        }
    }
    // A task is only stopped at an `.await`, never while it logs a
    // connection: once it has ended, its last line is in the log queue.
    tasks.abort_all();
    while let Some(result) = tasks.join_next().await {
        match result {
            Err(err) if !err.is_cancelled() => {
                tracing::error!("listener task failed: {err}");
            }
            _ => {}
        }
    }
    Ok(())
}

/// Accepts connections on `listener` forever: every connection is logged as a
/// `CONN` line and closed immediately, without reading or writing any data.
///
/// Accept errors never end the loop (NFR-2a):
/// - errors of a single connection (e.g. reset by the peer before it was
///   accepted) are logged at `DEBUG` and the next connection is accepted
///   right away;
/// - other errors (e.g. too many open files) pause accepting for
///   [`ACCEPT_ERROR_PAUSE`]. They are reported as a warning when they start,
///   as a reminder at most every [`ACCEPT_ERROR_REMINDER`] while they last,
///   and once more when accepting works again.
pub async fn serve(listener: TcpListener) {
    // Fallback for the destination address if it cannot be determined for a
    // single connection; the connection is logged in any case.
    let listen_addr = listener
        .local_addr()
        .unwrap_or_else(|_| SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0)));
    let mut failures = AcceptFailures::default();
    loop {
        match listener.accept().await {
            Ok((stream, peer)) => {
                let local = stream.local_addr().unwrap_or(listen_addr);
                // Logging may block while the log queue is full
                // (backpressure); no further connection is accepted meanwhile.
                log_connection(peer, local);
                drop(stream);
                if let Some(count) = failures.success() {
                    tracing::info!(
                        "accepting connections on {listen_addr} again after {count} failed attempts"
                    );
                }
            }
            Err(err) if is_connection_error(&err) => {
                tracing::debug!("connection on {listen_addr} failed before it was accepted: {err}");
            }
            Err(err) => {
                match failures.failure(Instant::now()) {
                    Report::First => tracing::warn!(
                        "cannot accept connections on {listen_addr}: {err}; retrying every {} ms",
                        ACCEPT_ERROR_PAUSE.as_millis()
                    ),
                    Report::Reminder(count) => tracing::warn!(
                        "still cannot accept connections on {listen_addr}: {err}; {count} failed attempts so far"
                    ),
                    Report::Silent => {}
                }
                tokio::time::sleep(ACCEPT_ERROR_PAUSE).await;
            }
        }
    }
}

/// Returns `true` for `accept` errors that only affect a single pending
/// connection. Linux reports pending network errors of the new connection
/// through `accept` (see `accept(2)`); retrying immediately is correct for
/// them, and a pause would let a peer slow down accepting on purpose.
fn is_connection_error(err: &io::Error) -> bool {
    use io::ErrorKind::{
        ConnectionAborted, ConnectionReset, HostUnreachable, Interrupted, NetworkDown,
        NetworkUnreachable, PermissionDenied, TimedOut,
    };
    // `PermissionDenied`: firewall rules forbid the connection (`EPERM`).
    matches!(
        err.kind(),
        ConnectionAborted
            | ConnectionReset
            | HostUnreachable
            | Interrupted
            | NetworkDown
            | NetworkUnreachable
            | PermissionDenied
            | TimedOut
    )
}

/// What to report for a failed `accept`.
#[derive(Debug, PartialEq, Eq)]
enum Report {
    /// The first failure after a success: warn.
    First,
    /// Still failing and the last report is [`ACCEPT_ERROR_REMINDER`] ago:
    /// warn again, with the number of failures so far.
    Reminder(u64),
    /// Already reported recently.
    Silent,
}

/// Consecutive `accept` failures that are not connection errors, used to
/// limit how often they are reported.
#[derive(Debug, Default)]
struct AcceptFailures {
    /// Number of consecutive failures.
    count: u64,
    /// When the last warning was logged; `None` while not failing.
    last_report: Option<Instant>,
}

impl AcceptFailures {
    /// Records a failure at `now`.
    fn failure(&mut self, now: Instant) -> Report {
        self.count += 1;
        match self.last_report {
            None => {
                self.last_report = Some(now);
                Report::First
            }
            Some(last) if now.duration_since(last) >= ACCEPT_ERROR_REMINDER => {
                self.last_report = Some(now);
                Report::Reminder(self.count)
            }
            Some(_) => Report::Silent,
        }
    }

    /// Records a success. Returns the number of preceding failures if there
    /// were any, i.e. if the recovery should be reported.
    fn success(&mut self) -> Option<u64> {
        self.last_report = None;
        match std::mem::take(&mut self.count) {
            0 => None,
            count => Some(count),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::LogLevel;
    use crate::logging::test_support::test_subscriber;
    use std::io::{ErrorKind, Read, Write};

    /// Connects to `127.0.0.1:port`, optionally sends `data`, and reads until
    /// the server closes the connection. Returns the client address and the
    /// bytes received from the server.
    async fn connect_and_read(port: u16, data: &'static [u8]) -> (SocketAddr, Vec<u8>) {
        tokio::task::spawn_blocking(move || {
            let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let client = stream.local_addr().unwrap();
            if !data.is_empty() {
                // The server may already have closed the connection.
                let _ = stream.write_all(data);
            }
            let mut received = Vec::new();
            match stream.read_to_end(&mut received) {
                Ok(_) => {}
                // Closing with unread data makes the kernel send a reset.
                Err(err) if err.kind() == ErrorKind::ConnectionReset => {}
                Err(err) => panic!("unexpected read error: {err}"),
            }
            (client, received)
        })
        .await
        .unwrap()
    }

    fn conn_line(client: SocketAddr, port: u16) -> String {
        format!(
            "2026-12-01T10:15:03Z CONN src_ip=127.0.0.1 src_port={} dst_ip=127.0.0.1 dst_port={port}\n",
            client.port()
        )
    }

    #[tokio::test]
    async fn logs_and_closes_every_connection() {
        let (subscriber, log) = test_subscriber(LogLevel::Info);
        let _guard = tracing::subscriber::set_default(subscriber);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(serve(listener));

        let (first, received_first) = connect_and_read(port, b"").await;
        let (second, received_second) = connect_and_read(port, b"GET / HTTP/1.0\r\n\r\n").await;

        assert!(received_first.is_empty());
        assert!(received_second.is_empty());
        assert_eq!(
            log.contents(),
            conn_line(first, port) + &conn_line(second, port)
        );
    }

    #[tokio::test]
    async fn bind_all_listens_on_all_ipv4_addresses() {
        let (subscriber, log) = test_subscriber(LogLevel::Info);
        let _guard = tracing::subscriber::set_default(subscriber);
        let listeners = bind_all(&[0, 0], false).await.unwrap();
        let ports: Vec<u16> = listeners
            .iter()
            .map(|listener| {
                let addr = listener.local_addr().unwrap();
                assert!(addr.ip().is_unspecified(), "{addr}");
                addr.port()
            })
            .collect();
        tokio::spawn(run(listeners, std::future::pending()));

        let (client, _) = connect_and_read(ports[1], b"").await;

        assert_eq!(
            log.contents(),
            format!(
                "2026-12-01T10:15:03Z INFO listening on 0.0.0.0:{}\n\
                 2026-12-01T10:15:03Z INFO listening on 0.0.0.0:{}\n{}",
                ports[0],
                ports[1],
                conn_line(client, ports[1])
            )
        );
    }

    #[tokio::test]
    async fn run_stops_accepting_on_shutdown() {
        let (subscriber, log) = test_subscriber(LogLevel::Info);
        let _guard = tracing::subscriber::set_default(subscriber);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
        let running = tokio::spawn(run(vec![listener], async {
            let _ = stopped.await;
        }));

        let (client, _) = connect_and_read(port, b"").await;
        stop.send(()).unwrap();
        let result = tokio::time::timeout(Duration::from_secs(5), running)
            .await
            .expect("run did not return after shutdown")
            .unwrap();

        assert!(result.is_ok());
        // The listener is closed: further connections are refused.
        let err = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::ConnectionRefused);
        assert_eq!(log.contents(), conn_line(client, port));
    }

    #[test]
    fn reports_accept_failures_only_at_start_and_as_reminder() {
        let start = Instant::now();
        let mut failures = AcceptFailures::default();

        assert_eq!(failures.failure(start), Report::First);
        assert_eq!(failures.failure(start + ACCEPT_ERROR_PAUSE), Report::Silent);
        let almost = start + ACCEPT_ERROR_REMINDER - Duration::from_millis(1);
        assert_eq!(failures.failure(almost), Report::Silent);
        let reminder = start + ACCEPT_ERROR_REMINDER;
        assert_eq!(failures.failure(reminder), Report::Reminder(4));
        // The next reminder is due one interval after the previous one.
        assert_eq!(
            failures.failure(reminder + ACCEPT_ERROR_PAUSE),
            Report::Silent
        );
        assert_eq!(
            failures.failure(reminder + ACCEPT_ERROR_REMINDER),
            Report::Reminder(6)
        );
    }

    #[test]
    fn reports_recovery_once_and_starts_over() {
        let now = Instant::now();
        let mut failures = AcceptFailures::default();

        assert_eq!(failures.success(), None);
        failures.failure(now);
        failures.failure(now);
        assert_eq!(failures.success(), Some(2));
        assert_eq!(failures.success(), None);
        assert_eq!(failures.failure(now), Report::First);
    }

    #[test]
    fn classifies_accept_errors() {
        for kind in [ErrorKind::ConnectionAborted, ErrorKind::ConnectionReset] {
            assert!(is_connection_error(&io::Error::from(kind)), "{kind:?}");
        }
        // EMFILE (too many open files): not a connection error.
        assert!(!is_connection_error(&io::Error::from_raw_os_error(24)));
        assert!(!is_connection_error(&io::Error::from(
            ErrorKind::OutOfMemory
        )));
    }

    /// Occupies a free port on `0.0.0.0` for as long as the listener lives.
    fn occupy_port() -> (std::net::TcpListener, u16) {
        let occupied = std::net::TcpListener::bind("0.0.0.0:0").unwrap();
        let port = occupied.local_addr().unwrap().port();
        (occupied, port)
    }

    #[tokio::test]
    async fn bind_all_stops_at_the_port_in_use_by_default() {
        let (subscriber, log) = test_subscriber(LogLevel::Info);
        let _guard = tracing::subscriber::set_default(subscriber);
        let (_occupied, port) = occupy_port();

        let err = bind_all(&[port, 0], false).await.unwrap_err();

        let BindError::Port { addr, source } = &err else {
            panic!("unexpected error: {err:?}");
        };
        assert_eq!(*addr, SocketAddr::from((Ipv4Addr::UNSPECIFIED, port)));
        assert_eq!(source.kind(), ErrorKind::AddrInUse);
        assert_eq!(
            err.to_string(),
            format!("cannot listen on 0.0.0.0:{port}: {source}")
        );
        // Binding stopped at the first port; the second one was not tried.
        assert_eq!(log.contents(), "");
    }

    #[tokio::test]
    async fn bind_all_skips_the_port_in_use_when_continuing() {
        let (subscriber, log) = test_subscriber(LogLevel::Info);
        let _guard = tracing::subscriber::set_default(subscriber);
        let (_occupied, occupied_port) = occupy_port();

        let listeners = bind_all(&[occupied_port, 0], true).await.unwrap();

        assert_eq!(listeners.len(), 1);
        let port = listeners[0].local_addr().unwrap().port();
        tokio::spawn(run(listeners, std::future::pending()));
        let (client, _) = connect_and_read(port, b"").await;

        let log = log.contents();
        let lines: Vec<&str> = log.lines().collect();
        assert_eq!(lines.len(), 3, "{log}");
        assert!(
            lines[0].starts_with(&format!(
                "2026-12-01T10:15:03Z WARN skipping port {occupied_port}: cannot listen on 0.0.0.0:{occupied_port}: "
            )),
            "{log}"
        );
        assert_eq!(
            lines[1..].join("\n") + "\n",
            format!(
                "2026-12-01T10:15:03Z INFO listening on 0.0.0.0:{port}\n{}",
                conn_line(client, port)
            )
        );
    }

    #[tokio::test]
    async fn bind_all_fails_when_no_port_can_be_bound() {
        let (subscriber, log) = test_subscriber(LogLevel::Info);
        let _guard = tracing::subscriber::set_default(subscriber);
        let (_first, first) = occupy_port();
        let (_second, second) = occupy_port();

        let err = bind_all(&[first, second], true).await.unwrap_err();

        assert!(matches!(err, BindError::NoPort), "{err:?}");
        assert_eq!(err.to_string(), "no port could be bound");
        let log = log.contents();
        assert_eq!(log.lines().count(), 2, "{log}");
        assert!(
            log.lines()
                .all(|line| line.contains(" WARN skipping port ")),
            "{log}"
        );
    }
}
