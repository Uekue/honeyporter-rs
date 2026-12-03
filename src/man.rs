//! Man page `honeyporter(1)`.
//!
//! The page text is the roff template `docs/man/honeyporter.1.in`. This module
//! fills in its placeholders: `@VERSION@` with the crate version, and `@NAME@`,
//! `@SYNOPSIS@`, `@DESCRIPTION@` and `@OPTIONS@` with the sections that
//! `clap_mangen` renders from the `clap` definition ([`Cli`]), so options,
//! defaults and help texts stay in `src/cli.rs`. The rendered page is
//! versioned as `docs/man/honeyporter.1` (packaged by `cargo deb`); the test
//! `man_page_is_up_to_date` fails when it differs from the rendered one.
//! Regenerate it with `UPDATE_MAN_PAGE=1 cargo test man_page`.

use std::io::{self, Write};

use clap::CommandFactory;
use clap_mangen::Man;
use clap_mangen::roff::Roff;

use crate::cli::Cli;

/// Template of the man page.
const TEMPLATE: &str = include_str!("../docs/man/honeyporter.1.in");

/// Versioned man page, relative to the crate root.
const MAN_PAGE_PATH: &str = "docs/man/honeyporter.1";

/// Renders the complete man page.
///
/// The title line is part of the template: `clap_mangen` omits an empty date
/// field, which shifts source and manual into the wrong `.TH` fields. Every
/// section rendered by `clap_mangen` starts with the same roff preamble; the
/// page starts with it once.
fn render() -> String {
    let man = Man::new(Cli::command());
    let preamble = Roff::new().render();
    let section = |render: fn(&Man, &mut dyn Write) -> io::Result<()>| -> String {
        let mut out = Vec::new();
        render(&man, &mut out).expect("write to Vec");
        String::from_utf8(out)
            .expect("roff output is UTF-8")
            .strip_prefix(&preamble)
            .expect("roff output starts with the preamble")
            .trim_end()
            .to_owned()
    };
    let placeholders = [
        ("@VERSION@", env!("CARGO_PKG_VERSION").to_owned()),
        ("@NAME@", section(Man::render_name_section)),
        ("@SYNOPSIS@", section(Man::render_synopsis_section)),
        ("@DESCRIPTION@", section(Man::render_description_section)),
        ("@OPTIONS@", section(Man::render_options_section)),
    ];

    let mut page = preamble + TEMPLATE;
    for (placeholder, value) in placeholders {
        assert!(
            page.contains(placeholder),
            "the man page template lacks {placeholder}"
        );
        page = page.replace(placeholder, &value);
    }
    page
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
        let versioned = std::fs::read_to_string(&path).unwrap_or_default();
        assert!(
            versioned == rendered,
            "{MAN_PAGE_PATH} is out of date; regenerate it with `UPDATE_MAN_PAGE=1 cargo test man_page`"
        );
    }

    /// The tags of the CONFIGURATION FILE section (`.TP` items) are example
    /// lines of the configuration file; together they must set every key.
    #[test]
    fn man_page_documents_every_config_key_with_a_valid_example() {
        let section = TEMPLATE
            .split(".SH \"CONFIGURATION FILE\"\n")
            .nth(1)
            .and_then(|rest| rest.split("\n.SH ").next())
            .expect("template has a CONFIGURATION FILE section");
        let lines: Vec<&str> = section.lines().collect();
        let examples: String = lines
            .windows(2)
            .filter(|pair| pair[0] == ".TP")
            .map(|pair| {
                let line = pair[1]
                    .strip_prefix("\\fB")
                    .and_then(|l| l.strip_suffix("\\fR"));
                format!("{}\n", line.expect("item tag is set in bold"))
            })
            .collect();

        let config: FileConfig = toml::from_str(&examples).expect("documented examples parse");
        assert!(
            config.ports.is_some()
                && config.continue_on_bind_error.is_some()
                && config.log_file.is_some()
                && config.log_level.is_some(),
            "every key of FileConfig must be documented: {config:?}"
        );
    }
}
