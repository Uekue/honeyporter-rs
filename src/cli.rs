//! Command-line interface definition.
//!
//! All options are optional at parse level, because their values may also come
//! from the configuration file. Validation of the combined values happens in
//! [`crate::config::Config`].

use std::path::PathBuf;

use clap::Parser;

/// Simple TCP honeypot: accepts connections on the configured ports, closes
/// them immediately and logs every connection for fail2ban.
// The doc comment above is shown by `--help`; keep it user-facing.
#[derive(Debug, Default, Parser)]
#[command(version)]
pub struct Cli {
    /// TCP port to listen on. Can be given multiple times.
    #[arg(long = "port", value_name = "PORT", value_parser = clap::value_parser!(u16).range(1..))]
    pub ports: Vec<u16>,

    /// Skip ports that cannot be bound instead of exiting.
    #[arg(long)]
    pub continue_on_bind_error: bool,

    /// Write the connection log to this file instead of stdout.
    #[arg(long, value_name = "PATH")]
    pub log_file: Option<PathBuf>,

    /// Read this configuration file instead of the default one.
    #[arg(long, value_name = "PATH")]
    pub config: Option<PathBuf>,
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
        assert!(!cli.continue_on_bind_error);
        assert_eq!(cli.log_file, None);
        assert_eq!(cli.config, None);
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
        assert!(cli.continue_on_bind_error);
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
    fn help_documents_all_options() {
        let help = Cli::command().render_long_help().to_string();
        for option in [
            "--port",
            "--continue-on-bind-error",
            "--log-file",
            "--config",
        ] {
            assert!(help.contains(option), "help is missing {option}");
        }
    }
}
