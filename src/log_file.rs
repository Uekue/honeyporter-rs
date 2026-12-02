//! Log file that survives log rotation and write errors.
//!
//! - The file is opened in append mode, so `logrotate` with `copytruncate`
//!   works without any action.
//! - For `logrotate` with `create`, a reopen is requested (on `SIGHUP`); the
//!   next line then goes to a newly opened file at the configured path.
//! - Write errors (disk full, directory removed, permission lost) never stop
//!   the service: the line is written to the fallback (stderr) instead, and the
//!   file is opened again for the next line. Only the transitions into and out
//!   of the failing state are reported, so a persistent error does not flood
//!   stderr.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Opens `path` for appending, creating it if necessary.
fn open_append(path: &Path) -> io::Result<File> {
    OpenOptions::new().create(true).append(true).open(path)
}

/// Requests that a [`ReopenableFile`] reopens its file before the next line.
#[derive(Debug, Clone)]
pub struct ReopenHandle(Arc<AtomicBool>);

impl ReopenHandle {
    /// Requests a reopen. Safe to call from any thread or task.
    pub fn request(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Log file writer, see the module documentation.
///
/// Every call to `write` is expected to contain complete lines, as the
/// non-blocking writer of `tracing-appender` delivers them. `write` always
/// reports success, because `tracing-appender` would silently drop a line on
/// error.
pub struct ReopenableFile {
    path: PathBuf,
    file: Option<File>,
    reopen: Arc<AtomicBool>,
    failing: bool,
    fallback: Box<dyn Write + Send>,
}

impl ReopenableFile {
    /// Opens the log file at `path`; stderr is the fallback for lines that
    /// cannot be written.
    ///
    /// # Errors
    ///
    /// Returns the I/O error if the file cannot be opened. At startup, a log
    /// file that cannot be opened is an error.
    pub fn open(path: &Path) -> io::Result<(Self, ReopenHandle)> {
        Self::with_fallback(path, Box::new(io::stderr()))
    }

    fn with_fallback(
        path: &Path,
        fallback: Box<dyn Write + Send>,
    ) -> io::Result<(Self, ReopenHandle)> {
        let file = open_append(path)?;
        let reopen = Arc::new(AtomicBool::new(false));
        let writer = Self {
            path: path.to_path_buf(),
            file: Some(file),
            reopen: Arc::clone(&reopen),
            failing: false,
            fallback,
        };
        Ok((writer, ReopenHandle(reopen)))
    }

    /// Writes `buf` to the file, (re)opening it first if requested or after
    /// an earlier error.
    fn write_to_file(&mut self, buf: &[u8]) -> io::Result<()> {
        if self.reopen.swap(false, Ordering::Relaxed) {
            self.file = None;
        }
        let file = match &mut self.file {
            Some(file) => file,
            None => self.file.insert(open_append(&self.path)?),
        };
        file.write_all(buf)
    }

    fn report_failure(&mut self, err: &io::Error) {
        if !self.failing {
            self.failing = true;
            let _ = writeln!(
                self.fallback,
                "error: cannot write log file {}: {err}; writing log lines to stderr until it is writable again",
                self.path.display()
            );
        }
    }

    fn report_recovery(&mut self) {
        if self.failing {
            self.failing = false;
            let _ = writeln!(
                self.fallback,
                "log file {} is writable again",
                self.path.display()
            );
        }
    }
}

impl Write for ReopenableFile {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self.write_to_file(buf) {
            Ok(()) => self.report_recovery(),
            Err(err) => {
                // Drop the handle so the next line tries to open the file again.
                self.file = None;
                self.report_failure(&err);
                let _ = self.fallback.write_all(buf);
            }
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        if let Some(file) = &mut self.file {
            let _ = file.flush();
        }
        let _ = self.fallback.flush();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logging::test_support::Buffer;
    use std::fs;
    use std::sync::atomic::AtomicUsize;

    /// Temporary directory that is removed when dropped.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            static COUNTER: AtomicUsize = AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!(
                "honeyporter-test-{}-{}",
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn file(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn open(path: &Path) -> (ReopenableFile, ReopenHandle, Buffer) {
        let fallback = Buffer::default();
        let (file, handle) =
            ReopenableFile::with_fallback(path, Box::new(fallback.clone())).unwrap();
        (file, handle, fallback)
    }

    fn read(path: &Path) -> String {
        fs::read_to_string(path).unwrap()
    }

    #[test]
    fn appends_lines_to_existing_file() {
        let dir = TempDir::new();
        let path = dir.file("honeyporter.log");
        fs::write(&path, "old\n").unwrap();
        let (mut file, _, fallback) = open(&path);

        file.write_all(b"a\n").unwrap();
        file.write_all(b"b\n").unwrap();

        assert_eq!(read(&path), "old\na\nb\n");
        assert_eq!(fallback.contents(), "");
    }

    #[test]
    fn reopens_after_rotation_on_request() {
        let dir = TempDir::new();
        let path = dir.file("honeyporter.log");
        let rotated = dir.file("honeyporter.log.1");
        let (mut file, handle, fallback) = open(&path);

        file.write_all(b"a\n").unwrap();
        fs::rename(&path, &rotated).unwrap();
        // Without a request, lines still go to the (renamed) open file.
        file.write_all(b"b\n").unwrap();
        handle.request();
        file.write_all(b"c\n").unwrap();

        assert_eq!(read(&rotated), "a\nb\n");
        assert_eq!(read(&path), "c\n");
        assert_eq!(fallback.contents(), "");
    }

    #[test]
    fn keeps_appending_after_copytruncate() {
        let dir = TempDir::new();
        let path = dir.file("honeyporter.log");
        let (mut file, _, _) = open(&path);

        file.write_all(b"a\n").unwrap();
        OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len(0)
            .unwrap();
        file.write_all(b"b\n").unwrap();

        // Append mode writes at the new end: no gap of zero bytes.
        assert_eq!(read(&path), "b\n");
    }

    #[test]
    fn falls_back_to_stderr_while_the_file_cannot_be_opened() {
        let dir = TempDir::new();
        let path = dir.file("honeyporter.log");
        let (mut file, handle, fallback) = open(&path);

        file.write_all(b"a\n").unwrap();
        fs::remove_dir_all(&dir.0).unwrap();
        handle.request();
        file.write_all(b"b\n").unwrap();
        file.write_all(b"c\n").unwrap();
        fs::create_dir_all(&dir.0).unwrap();
        file.write_all(b"d\n").unwrap();

        let display = path.display();
        let fallback = fallback.contents();
        let lines: Vec<&str> = fallback.lines().collect();
        assert_eq!(lines.len(), 4, "{fallback}");
        assert!(
            lines[0].starts_with(&format!("error: cannot write log file {display}: ")),
            "{fallback}"
        );
        assert_eq!(lines[1..3], ["b", "c"]);
        assert_eq!(lines[3], format!("log file {display} is writable again"));
        assert_eq!(read(&path), "d\n");
    }

    #[test]
    fn falls_back_to_stderr_when_the_disk_is_full() {
        // Writing to /dev/full always fails with "No space left on device".
        let (mut file, _, fallback) = open(Path::new("/dev/full"));

        file.write_all(b"a\n").unwrap();
        file.write_all(b"b\n").unwrap();

        let fallback = fallback.contents();
        assert_eq!(fallback.lines().count(), 3, "{fallback}");
        assert!(
            fallback.starts_with("error: cannot write log file /dev/full: "),
            "{fallback}"
        );
        assert!(fallback.ends_with("\na\nb\n"), "{fallback}");
    }

    #[test]
    fn open_fails_for_unreachable_path() {
        let dir = TempDir::new();
        let path = dir.file("missing/honeyporter.log");
        assert!(ReopenableFile::open(&path).is_err());
    }
}
