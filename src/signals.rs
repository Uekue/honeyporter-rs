//! Unix signal handling.

use std::io;

use tokio::signal::unix::{Signal, SignalKind, signal};

use crate::log_file::ReopenHandle;

/// Starts a task that reopens the log file on `SIGHUP` (logrotate `create`
/// mode, `systemctl reload`).
///
/// Without a log file (`reopen` is `None`), `SIGHUP` is ignored. The handler
/// is installed in both cases, because the default action of `SIGHUP` would
/// terminate the process.
///
/// # Errors
///
/// Returns the I/O error if the signal handler cannot be installed.
pub fn spawn_sighup_handler(reopen: Option<ReopenHandle>) -> io::Result<()> {
    let mut hangup = signal(SignalKind::hangup())?;
    tokio::spawn(async move {
        while hangup.recv().await.is_some() {
            match &reopen {
                Some(handle) => {
                    handle.request();
                    // The reopen happens before this line is written, so it is
                    // the first line in the new file.
                    tracing::info!("reopened log file after SIGHUP");
                }
                None => tracing::debug!("ignoring SIGHUP: logging to stdout"),
            }
        }
    });
    Ok(())
}

/// Handlers for the signals that stop HoneyPorter: `SIGINT` (Ctrl+C) and
/// `SIGTERM` (`systemctl stop`).
///
/// Install them early: from then on, these signals no longer terminate the
/// process immediately, but are delivered to [`ShutdownSignals::wait`].
pub struct ShutdownSignals {
    interrupt: Signal,
    terminate: Signal,
}

impl ShutdownSignals {
    /// Installs the handlers.
    ///
    /// # Errors
    ///
    /// Returns the I/O error if a signal handler cannot be installed.
    pub fn install() -> io::Result<Self> {
        Ok(Self {
            interrupt: signal(SignalKind::interrupt())?,
            terminate: signal(SignalKind::terminate())?,
        })
    }

    /// Waits for `SIGINT` or `SIGTERM` (including one received since
    /// [`install`](Self::install)) and logs it.
    pub async fn wait(mut self) {
        let name = tokio::select! {
            _ = self.interrupt.recv() => "SIGINT",
            _ = self.terminate.recv() => "SIGTERM",
        };
        tracing::info!("received {name}, shutting down");
    }
}
