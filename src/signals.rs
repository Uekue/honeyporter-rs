//! Unix signal handling.

use std::io;

use tokio::signal::unix::{SignalKind, signal};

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
