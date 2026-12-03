//! honeyporter: a simple TCP honeypot that logs connections for fail2ban.

mod cli;
mod config;
mod config_file;
mod listener;
mod log_file;
mod logging;
#[cfg(test)]
mod man;
mod signals;

use std::process::ExitCode;

use clap::Parser;

use crate::cli::Cli;
use crate::config::Config;

/// Exit code for an error during startup, e.g. the log file cannot be opened
/// or a port cannot be bound.
const EXIT_STARTUP_ERROR: u8 = 1;

/// Exit code for an error at runtime (FR-18: same code as startup errors).
const EXIT_RUNTIME_ERROR: u8 = 1;

/// Exit code for an invalid configuration. Matches the code clap uses for
/// invalid command-line arguments.
const EXIT_INVALID_CONFIG: u8 = 2;

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    // Errors before the logger is set up go directly to stderr.
    let config = match Config::load(cli) {
        Ok(config) => config,
        Err(err) => {
            eprintln!("error: {err}");
            return ExitCode::from(EXIT_INVALID_CONFIG);
        }
    };
    let logging = match logging::init(&config) {
        Ok(logging) => logging,
        Err(err) => {
            eprintln!("error: {err}");
            return ExitCode::from(EXIT_STARTUP_ERROR);
        }
    };
    // Keep the guard until the end of `main`: dropping it flushes queued lines
    // (waiting at most about 1 s, a limit of `tracing-appender`).
    let _log_guard = logging.guard;

    tracing::info!("starting honeyporter {}", env!("CARGO_PKG_VERSION"));
    if let Err(err) = signals::spawn_sighup_handler(logging.reopen) {
        tracing::error!("cannot install SIGHUP handler: {err}");
        return ExitCode::from(EXIT_STARTUP_ERROR);
    }
    // Installed before binding, so that a stop request during startup is not
    // lost: it ends `run` right away.
    let shutdown = match signals::ShutdownSignals::install() {
        Ok(shutdown) => shutdown,
        Err(err) => {
            tracing::error!("cannot install SIGINT/SIGTERM handlers: {err}");
            return ExitCode::from(EXIT_STARTUP_ERROR);
        }
    };
    let listeners = match listener::bind_all(&config.ports, config.continue_on_bind_error).await {
        Ok(listeners) => listeners,
        Err(err) => {
            tracing::error!("{err}");
            return ExitCode::from(EXIT_STARTUP_ERROR);
        }
    };
    match listener::run(listeners, shutdown.wait()).await {
        // Dropping `_log_guard` at the end of `main` writes all queued lines.
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            tracing::error!("{err}");
            ExitCode::from(EXIT_RUNTIME_ERROR)
        }
    }
}
