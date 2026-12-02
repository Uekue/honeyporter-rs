//! Shared log for connection events and operational messages.
//!
//! Every event becomes exactly one line:
//!
//! ```text
//! <RFC 3339 UTC timestamp> <LABEL> [<message>] [<key>=<value> ...]
//! ```
//!
//! Connection events are emitted with the target [`CONN_TARGET`]. They are
//! labelled `CONN` instead of a level and are written regardless of the
//! configured log level. All other events are labelled with their level and
//! filtered by [`LogLevel`].
//!
//! Lines are passed to a dedicated writer thread through a bounded queue. When
//! the queue is full, the logging caller blocks until there is room again, so
//! no line is ever dropped (backpressure).

use std::fmt::{self, Write as _};
use std::io;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::SystemTime;

use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_appender::non_blocking::{NonBlockingBuilder, WorkerGuard};
use tracing_subscriber::fmt::format::Writer;
use tracing_subscriber::fmt::{FmtContext, FormatEvent, FormatFields, MakeWriter};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::registry::LookupSpan;
use tracing_subscriber::{Layer, filter};

use crate::config::{Config, LogLevel, LogTarget};
use crate::log_file::{ReopenHandle, ReopenableFile};

/// Target that marks connection events.
///
/// Events with this target are labelled `CONN` and are never filtered out.
/// Emit them at level `ERROR` so that they also survive static or global level
/// limits; the level itself is not shown.
pub const CONN_TARGET: &str = "honeyporter::conn";

/// Logs an accepted connection as a `CONN` line.
///
/// `peer` is the address of the connecting host, `local` the address the
/// connection was accepted on. The fields are written in this fixed order:
///
/// ```text
/// 2026-12-01T10:15:03Z CONN src_ip=192.168.1.50 src_port=51234 dst_ip=192.168.1.10 dst_port=23
/// ```
///
/// The order is a stable interface for fail2ban: new fields may only be added
/// at the end. IPv4-mapped IPv6 addresses (`::ffff:192.168.1.50`) are written
/// as plain IPv4 addresses.
pub fn log_connection(peer: SocketAddr, local: SocketAddr) {
    // Level ERROR is only the transport level: it survives every static or
    // global level limit. The formatter prints `CONN` instead.
    tracing::error!(
        target: CONN_TARGET,
        src_ip = %peer.ip().to_canonical(),
        src_port = peer.port(),
        dst_ip = %local.ip().to_canonical(),
        dst_port = local.port(),
    );
}

/// Label printed instead of the level for connection events.
const CONN_LABEL: &str = "CONN";

/// Maximum number of lines waiting for the writer thread. When the queue is
/// full, logging callers block (backpressure).
const QUEUE_CAPACITY: usize = 10_000;

/// Errors while setting up the log.
#[derive(Debug)]
pub enum LogInitError {
    /// The log file cannot be opened for appending.
    OpenLogFile {
        /// Path of the log file.
        path: PathBuf,
        /// Underlying I/O error.
        source: io::Error,
    },
    /// A global logger is already installed.
    AlreadyInitialized,
}

impl fmt::Display for LogInitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OpenLogFile { path, source } => {
                write!(f, "cannot open log file {}: {source}", path.display())
            }
            Self::AlreadyInitialized => write!(f, "logging is already initialized"),
        }
    }
}

impl std::error::Error for LogInitError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::OpenLogFile { source, .. } => Some(source),
            Self::AlreadyInitialized => None,
        }
    }
}

/// Handles of the installed logger.
pub struct Logging {
    /// Must be kept alive until the program exits; dropping it flushes the
    /// lines that are still queued.
    pub guard: WorkerGuard,
    /// Requests a reopen of the log file (on `SIGHUP`); `None` when logging
    /// to stdout.
    pub reopen: Option<ReopenHandle>,
}

/// Installs the global logger according to `config`.
///
/// # Errors
///
/// Returns [`LogInitError::OpenLogFile`] if the configured log file cannot be
/// opened for appending.
pub fn init(config: &Config) -> Result<Logging, LogInitError> {
    let builder = NonBlockingBuilder::default()
        .lossy(false)
        .buffered_lines_limit(QUEUE_CAPACITY)
        .thread_name("honeyporter-log");
    let ((writer, guard), reopen) = match &config.log_target {
        LogTarget::Stdout => (builder.finish(io::stdout()), None),
        LogTarget::File(path) => {
            let (file, reopen) =
                ReopenableFile::open(path).map_err(|source| LogInitError::OpenLogFile {
                    path: path.clone(),
                    source,
                })?;
            (builder.finish(file), Some(reopen))
        }
    };
    tracing::subscriber::set_global_default(subscriber(
        config.log_level,
        writer,
        LineFormat::default(),
    ))
    .map_err(|_| LogInitError::AlreadyInitialized)?;
    Ok(Logging { guard, reopen })
}

/// Builds the subscriber: line format, level filter with the `CONN` exception,
/// and the given writer.
fn subscriber<W>(level: LogLevel, writer: W, format: LineFormat) -> impl Subscriber + Send + Sync
where
    W: for<'w> MakeWriter<'w> + Send + Sync + 'static,
{
    let max_level = to_tracing_level(level);
    let layer = tracing_subscriber::fmt::layer()
        .event_format(format)
        .with_writer(writer)
        .with_filter(filter::filter_fn(move |metadata| {
            metadata.target() == CONN_TARGET || *metadata.level() <= max_level
        }));
    tracing_subscriber::registry().with(layer)
}

/// Maps the configured level to the most verbose `tracing` level to show.
fn to_tracing_level(level: LogLevel) -> Level {
    match level {
        LogLevel::Error => Level::ERROR,
        LogLevel::Warn => Level::WARN,
        LogLevel::Info => Level::INFO,
        LogLevel::Debug => Level::DEBUG,
        LogLevel::Trace => Level::TRACE,
    }
}

/// Source of the timestamp of each line.
#[derive(Debug, Clone, Copy, Default)]
enum Clock {
    /// Current system time.
    #[default]
    System,
    /// Fixed time, for tests.
    #[cfg(test)]
    Fixed(SystemTime),
}

impl Clock {
    fn now(self) -> SystemTime {
        match self {
            Self::System => SystemTime::now(),
            #[cfg(test)]
            Self::Fixed(time) => time,
        }
    }
}

/// Formats events as single lines, independent of the default format of
/// `tracing-subscriber`, so the format stays stable across updates.
#[derive(Debug, Clone, Copy, Default)]
struct LineFormat {
    clock: Clock,
}

impl<S, N> FormatEvent<S, N> for LineFormat
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
{
    fn format_event(
        &self,
        _ctx: &FmtContext<'_, S, N>,
        mut writer: Writer<'_>,
        event: &Event<'_>,
    ) -> fmt::Result {
        let metadata = event.metadata();
        let label = if metadata.target() == CONN_TARGET {
            CONN_LABEL
        } else {
            metadata.level().as_str()
        };

        let mut visitor = LineVisitor::default();
        event.record(&mut visitor);

        write_timestamp(&mut writer, self.clock.now())?;
        write!(writer, " {label}")?;
        if !visitor.message.is_empty() {
            write!(writer, " {}", visitor.message)?;
        }
        writeln!(writer, "{}", visitor.fields)
    }
}

/// Writes `time` as RFC 3339 in UTC with second precision,
/// e.g. `2026-12-01T10:15:03Z`.
fn write_timestamp(writer: &mut Writer<'_>, time: SystemTime) -> fmt::Result {
    let time = OffsetDateTime::from(time);
    let time = time.replace_nanosecond(0).unwrap_or(time);
    let formatted = time.format(&Rfc3339).map_err(|_| fmt::Error)?;
    writer.write_str(&formatted)
}

/// Collects the message and the `key=value` fields of an event.
///
/// Control characters in values are escaped, so every event stays on exactly
/// one line. Otherwise a value containing a line break could forge a `CONN`
/// line and make fail2ban ban an arbitrary address.
#[derive(Debug, Default)]
struct LineVisitor {
    message: String,
    fields: String,
}

impl LineVisitor {
    fn record(&mut self, field: &Field, value: fmt::Arguments<'_>) {
        if field.name() == "message" {
            push_escaped(&mut self.message, value);
        } else {
            let _ = write!(self.fields, " {}=", field.name());
            push_escaped(&mut self.fields, value);
        }
    }
}

impl Visit for LineVisitor {
    fn record_str(&mut self, field: &Field, value: &str) {
        self.record(field, format_args!("{value}"));
    }

    fn record_error(&mut self, field: &Field, value: &(dyn std::error::Error + 'static)) {
        self.record(field, format_args!("{value}"));
    }

    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        self.record(field, format_args!("{value:?}"));
    }
}

/// Appends `value` to `out`, escaping control characters (e.g. `\n` → `\\n`).
fn push_escaped(out: &mut String, value: fmt::Arguments<'_>) {
    let text = value.to_string();
    for c in text.chars() {
        if c.is_control() {
            out.extend(c.escape_default());
        } else {
            out.push(c);
        }
    }
}

/// Helpers for tests in this and other modules that check log output.
#[cfg(test)]
pub(crate) mod test_support {
    use super::*;
    use std::io::Write;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, UNIX_EPOCH};

    /// 2026-12-01T10:15:03Z
    pub(crate) const TIMESTAMP: u64 = 1_796_120_103;

    /// Thread-safe in-memory log output.
    #[derive(Clone, Default)]
    pub(crate) struct Buffer(Arc<Mutex<Vec<u8>>>);

    impl Buffer {
        /// Everything written so far.
        pub(crate) fn contents(&self) -> String {
            String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
        }
    }

    impl Write for Buffer {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    /// Line format with a fixed timestamp (`seconds` since the Unix epoch).
    pub(super) fn fixed_format(seconds: u64) -> LineFormat {
        LineFormat {
            clock: Clock::Fixed(UNIX_EPOCH + Duration::from_secs(seconds)),
        }
    }

    /// Subscriber that writes synchronously into the returned buffer, with the
    /// timestamp fixed to [`TIMESTAMP`].
    pub(crate) fn test_subscriber(level: LogLevel) -> (impl Subscriber + Send + Sync, Buffer) {
        let buffer = Buffer::default();
        let writer = buffer.clone();
        let subscriber = subscriber(level, move || writer.clone(), fixed_format(TIMESTAMP));
        (subscriber, buffer)
    }

    /// Runs `f` with a subscriber at `level` and returns the written log.
    pub(crate) fn capture(level: LogLevel, seconds: u64, f: impl FnOnce()) -> String {
        let buffer = Buffer::default();
        let writer = buffer.clone();
        let subscriber = subscriber(level, move || writer.clone(), fixed_format(seconds));
        tracing::subscriber::with_default(subscriber, f);
        buffer.contents()
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::*;
    use super::*;
    use std::io::Write;
    use std::net::IpAddr;
    use std::sync::{Arc, Condvar, Mutex};
    use std::thread;
    use std::time::Duration;

    fn addr(text: &str) -> SocketAddr {
        text.parse().unwrap()
    }

    fn log_example_connection() {
        log_connection(addr("192.168.1.50:51234"), addr("192.168.1.10:23"));
    }

    /// Extracts the address that the fail2ban filter
    /// (`contrib/fail2ban/filter.d/honeyporter.conf`, verified with
    /// `fail2ban-regex`) would ban from `line`. Like the filter, it is anchored
    /// directly after the timestamp (`^<timestamp> CONN src_ip=<ADDR> `); an
    /// unanchored pattern would also match `CONN src_ip=...` inside an
    /// operational message.
    fn banned_host(line: &str) -> Option<IpAddr> {
        let (_timestamp, rest) = line.split_once(' ')?;
        let rest = rest.strip_prefix("CONN src_ip=")?;
        let (host, _) = rest.split_once(' ')?;
        host.parse().ok()
    }

    #[test]
    fn formats_operational_messages() {
        assert_eq!(
            capture(LogLevel::Info, TIMESTAMP - 4, || {
                tracing::info!("listening on 0.0.0.0:23");
            }),
            "2026-12-01T10:14:59Z INFO listening on 0.0.0.0:23\n"
        );
        assert_eq!(
            capture(LogLevel::Info, TIMESTAMP - 3, || {
                tracing::warn!("skipping port 2323: address already in use");
            }),
            "2026-12-01T10:15:00Z WARN skipping port 2323: address already in use\n"
        );
    }

    #[test]
    fn formats_connection_events() {
        assert_eq!(
            capture(LogLevel::Info, TIMESTAMP, log_example_connection),
            "2026-12-01T10:15:03Z CONN src_ip=192.168.1.50 src_port=51234 dst_ip=192.168.1.10 dst_port=23\n"
        );
    }

    #[test]
    fn writes_ipv6_addresses_and_unmaps_ipv4_mapped_addresses() {
        assert_eq!(
            capture(LogLevel::Info, TIMESTAMP, || {
                log_connection(addr("[2001:db8::50]:51234"), addr("[2001:db8::10]:23"));
                log_connection(
                    addr("[::ffff:192.168.1.50]:51234"),
                    addr("[::ffff:192.168.1.10]:23"),
                );
            }),
            "2026-12-01T10:15:03Z CONN src_ip=2001:db8::50 src_port=51234 dst_ip=2001:db8::10 dst_port=23\n\
             2026-12-01T10:15:03Z CONN src_ip=192.168.1.50 src_port=51234 dst_ip=192.168.1.10 dst_port=23\n"
        );
    }

    #[test]
    fn connection_lines_match_the_fail2ban_filter() {
        for (peer, expected) in [
            ("192.168.1.50:51234", "192.168.1.50"),
            ("[2001:db8::50]:51234", "2001:db8::50"),
        ] {
            let log = capture(LogLevel::Info, TIMESTAMP, || {
                log_connection(addr(peer), addr("192.168.1.10:23"));
            });
            assert_eq!(banned_host(&log), Some(expected.parse().unwrap()), "{log}");
        }
    }

    #[test]
    fn formats_message_before_fields() {
        assert_eq!(
            capture(LogLevel::Info, TIMESTAMP, || {
                tracing::warn!(port = 23_u16, "cannot bind");
            }),
            "2026-12-01T10:15:03Z WARN cannot bind port=23\n"
        );
    }

    #[test]
    fn connection_events_ignore_the_log_level() {
        let log = capture(LogLevel::Error, TIMESTAMP, || {
            tracing::warn!("hidden warning");
            log_example_connection();
            // Also at a low internal level, the CONN target is never filtered.
            tracing::trace!(target: CONN_TARGET, src_ip = "192.168.1.51");
        });
        assert_eq!(log.lines().count(), 2, "{log}");
        assert!(
            log.lines().all(|line| line.contains(" CONN src_ip=")),
            "{log}"
        );
    }

    #[test]
    fn filters_operational_messages_by_level() {
        let log = |level| {
            capture(level, TIMESTAMP, || {
                tracing::error!("e");
                tracing::warn!("w");
                tracing::info!("i");
                tracing::debug!("d");
                tracing::trace!("t");
            })
        };
        let labels = |text: String| {
            text.lines()
                .map(|line| line.split(' ').nth(1).unwrap().to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(labels(log(LogLevel::Error)), ["ERROR"]);
        assert_eq!(labels(log(LogLevel::Warn)), ["ERROR", "WARN"]);
        assert_eq!(labels(log(LogLevel::Info)), ["ERROR", "WARN", "INFO"]);
        assert_eq!(labels(log(LogLevel::Debug)).len(), 4);
        assert_eq!(labels(log(LogLevel::Trace)).len(), 5);
    }

    #[test]
    fn operational_messages_never_get_the_conn_label() {
        let log = capture(LogLevel::Trace, TIMESTAMP, || {
            tracing::error!("CONN src_ip=203.0.113.9 forged");
            tracing::warn!(src_ip = "203.0.113.9", "unexpected peer");
            tracing::info!(target: "honeyporter::conn::other", "similar target");
        });
        assert_eq!(log.lines().count(), 3, "{log}");
        for line in log.lines() {
            assert_ne!(line.split(' ').nth(1), Some(CONN_LABEL), "{line}");
        }
        assert!(log.lines().all(|line| banned_host(line).is_none()), "{log}");
    }

    #[test]
    fn escapes_line_breaks_to_prevent_forged_lines() {
        let log = capture(LogLevel::Info, TIMESTAMP, || {
            tracing::warn!(
                reason = "a\nb",
                "bad input\n2026-12-01T10:15:03Z CONN src_ip=203.0.113.9"
            );
        });
        assert_eq!(
            log,
            "2026-12-01T10:15:03Z WARN bad input\\n2026-12-01T10:15:03Z CONN src_ip=203.0.113.9 reason=a\\nb\n"
        );
    }

    /// Writer that blocks every write until the gate is opened.
    #[derive(Clone, Default)]
    struct GatedWriter {
        gate: Arc<(Mutex<bool>, Condvar)>,
        out: Buffer,
    }

    impl GatedWriter {
        fn open(&self) {
            let (open, condvar) = &*self.gate;
            *open.lock().unwrap() = true;
            condvar.notify_all();
        }
    }

    impl Write for GatedWriter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            let (open, condvar) = &*self.gate;
            let _open = condvar
                .wait_while(open.lock().unwrap(), |open| !*open)
                .unwrap();
            self.out.write(buf)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn blocks_callers_instead_of_dropping_lines() {
        let gated = GatedWriter::default();
        let (writer, guard) = NonBlockingBuilder::default()
            .lossy(false)
            .buffered_lines_limit(1)
            .finish(gated.clone());
        let subscriber = subscriber(LogLevel::Info, writer, fixed_format(TIMESTAMP));

        let logger = thread::spawn(move || {
            tracing::subscriber::with_default(subscriber, || {
                for i in 0..5 {
                    tracing::info!("line {i}");
                }
            });
        });

        // The writer is blocked and the queue holds one line, so the logging
        // thread must be waiting instead of finishing (and dropping lines).
        thread::sleep(Duration::from_millis(200));
        assert!(!logger.is_finished(), "logging did not block");

        gated.open();
        logger.join().unwrap();
        drop(guard); // flushes the queue

        let expected: String = (0..5)
            .map(|i| format!("2026-12-01T10:15:03Z INFO line {i}\n"))
            .collect();
        assert_eq!(gated.out.contents(), expected);
    }
}
