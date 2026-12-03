//! Man page `honeyporter(1)`, generated from the `clap` definition ([`Cli`]).
//!
//! NAME, SYNOPSIS, DESCRIPTION and OPTIONS come from `clap_mangen`, so options,
//! defaults and help texts stay in `src/cli.rs`. The other sections are
//! written here. The rendered page is versioned as `docs/man/honeyporter.1`
//! (packaged by `cargo deb`); the test `man_page_is_up_to_date` fails when it
//! differs from the rendered one. Regenerate it with
//! `UPDATE_MAN_PAGE=1 cargo test man_page`.

use std::io::{self, Write};

use clap::CommandFactory;
use clap_mangen::Man;
use clap_mangen::roff::{Inline, Roff, bold, italic, roman};

use crate::cli::Cli;
use crate::config_file::DEFAULT_CONFIG_PATH;

/// Versioned man page, relative to the crate root.
const MAN_PAGE_PATH: &str = "docs/man/honeyporter.1";

/// Example `CONN` line, shared by the man page and its test.
const CONN_EXAMPLE: &str =
    "2026-12-01T10:15:03Z CONN src_ip=192.168.1.50 src_port=51234 dst_ip=192.168.1.10 dst_port=23";

/// Configuration file keys: example line and description.
const CONFIG_KEYS: [(&str, &str); 4] = [
    (
        "ports = [23, 2323, 3389]",
        "Ports to listen on (1-65535, no duplicates). At least one port is required, \
         here or with --port. Ports given with --port replace this list.",
    ),
    (
        "continue_on_bind_error = false",
        "Skip ports that cannot be bound (already in use, missing permission) with a warning \
         instead of exiting. honeyporter still exits if no port can be bound at all. \
         --continue-on-bind-error and --halt-on-bind-error override this value. Default: false.",
    ),
    (
        "log_file = \"/var/log/honeyporter/honeyporter.log\"",
        "Append the log to this file instead of writing it to stdout. --log-file overrides \
         this value. Default: stdout.",
    ),
    (
        "log_level = \"info\"",
        "Level of operational messages: \"error\", \"warn\", \"info\", \"debug\" or \"trace\". \
         -v and -q override this value. Connection events are always logged. Default: \"info\".",
    ),
];

/// Renders the complete man page.
///
/// The title line is written here: `clap_mangen` omits an empty date field,
/// which shifts source and manual into the wrong `.TH` fields. Every rendered
/// part starts with the same roff preamble; the page keeps only the first one.
fn render() -> Vec<u8> {
    let man = Man::new(Cli::command());
    let preamble = Roff::new().render();
    let without_preamble = |part: String| -> String {
        part.strip_prefix(&preamble)
            .expect("roff output starts with the preamble")
            .to_owned()
    };
    let clap_part = |render: fn(&Man, &mut dyn Write) -> io::Result<()>| -> String {
        let mut part = Vec::new();
        render(&man, &mut part).expect("write to Vec");
        without_preamble(String::from_utf8(part).expect("roff output is UTF-8"))
    };

    let mut page = preamble.clone();
    page.push_str(&format!(
        ".TH honeyporter 1 \"\" \"honeyporter {}\" \"User Commands\"\n",
        env!("CARGO_PKG_VERSION")
    ));
    page.push_str(&clap_part(Man::render_name_section));
    page.push_str(&clap_part(Man::render_synopsis_section));
    page.push_str(&clap_part(Man::render_description_section));
    page.push_str(&without_preamble(description().render()));
    page.push_str(&clap_part(Man::render_options_section));
    page.push_str(&without_preamble(sections().render()));
    page.into_bytes()
}

/// Additional paragraphs of the DESCRIPTION section rendered by `clap_mangen`.
fn description() -> Roff {
    let mut roff = Roff::new();
    paragraph(
        &mut roff,
        [roman(
            "honeyporter listens on TCP ports where no real service runs. When a TCP handshake \
             completes, it closes the connection immediately, without sending or reading any \
             data, and writes one log line. fail2ban reads the log and bans the source address; \
             honeyporter itself does not ban anyone.",
        )],
    );
    paragraph(
        &mut roff,
        [roman(
            "Only completed TCP handshakes are detected; half-open SYN scans are not logged. \
             honeyporter listens on IPv4 on all local addresses.",
        )],
    );
    roff
}

/// Sections after OPTIONS.
fn sections() -> Roff {
    let mut roff = Roff::new();

    roff.control("SH", ["CONFIGURATION FILE"]);
    paragraph(
        &mut roff,
        [
            roman("Without "),
            bold("--config"),
            roman(", honeyporter reads "),
            italic(DEFAULT_CONFIG_PATH),
            roman(
                " if it exists; otherwise only the command-line arguments are used. A file \
                 given with ",
            ),
            bold("--config"),
            roman(
                " must exist. The file is in TOML format, all keys are optional, and \
                 command-line arguments override its values. Relative paths are resolved \
                 against the working directory (\"/\" under systemd). Unknown keys and invalid \
                 values are errors: honeyporter exits with status 2 and names the position of \
                 the problem.",
            ),
        ],
    );
    for (example, text) in CONFIG_KEYS {
        item(&mut roff, [bold(example)], text);
    }

    roff.control("SH", ["LOG FORMAT"]);
    paragraph(
        &mut roff,
        [
            roman(
                "honeyporter writes one shared log for connections and operational messages. Every entry is one line: ",
            ),
            italic("timestamp label"),
            roman(" ["),
            italic("message"),
            roman("] ["),
            italic("key"),
            roman("="),
            italic("value"),
            roman(
                " ...]. The timestamp is RFC 3339 in UTC with second precision. The label is a \
                 log level (ERROR, WARN, INFO, DEBUG, TRACE) or CONN. Every accepted connection \
                 produces one CONN line:",
            ),
        ],
    );
    example(&mut roff, CONN_EXAMPLE);
    paragraph(
        &mut roff,
        [roman(
            "CONN lines are always logged, independent of -v, -q and log_level. Only connection \
             events are labelled CONN. Control characters in messages are escaped, so an entry \
             never spans several lines. The CONN line format is a stable interface for fail2ban \
             filters: future versions only append new fields at the end of the line.",
        )],
    );
    paragraph(
        &mut roff,
        [roman(
            "Errors before the log is set up (e.g. an invalid configuration) are printed to \
             stderr. If the log file cannot be written (e.g. disk full), honeyporter keeps \
             accepting connections, writes the affected lines to stderr and retries the file \
             with every new line.",
        )],
    );

    roff.control("SH", ["SIGNALS"]);
    item(
        &mut roff,
        [bold("SIGHUP")],
        "Reopen the log file, e.g. after logrotate moved it (systemctl reload honeyporter). \
         Ignored when logging to stdout.",
    );
    item(
        &mut roff,
        [bold("SIGINT"), roman(", "), bold("SIGTERM")],
        "Stop accepting connections, write all pending log lines and exit with status 0.",
    );

    roff.control("SH", ["EXIT STATUS"]);
    item(
        &mut roff,
        [bold("0")],
        "Stopped by SIGINT or SIGTERM, or --help or --version.",
    );
    item(
        &mut roff,
        [bold("1")],
        "Startup or runtime error, e.g. a port cannot be bound, the log file cannot be opened, \
         or all listeners stopped unexpectedly.",
    );
    item(
        &mut roff,
        [bold("2")],
        "Invalid command-line arguments or configuration.",
    );

    roff.control("SH", ["FILES"]);
    item(
        &mut roff,
        [italic(DEFAULT_CONFIG_PATH)],
        "Default configuration file.",
    );
    item(
        &mut roff,
        [italic("/var/log/honeyporter/")],
        "Log directory of the systemd service (LogsDirectory=), for log_file.",
    );
    item(
        &mut roff,
        [italic("/usr/lib/systemd/system/honeyporter.service")],
        "systemd unit: runs honeyporter as a dynamic unprivileged user that may bind ports \
         below 1024. Not enabled by the Debian package.",
    );
    item(
        &mut roff,
        [
            italic("/etc/fail2ban/filter.d/honeyporter.conf"),
            roman(", "),
            italic("/etc/fail2ban/jail.d/honeyporter.conf"),
        ],
        "fail2ban filter and jails, both jails disabled. Enable the jail \"honeyporter\" \
         (journal) or \"honeyporter-file\" (log file) in /etc/fail2ban/jail.d/honeyporter.local.",
    );
    item(
        &mut roff,
        [italic("/etc/logrotate.d/honeyporter")],
        "logrotate configuration for the log file.",
    );
    item(
        &mut roff,
        [italic("/usr/share/doc/honeyporter/README.md")],
        "Full documentation, including fail2ban setup.",
    );

    roff.control("SH", ["EXAMPLES"]);
    paragraph(
        &mut roff,
        [roman("Listen on three ports and log to stdout:")],
    );
    example(&mut roff, "honeyporter --port 23 --port 2323 --port 3389");
    paragraph(
        &mut roff,
        [roman(
            "Run the systemd service after setting ports in the configuration file:",
        )],
    );
    example(&mut roff, "sudo systemctl enable --now honeyporter");

    roff.control("SH", ["SEE ALSO"]);
    paragraph(
        &mut roff,
        [
            bold("fail2ban-client"),
            roman("(1), "),
            bold("jail.conf"),
            roman("(5), "),
            bold("logrotate"),
            roman("(8), "),
            bold("systemctl"),
            roman("(1), "),
            bold("systemd.exec"),
            roman("(5)"),
        ],
    );
    paragraph(
        &mut roff,
        [roman(env!("CARGO_PKG_REPOSITORY").trim_end_matches('/'))],
    );

    roff
}

/// A new paragraph.
fn paragraph<const N: usize>(roff: &mut Roff, text: [Inline; N]) {
    roff.control("PP", []).text(text);
}

/// A tagged paragraph: `tag` on its own line, `text` indented below.
fn item<const N: usize>(roff: &mut Roff, tag: [Inline; N], text: &str) {
    roff.control("TP", []).text(tag).text([roman(text)]);
}

/// An unfilled example block (one command or log line).
fn example(roff: &mut Roff, line: &str) {
    roff.control("PP", [])
        .control("RS", ["4"])
        .control("nf", [])
        .text([roman(line)])
        .control("fi", [])
        .control("RE", []);
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::config_file::FileConfig;

    #[test]
    fn man_page_is_up_to_date() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(MAN_PAGE_PATH);
        let rendered = render();
        if std::env::var_os("UPDATE_MAN_PAGE").is_some() {
            std::fs::write(&path, &rendered).expect("write man page");
            return;
        }
        let versioned = std::fs::read(&path).unwrap_or_default();
        assert!(
            versioned == rendered,
            "{MAN_PAGE_PATH} is out of date; regenerate it with `UPDATE_MAN_PAGE=1 cargo test man_page`"
        );
    }

    #[test]
    fn man_page_documents_every_config_key_with_a_valid_example() {
        let all_keys: String = CONFIG_KEYS
            .iter()
            .map(|(line, _)| format!("{line}\n"))
            .collect();
        let config: FileConfig = toml::from_str(&all_keys).expect("documented keys parse");
        assert!(
            config.ports.is_some()
                && config.continue_on_bind_error.is_some()
                && config.log_file.is_some()
                && config.log_level.is_some(),
            "every key of FileConfig must be documented: {config:?}"
        );
    }
}
