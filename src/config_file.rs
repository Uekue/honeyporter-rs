//! TOML configuration file.
//!
//! Every key is optional: values from the command line take precedence, see
//! [`crate::config::Config::from_sources`].

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::config::{ConfigError, LogLevel};

/// Path of the configuration file that is read when `--config` is not given.
///
/// Can be changed at compile time with the environment variable
/// `HONEYPORTER_DEFAULT_CONFIG`.
pub const DEFAULT_CONFIG_PATH: &str = match option_env!("HONEYPORTER_DEFAULT_CONFIG") {
    Some(path) => path,
    None => "/etc/honeyporter/honeyporter.toml",
};

/// Contents of the configuration file. Unknown keys are an error.
#[derive(Debug, Default, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileConfig {
    /// Ports to listen on.
    pub ports: Option<Vec<u16>>,
    /// Skip ports that cannot be bound instead of exiting.
    pub continue_on_bind_error: Option<bool>,
    /// Write the log to this file instead of stdout.
    pub log_file: Option<PathBuf>,
    /// Level of operational log messages.
    pub log_level: Option<LogLevel>,
}

/// Reads the configuration file.
///
/// - With `explicit_path` (`--config <PATH>`), that file must exist and be
///   readable.
/// - Without it, [`DEFAULT_CONFIG_PATH`] is read if it exists; if it does not
///   exist, an empty configuration is returned.
///
/// # Errors
///
/// Returns [`ConfigError::ReadFile`] if the file cannot be read and
/// [`ConfigError::ParseFile`] if it is not valid.
pub fn load(explicit_path: Option<&Path>) -> Result<FileConfig, ConfigError> {
    load_from(explicit_path, Path::new(DEFAULT_CONFIG_PATH))
}

/// Like [`load`], with the default path as a parameter for tests.
fn load_from(explicit_path: Option<&Path>, default_path: &Path) -> Result<FileConfig, ConfigError> {
    let (path, contents) = match explicit_path {
        Some(path) => (path, fs::read_to_string(path)),
        None => match fs::read_to_string(default_path) {
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                return Ok(FileConfig::default());
            }
            result => (default_path, result),
        },
    };
    let contents = contents.map_err(|source| ConfigError::ReadFile {
        path: path.to_path_buf(),
        source,
    })?;
    parse(&contents).map_err(|message| ConfigError::ParseFile {
        path: path.to_path_buf(),
        message,
    })
}

/// Parses the contents of a configuration file.
fn parse(contents: &str) -> Result<FileConfig, String> {
    toml::from_str(contents).map_err(|err| err.to_string().trim_end().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Temporary file that is removed when dropped.
    struct TempFile(PathBuf);

    impl TempFile {
        fn new(contents: &str) -> Self {
            static COUNTER: AtomicUsize = AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!(
                "honeyporter-test-{}-{}.toml",
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::Relaxed)
            ));
            fs::write(&path, contents).unwrap();
            Self(path)
        }
    }

    impl Drop for TempFile {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    fn missing_path() -> PathBuf {
        std::env::temp_dir().join("honeyporter-test-does-not-exist.toml")
    }

    #[test]
    fn parses_all_keys() {
        let config = parse(
            r#"
            ports = [23, 2323]
            continue_on_bind_error = true
            log_file = "/var/log/honeyporter/honeyporter.log"
            log_level = "debug"
            "#,
        )
        .unwrap();
        assert_eq!(
            config,
            FileConfig {
                ports: Some(vec![23, 2323]),
                continue_on_bind_error: Some(true),
                log_file: Some(PathBuf::from("/var/log/honeyporter/honeyporter.log")),
                log_level: Some(LogLevel::Debug),
            }
        );
    }

    #[test]
    fn empty_file_sets_nothing() {
        assert_eq!(parse("").unwrap(), FileConfig::default());
        assert_eq!(parse("# only a comment\n").unwrap(), FileConfig::default());
    }

    #[test]
    fn parses_all_log_levels() {
        for (name, level) in [
            ("error", LogLevel::Error),
            ("warn", LogLevel::Warn),
            ("info", LogLevel::Info),
            ("debug", LogLevel::Debug),
            ("trace", LogLevel::Trace),
        ] {
            let config = parse(&format!("log_level = \"{name}\"")).unwrap();
            assert_eq!(config.log_level, Some(level), "{name}");
        }
    }

    #[test]
    fn rejects_unknown_key() {
        let err = parse("port = 23").unwrap_err();
        assert!(err.contains("unknown field `port`"), "{err}");
    }

    #[test]
    fn rejects_invalid_values() {
        for contents in [
            "ports = [70000]",
            "ports = [-1]",
            "ports = 23",
            "continue_on_bind_error = \"yes\"",
            "log_level = \"verbose\"",
            "ports = [23",
        ] {
            assert!(parse(contents).is_err(), "{contents}");
        }
    }

    #[test]
    fn missing_default_file_is_empty_configuration() {
        assert_eq!(
            load_from(None, &missing_path()).unwrap(),
            FileConfig::default()
        );
    }

    #[test]
    fn reads_existing_default_file() {
        let file = TempFile::new("ports = [23]");
        assert_eq!(load_from(None, &file.0).unwrap().ports, Some(vec![23]));
    }

    #[test]
    fn explicit_file_replaces_default_file() {
        let default = TempFile::new("ports = [23]");
        let explicit = TempFile::new("ports = [2323]");
        let config = load_from(Some(&explicit.0), &default.0).unwrap();
        assert_eq!(config.ports, Some(vec![2323]));
    }

    #[test]
    fn missing_explicit_file_is_an_error() {
        let default = TempFile::new("ports = [23]");
        let err = load_from(Some(&missing_path()), &default.0).unwrap_err();
        assert!(
            matches!(&err, ConfigError::ReadFile { source, .. } if source.kind() == io::ErrorKind::NotFound),
            "{err:?}"
        );
    }

    #[test]
    fn invalid_file_names_path_and_problem() {
        let file = TempFile::new("ports = [23]\nlog_level = \"verbose\"\n");
        let err = load_from(None, &file.0).unwrap_err();
        assert!(matches!(err, ConfigError::ParseFile { .. }), "{err:?}");
        let message = err.to_string();
        assert!(message.contains(&file.0.display().to_string()), "{message}");
        assert!(message.contains("verbose"), "{message}");
    }
}
