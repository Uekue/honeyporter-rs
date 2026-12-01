//! honeyporter: a simple TCP honeypot that logs connections for fail2ban.

mod cli;
mod config;
mod config_file;
mod listener;
mod logging;

use std::process::ExitCode;

use clap::Parser;

use crate::cli::Cli;
use crate::config::Config;

/// Exit code for an error during startup, e.g. the log file cannot be opened
/// or a port cannot be bound.
const EXIT_STARTUP_ERROR: u8 = 1;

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
    // Keep the guard until the end of `main`: dropping it flushes queued lines.
    let _log_guard = match logging::init(&config) {
        Ok(guard) => guard,
        Err(err) => {
            eprintln!("error: {err}");
            return ExitCode::from(EXIT_STARTUP_ERROR);
        }
    };

    tracing::info!("starting honeyporter {}", env!("CARGO_PKG_VERSION"));
    let listeners = match listener::bind_all(&config.ports, config.continue_on_bind_error).await {
        Ok(listeners) => listeners,
        Err(err) => {
            tracing::error!("{err}");
            return ExitCode::from(EXIT_STARTUP_ERROR);
        }
    };
    listener::run(listeners).await;
    ExitCode::SUCCESS
}
