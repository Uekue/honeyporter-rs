//! Validated runtime configuration.
//!
//! Values come from the command line and the configuration file. Command-line
//! values take precedence; see [`Config::from_sources`].

use std::collections::HashSet;
use std::fmt;
use std::io;
use std::path::PathBuf;

use serde::Deserialize;

use crate::cli::Cli;
use crate::config_file::{self, FileConfig};

/// Destination of the log (connection events and operational messages).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogTarget {
    /// Write to standard output (default).
    Stdout,
    /// Append to the given file.
    File(PathBuf),
}

/// Level of operational log messages (startup, warnings, errors).
///
/// Connection events are always logged, independent of this level. In the
/// configuration file, levels are written in lowercase (`"warn"`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    /// Errors only.
    Error,
    /// Warnings and errors.
    Warn,
    /// Informational messages, warnings and errors (default).
    #[default]
    Info,
    /// Additional debug messages.
    Debug,
    /// All messages, including traces.
    Trace,
}

/// Validated runtime configuration.
///
/// A `Config` always contains at least one port, no port `0` and no duplicate
/// ports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// Ports to listen on, in the configured order.
    pub ports: Vec<u16>,
    /// Skip ports that cannot be bound instead of exiting.
    pub continue_on_bind_error: bool,
    /// Destination of the log.
    pub log_target: LogTarget,
    /// Level of operational log messages.
    pub log_level: LogLevel,
}

/// Reasons why a configuration is invalid.
#[derive(Debug)]
pub enum ConfigError {
    /// No port is configured.
    NoPorts,
    /// A port outside the range 1–65535 is configured.
    InvalidPort(u16),
    /// The same port is configured more than once.
    DuplicatePort(u16),
    /// The configuration file cannot be read.
    ReadFile {
        /// Path of the configuration file.
        path: PathBuf,
        /// Underlying I/O error.
        source: io::Error,
    },
    /// The configuration file is not valid TOML or contains invalid keys or
    /// values.
    ParseFile {
        /// Path of the configuration file.
        path: PathBuf,
        /// Description of the problem, including its position in the file.
        message: String,
    },
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoPorts => write!(
                f,
                "no port configured; use --port <PORT> or `ports` in the configuration file"
            ),
            Self::InvalidPort(port) => {
                write!(f, "invalid port {port}: ports must be between 1 and 65535")
            }
            Self::DuplicatePort(port) => write!(f, "port {port} is configured more than once"),
            Self::ReadFile { path, source } => {
                write!(
                    f,
                    "cannot read configuration file {}: {source}",
                    path.display()
                )
            }
            Self::ParseFile { path, message } => {
                write!(
                    f,
                    "invalid configuration file {}: {message}",
                    path.display()
                )
            }
        }
    }
}

impl std::error::Error for ConfigError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::ReadFile { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl Config {
    /// Reads the configuration file (see [`config_file::load`]) and combines
    /// it with the command-line arguments.
    ///
    /// # Errors
    ///
    /// Returns a [`ConfigError`] if the configuration file cannot be read or
    /// parsed, or if the combined configuration is invalid.
    pub fn load(cli: Cli) -> Result<Self, ConfigError> {
        let file = config_file::load(cli.config.as_deref())?;
        Self::from_sources(cli, file)
    }

    /// Combines command-line arguments and configuration file and validates
    /// the result.
    ///
    /// Command-line values take precedence. A port list given on the command
    /// line replaces the list from the file.
    ///
    /// # Errors
    ///
    /// Returns a [`ConfigError`] if the port list is empty, contains port `0`
    /// or contains a port more than once.
    pub fn from_sources(cli: Cli, file: FileConfig) -> Result<Self, ConfigError> {
        let continue_on_bind_error = cli
            .continue_on_bind_error()
            .or(file.continue_on_bind_error)
            .unwrap_or(false);
        let log_level = cli.log_level().or(file.log_level).unwrap_or_default();
        let ports = if cli.ports.is_empty() {
            file.ports.unwrap_or_default()
        } else {
            cli.ports
        };
        validate_ports(&ports)?;
        let log_target = match cli.log_file.or(file.log_file) {
            Some(path) => LogTarget::File(path),
            None => LogTarget::Stdout,
        };
        Ok(Self {
            ports,
            continue_on_bind_error,
            log_target,
            log_level,
        })
    }
}

/// Checks that `ports` is not empty, contains no port `0` and no duplicates.
fn validate_ports(ports: &[u16]) -> Result<(), ConfigError> {
    if ports.is_empty() {
        return Err(ConfigError::NoPorts);
    }
    let mut seen = HashSet::with_capacity(ports.len());
    for &port in ports {
        if port == 0 {
            return Err(ConfigError::InvalidPort(port));
        }
        if !seen.insert(port) {
            return Err(ConfigError::DuplicatePort(port));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cli_with_ports(ports: &[u16]) -> Cli {
        Cli {
            ports: ports.to_vec(),
            ..Cli::default()
        }
    }

    fn from_cli(cli: Cli) -> Result<Config, ConfigError> {
        Config::from_sources(cli, FileConfig::default())
    }

    fn full_file() -> FileConfig {
        FileConfig {
            ports: Some(vec![23, 2323]),
            continue_on_bind_error: Some(true),
            log_file: Some(PathBuf::from("/var/log/honeyporter/file.log")),
            log_level: Some(LogLevel::Debug),
        }
    }

    #[test]
    fn valid_configuration_with_defaults() {
        let config = from_cli(cli_with_ports(&[23, 2323])).unwrap();
        assert_eq!(
            config,
            Config {
                ports: vec![23, 2323],
                continue_on_bind_error: false,
                log_target: LogTarget::Stdout,
                log_level: LogLevel::Info,
            }
        );
    }

    #[test]
    fn takes_over_bind_error_setting_and_log_file() {
        let cli = Cli {
            continue_on_bind_error: true,
            log_file: Some(PathBuf::from("/var/log/honeyporter/honeyporter.log")),
            ..cli_with_ports(&[23])
        };
        let config = from_cli(cli).unwrap();
        assert!(config.continue_on_bind_error);
        assert_eq!(
            config.log_target,
            LogTarget::File(PathBuf::from("/var/log/honeyporter/honeyporter.log"))
        );
    }

    #[test]
    fn halt_on_bind_error_keeps_default() {
        let cli = Cli {
            halt_on_bind_error: true,
            ..cli_with_ports(&[23])
        };
        assert!(!from_cli(cli).unwrap().continue_on_bind_error);
    }

    #[test]
    fn takes_over_log_level() {
        let cli = Cli {
            quiet: 2,
            ..cli_with_ports(&[23])
        };
        assert_eq!(from_cli(cli).unwrap().log_level, LogLevel::Error);
    }

    #[test]
    fn uses_file_values_without_command_line_values() {
        let config = Config::from_sources(Cli::default(), full_file()).unwrap();
        assert_eq!(
            config,
            Config {
                ports: vec![23, 2323],
                continue_on_bind_error: true,
                log_target: LogTarget::File(PathBuf::from("/var/log/honeyporter/file.log")),
                log_level: LogLevel::Debug,
            }
        );
    }

    #[test]
    fn command_line_values_override_file_values() {
        let cli = Cli {
            halt_on_bind_error: true,
            log_file: Some(PathBuf::from("/tmp/cli.log")),
            quiet: 1,
            ..cli_with_ports(&[8080])
        };
        let config = Config::from_sources(cli, full_file()).unwrap();
        assert_eq!(
            config,
            Config {
                ports: vec![8080],
                continue_on_bind_error: false,
                log_target: LogTarget::File(PathBuf::from("/tmp/cli.log")),
                log_level: LogLevel::Warn,
            }
        );
    }

    #[test]
    fn continue_on_bind_error_overrides_file_false() {
        let cli = Cli {
            continue_on_bind_error: true,
            ..Cli::default()
        };
        let file = FileConfig {
            continue_on_bind_error: Some(false),
            ..full_file()
        };
        assert!(
            Config::from_sources(cli, file)
                .unwrap()
                .continue_on_bind_error
        );
    }

    #[test]
    fn validates_ports_from_file() {
        let file = |ports: Vec<u16>| FileConfig {
            ports: Some(ports),
            ..FileConfig::default()
        };
        assert!(matches!(
            Config::from_sources(Cli::default(), file(vec![])),
            Err(ConfigError::NoPorts)
        ));
        assert!(matches!(
            Config::from_sources(Cli::default(), file(vec![0])),
            Err(ConfigError::InvalidPort(0))
        ));
        assert!(matches!(
            Config::from_sources(Cli::default(), file(vec![23, 23])),
            Err(ConfigError::DuplicatePort(23))
        ));
    }

    #[test]
    fn rejects_empty_port_list() {
        assert!(matches!(
            from_cli(cli_with_ports(&[])),
            Err(ConfigError::NoPorts)
        ));
    }

    #[test]
    fn rejects_port_zero() {
        assert!(matches!(
            from_cli(cli_with_ports(&[23, 0])),
            Err(ConfigError::InvalidPort(0))
        ));
    }

    #[test]
    fn rejects_duplicate_ports() {
        assert!(matches!(
            from_cli(cli_with_ports(&[23, 2323, 23])),
            Err(ConfigError::DuplicatePort(23))
        ));
    }

    #[test]
    fn error_messages_name_the_problem() {
        assert!(ConfigError::NoPorts.to_string().contains("--port"));
        assert!(ConfigError::InvalidPort(0).to_string().contains("port 0"));
        assert!(
            ConfigError::DuplicatePort(23)
                .to_string()
                .contains("port 23")
        );
    }
}
