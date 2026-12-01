//! honeyporter: a simple TCP honeypot that logs connections for fail2ban.

mod cli;
mod config;

use std::process::ExitCode;

use clap::Parser;

use crate::cli::Cli;
use crate::config::Config;

/// Exit code for an invalid configuration. Matches the code clap uses for
/// invalid command-line arguments.
const EXIT_INVALID_CONFIG: u8 = 2;

fn main() -> ExitCode {
    let cli = Cli::parse();
    let _config = match Config::from_cli(cli) {
        Ok(config) => config,
        Err(err) => {
            eprintln!("error: {err}");
            return ExitCode::from(EXIT_INVALID_CONFIG);
        }
    };
    // Listeners are started here once implemented (#6).
    ExitCode::SUCCESS
}
