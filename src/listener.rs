//! TCP listeners: accept every connection, log it and close it immediately.
//!
//! No data is read from or written to a connection. Only completed TCP
//! handshakes are seen; half-open connections (SYN scans) never reach
//! `accept`.

use std::fmt;
use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use tokio::net::TcpListener;
use tokio::task::JoinSet;

use crate::logging::log_connection;

/// Pause after a failed `accept` before trying again, so that a persistent
/// error (e.g. too many open files) does not cause a busy loop.
const ACCEPT_ERROR_PAUSE: Duration = Duration::from_millis(100);

/// A port could not be bound.
#[derive(Debug)]
pub struct BindError {
    /// Address that could not be bound.
    pub addr: SocketAddr,
    /// Underlying I/O error.
    pub source: io::Error,
}

impl fmt::Display for BindError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "cannot listen on {}: {}", self.addr, self.source)
    }
}

impl std::error::Error for BindError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.source)
    }
}

/// Binds a listener on all IPv4 addresses (`0.0.0.0`) for every port.
///
/// # Errors
///
/// Returns a [`BindError`] for the first port that cannot be bound.
pub async fn bind_all(ports: &[u16]) -> Result<Vec<TcpListener>, BindError> {
    let mut listeners = Vec::with_capacity(ports.len());
    for &port in ports {
        let addr = SocketAddr::from((Ipv4Addr::UNSPECIFIED, port));
        let listener = TcpListener::bind(addr)
            .await
            .map_err(|source| BindError { addr, source })?;
        tracing::info!("listening on {}", listener.local_addr().unwrap_or(addr));
        listeners.push(listener);
    }
    Ok(listeners)
}

/// Serves all listeners, each in its own task. Runs until every task has
/// ended, which normally never happens.
pub async fn run(listeners: Vec<TcpListener>) {
    let mut tasks = JoinSet::new();
    for listener in listeners {
        tasks.spawn(serve(listener));
    }
    while let Some(result) = tasks.join_next().await {
        if let Err(err) = result {
            tracing::error!("listener task failed: {err}");
        }
    }
}

/// Accepts connections on `listener` forever: every connection is logged as a
/// `CONN` line and closed immediately, without reading or writing any data.
pub async fn serve(listener: TcpListener) {
    // Fallback for the destination address if it cannot be determined for a
    // single connection; the connection is logged in any case.
    let listen_addr = listener
        .local_addr()
        .unwrap_or_else(|_| SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0)));
    loop {
        match listener.accept().await {
            Ok((stream, peer)) => {
                let local = stream.local_addr().unwrap_or(listen_addr);
                // Logging may block while the log queue is full
                // (backpressure); no further connection is accepted meanwhile.
                log_connection(peer, local);
                drop(stream);
            }
            Err(err) => {
                tracing::warn!("cannot accept connection on {listen_addr}: {err}");
                tokio::time::sleep(ACCEPT_ERROR_PAUSE).await;
            }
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
        let listeners = bind_all(&[0, 0]).await.unwrap();
        let ports: Vec<u16> = listeners
            .iter()
            .map(|listener| {
                let addr = listener.local_addr().unwrap();
                assert!(addr.ip().is_unspecified(), "{addr}");
                addr.port()
            })
            .collect();
        tokio::spawn(run(listeners));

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
    async fn bind_all_reports_the_port_in_use() {
        let occupied = std::net::TcpListener::bind("0.0.0.0:0").unwrap();
        let port = occupied.local_addr().unwrap().port();

        let err = bind_all(&[port]).await.unwrap_err();

        assert_eq!(err.addr, SocketAddr::from((Ipv4Addr::UNSPECIFIED, port)));
        assert_eq!(err.source.kind(), ErrorKind::AddrInUse);
        assert_eq!(
            err.to_string(),
            format!("cannot listen on 0.0.0.0:{port}: {}", err.source)
        );
    }
}
