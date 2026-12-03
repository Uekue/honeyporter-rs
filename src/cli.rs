//! Command-line interface definition.
//!
//! All options are optional at parse level, because their values may also come
//! from the configuration file. Validation of the combined values happens in
//! [`crate::config::Config`].

use std::path::PathBuf;

use clap::{ArgAction, Parser};

use crate::config::LogLevel;

/// Simple TCP honeypot: accepts connections on the configured ports, closes
/// them immediately and logs every connection for fail2ban.
///
/// honeyporter listens on TCP ports where no real service runs. When a TCP
/// handshake completes, it closes the connection immediately, without sending
/// or reading any data, and writes one log line. fail2ban reads the log and
/// bans the source address; honeyporter itself does not ban anyone.
///
/// Only completed TCP handshakes are detected; half-open SYN scans are not
/// logged. honeyporter listens on IPv4 on all local addresses.
// The doc comment above is user-facing: its first paragraph is shown by `-h`
// and in the NAME section of the man page, all paragraphs by `--help` and in
// the DESCRIPTION section of the man page.
#[derive(Debug, Default, Parser)]
#[command(version)]
pub struct Cli {
    /// TCP port to listen on. Can be given multiple times.
    #[arg(long = "port", value_name = "PORT", value_parser = clap::value_parser!(u16).range(1..))]
    pub ports: Vec<u16>,

    /// Skip ports that cannot be bound instead of exiting.
    #[arg(long, conflicts_with = "halt_on_bind_error")]
    pub continue_on_bind_error: bool,

    /// Exit if a port cannot be bound (default). Overrides
    /// continue_on_bind_error = true from the configuration file.
    #[arg(long)]
    pub halt_on_bind_error: bool,

    /// Write the log to this file instead of stdout.
    #[arg(long, value_name = "PATH")]
    pub log_file: Option<PathBuf>,

    /// Read this configuration file instead of the default one.
    #[arg(long, value_name = "PATH")]
    pub config: Option<PathBuf>,

    /// Show more log messages (-v: debug, -vv: trace). Connection events are
    /// always logged.
    #[arg(short, long, action = ArgAction::Count, conflicts_with = "quiet")]
    pub verbose: u8,

    /// Show fewer log messages (-q: warnings and errors, -qq: errors only).
    /// Connection events are always logged.
    #[arg(short, long, action = ArgAction::Count)]
    pub quiet: u8,
}

impl Cli {
    /// Bind error behavior selected with `--continue-on-bind-error` or
    /// `--halt-on-bind-error`, or `None` if neither was given.
    pub fn continue_on_bind_error(&self) -> Option<bool> {
        match (self.continue_on_bind_error, self.halt_on_bind_error) {
            (true, _) => Some(true),
            (false, true) => Some(false),
            (false, false) => None,
        }
    }

    /// Log level selected with `-v`/`-q`, or `None` if neither was given.
    ///
    /// Repeating an option beyond the last level keeps that level
    /// (`-vvv` is the same as `-vv`).
    pub fn log_level(&self) -> Option<LogLevel> {
        match (self.verbose, self.quiet) {
            (0, 0) => None,
            (1, _) => Some(LogLevel::Debug),
            (2.., _) => Some(LogLevel::Trace),
            (0, 1) => Some(LogLevel::Warn),
            (0, 2..) => Some(LogLevel::Error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    fn parse(args: &[&str]) -> Result<Cli, clap::Error> {
        Cli::try_parse_from(std::iter::once("honeyporter").chain(args.iter().copied()))
    }

    #[test]
    fn command_definition_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn defaults_without_arguments() {
        let cli = parse(&[]).unwrap();
        assert!(cli.ports.is_empty());
        assert_eq!(cli.continue_on_bind_error(), None);
        assert_eq!(cli.log_file, None);
        assert_eq!(cli.config, None);
        assert_eq!(cli.log_level(), None);
    }

    #[test]
    fn parses_all_options() {
        let cli = parse(&[
            "--port",
            "23",
            "--port",
            "2323",
            "--continue-on-bind-error",
            "--log-file",
            "/var/log/honeyporter/honeyporter.log",
            "--config",
            "/tmp/honeyporter.toml",
        ])
        .unwrap();
        assert_eq!(cli.ports, vec![23, 2323]);
        assert_eq!(cli.continue_on_bind_error(), Some(true));
        assert_eq!(
            cli.log_file,
            Some(PathBuf::from("/var/log/honeyporter/honeyporter.log"))
        );
        assert_eq!(cli.config, Some(PathBuf::from("/tmp/honeyporter.toml")));
    }

    #[test]
    fn rejects_port_out_of_range() {
        assert!(parse(&["--port", "70000"]).is_err());
    }

    #[test]
    fn rejects_port_zero() {
        assert!(parse(&["--port", "0"]).is_err());
    }

    #[test]
    fn rejects_non_numeric_port() {
        assert!(parse(&["--port", "telnet"]).is_err());
    }

    #[test]
    fn halt_on_bind_error_selects_halting() {
        let cli = parse(&["--halt-on-bind-error"]).unwrap();
        assert_eq!(cli.continue_on_bind_error(), Some(false));
    }

    #[test]
    fn rejects_continue_together_with_halt() {
        assert!(parse(&["--continue-on-bind-error", "--halt-on-bind-error"]).is_err());
    }

    #[test]
    fn verbose_and_quiet_select_log_level() {
        let cases = [
            ("-v", LogLevel::Debug),
            ("-vv", LogLevel::Trace),
            ("-vvv", LogLevel::Trace),
            ("-q", LogLevel::Warn),
            ("-qq", LogLevel::Error),
            ("-qqq", LogLevel::Error),
        ];
        for (arg, expected) in cases {
            assert_eq!(parse(&[arg]).unwrap().log_level(), Some(expected), "{arg}");
        }
    }

    #[test]
    fn long_forms_can_be_repeated() {
        let cli = parse(&["--verbose", "--verbose"]).unwrap();
        assert_eq!(cli.log_level(), Some(LogLevel::Trace));
    }

    #[test]
    fn rejects_verbose_together_with_quiet() {
        assert!(parse(&["-v", "-q"]).is_err());
    }

    #[test]
    fn help_documents_all_options() {
        let help = Cli::command().render_long_help().to_string();
        for option in [
            "--port",
            "--continue-on-bind-error",
            "--halt-on-bind-error",
            "--log-file",
            "--config",
            "--verbose",
            "--quiet",
        ] {
            assert!(help.contains(option), "help is missing {option}");
        }
    }
}
