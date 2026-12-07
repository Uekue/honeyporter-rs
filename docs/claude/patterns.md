<!-- project-onboarding: as-of=2026-12-01 commit=22c6a01 -->
# Patterns and conventions

Code patterns established so far come from #3 (CLI and configuration). Extend this file when new patterns appear (logging, concurrency, signal handling). Agreed design decisions (config, logging format, `tokio`) are in `docs/requirements.md`; code-level patterns are still for the user to decide.

## Code style
- Rule: default `rustfmt` formatting, clippy-clean code, Rustdoc `///` on public APIs.
- Reference: `CONTRIBUTING.md` §3 "Make Your Changes".
- No `rustfmt.toml`/`clippy.toml` exists, so default settings apply.

## CLI definition
- Rule: CLI is a `clap` derive struct in `src/cli.rs`; option names are fixed by `docs/requirements.md` FR-7e. All options are optional at parse level, validation happens in `Config` (values can also come from the config file).
- The struct's doc comment is user-facing help text: its first paragraph is shown by `-h` and in the man page NAME, all paragraphs by `--help` and in the man page DESCRIPTION. Put developer notes in the module doc (`//!`) or a `//` comment.
- Validate value ranges in clap where possible (e.g. `value_parser!(u16).range(1..)` for ports) so error messages are consistent, and repeat the check in `Config` for values from the config file.
- CLI values that can also come from the config file are exposed as `Option` (e.g. `Cli::log_level()` returns `None` without `-v`/`-q`, `Cli::continue_on_bind_error()` returns `None` without `--continue-on-bind-error`/`--halt-on-bind-error`). Boolean settings get a pair of opposite flags (`conflicts_with`) so the CLI can override the file in both directions, so the file value applies unless the CLI sets one.
- Reference: `src/cli.rs` `Cli`.
- Help texts are also rendered into the man page (roff): write plain text, no Markdown backticks.
- Man page: the text is the roff template `docs/man/honeyporter.1.in` (ripgrep-style); `src/man.rs` replaces `@VERSION@` and the placeholders `@NAME@`, `@SYNOPSIS@`, `@DESCRIPTION@`, `@OPTIONS@` with the sections `clap_mangen` renders (each stripped of the roff preamble, which the page carries once). `clap_mangen` cannot add custom sections (only `long_about` → DESCRIPTION and `after_long_help` → a fixed "EXTRA" section, both plain text), hence the template. The `.TH` line is in the template because `clap_mangen` drops an empty date field, which shifts source and manual. Template style (man-pages(7)): one sentence per line, `\-` for option dashes and minus signs, `\(en` for ranges, `e.g.\&` to avoid sentence spacing, `\fB…\fR` for the `.TP` tags of config keys (a test parses them as TOML; macro arguments like `.B` would eat the double quotes). Never write the placeholder names in template comments: they are replaced there too. Check with `man -l docs/man/honeyporter.1` and `groff -man -ww -z docs/man/honeyporter.1`. Derived from #15.

## Configuration and validation
- Rule: `Config` (`src/config.rs`) is the only validated form of the settings; code outside `cli`/`config` uses `Config`, never `Cli`. Construction validates and returns `Result<Config, ConfigError>`.
- Sources: `Config::load(cli)` reads the file (`config_file::load`) and calls `Config::from_sources(cli, file)`, which merges with `cli_value.or(file_value).unwrap_or(default)` and validates afterwards. A CLI port list replaces the file list.
- New setting checklist: field in `Cli` (as `Option` or flag pair), key in `FileConfig` (`Option`, `deny_unknown_fields` stays), merge in `from_sources`, field in `Config`, README options table and TOML example, requirements FR-7e.
- Reference: `src/config.rs` `Config::load`, `Config::from_sources`, `validate_ports`; `src/config_file.rs` `load_from`.

## Error handling and exit codes
- Rule: error types are hand-written enums implementing `Display` + `std::error::Error` (no `thiserror`/`anyhow` so far). Messages are lowercase, name the offending value and, where useful, the option to fix it.
- `main` prints errors as `error: <message>` on stderr and returns an `ExitCode`. Invalid configuration exits with code 2 (`EXIT_INVALID_CONFIG`), the same code clap uses for invalid arguments; other startup errors exit with code 1 (`EXIT_STARTUP_ERROR`, FR-18). Runtime errors also exit with code 1 (`EXIT_RUNTIME_ERROR`, e.g. `listener::ListenersStopped`); a requested shutdown exits with code 0.
- Do not add `#[expect(dead_code)]` for fields that will be used by later issues: derived `PartialEq`/clap code already counts as a read, so the expectation is unfulfilled and fails clippy.
- A function that is only called by a later issue gets `#[cfg_attr(not(test), expect(dead_code, reason = "called by ... (#n)"))]`; the expectation fails clippy as soon as the function is used, which reminds to remove it. Reference: `src/logging.rs` `log_connection`.
- Reference: `src/config.rs` `ConfigError`, `src/main.rs` `main`.

## Logging
- Rule: use `tracing` macros (`error!`, `warn!`, `info!`, `debug!`, `trace!`) for operational messages; plain message text, extra values as fields after it (`warn!(port = 23_u16, "cannot bind")` → `WARN cannot bind port=23`).
- Connection events: always call `logging::log_connection(peer, local)`; never emit `CONN_TARGET` events by hand. It writes `src_ip`, `src_port`, `dst_ip`, `dst_port` in this fixed order at level `ERROR` and unmaps IPv4-mapped IPv6 addresses (`to_canonical()`).
- The line format is produced by `LineFormat` (own `FormatEvent`), not by `tracing-subscriber`'s default format; fields are printed in declaration order, control characters are escaped.
- `logging::init` returns a `WorkerGuard` that `main` keeps until exit (flushes the queue on drop; the guard waits at most about 1.1 s). Never end the process with `std::process::exit` after `logging::init`: it skips the drop and loses queued lines; return an `ExitCode` from `main` instead.
- Reference: `src/logging.rs` `init`, `subscriber`, `LineFormat`, `LineVisitor`.

## Async and networking
- Rule: `tokio` multi-thread runtime via `#[tokio::main]` in `src/main.rs`; one task per listener (`JoinSet` in `listener::run`). No other runtime, no blocking I/O in tasks except logging (intentional backpressure).
- Connection handling order is fixed: accept → `log_connection(peer, local)` → drop the stream. Logging happens before closing, so the log line exists once the peer sees the close; never read from or write to the stream (FR-2).
- `local` is `stream.local_addr()` (the real destination IP, not `0.0.0.0`), falling back to the listener address; the connection is logged in every case.
- Shutdown: `run(listeners, shutdown)` waits in `tokio::select!` for the shutdown future or for tasks ending, then `abort_all()` and awaits every task. A task is only cancelled at an `.await`, never inside the synchronous `log_connection`, so after the join every accepted connection's line is in the log queue; `main` then returns and the `WorkerGuard` drop writes the queue (FR-10a).
- Accept errors never end the loop (NFR-2a). `is_connection_error` (errors of one pending connection, e.g. `ConnectionAborted`) → `debug!` and accept again immediately: a peer can trigger them at will, so never warn or pause for them. Everything else → pause `ACCEPT_ERROR_PAUSE` (100 ms); `AcceptFailures` limits reports to start (`WARN`), reminder at most every `ACCEPT_ERROR_REMINDER` (60 s), recovery (`INFO`). Same "report only transitions" idea as `ReopenableFile` (FR-15a). `AcceptFailures` takes `now: Instant` as parameter so it is unit-testable without a clock.
- Never spawn a task or keep state per connection; memory must not grow with the number of connections (NFR-2, checked by the load test in `docs/load-test.md`).
- Bind errors: `bind_all(ports, continue_on_bind_error)` stops at the first failing port (`BindError::Port`) or, in continue mode, logs `WARN skipping port …` and returns `BindError::NoPort` only if nothing could be bound. `main` logs the error and exits with code 1.
- Reference: `src/listener.rs` `serve`, `run`, `bind_all`.

## Signals and log file
- Rule: signal handlers live in `src/signals.rs` and are `tokio` tasks (`tokio::signal::unix`). They only set flags or notify; the actual work happens elsewhere (e.g. `ReopenHandle::request`, the reopen happens before the next line is written).
- Install a handler for every signal the service may receive in normal operation (`SIGHUP` even without a log file), otherwise the default action terminates the process.
- `ReopenableFile::write` always returns `Ok`: `tracing-appender` silently drops a line on error. Errors are handled inside (stderr fallback, reopen on the next line, report only state transitions). Its own messages use `writeln!` to the fallback, never `tracing` (recursion).
- Install handlers before binding ports (`ShutdownSignals::install` in `main`), so a signal during startup is buffered instead of killing the process; pass `ShutdownSignals::wait()` as future to whatever should stop.
- Reference: `src/signals.rs` `spawn_sighup_handler`, `ShutdownSignals`; `src/log_file.rs` `ReopenableFile`.

## Changelog
- Rule: maintain `CHANGELOG.md` in Keep a Changelog 1.0.0 format; new entries go under `## [unreleased]`.
- Categories: only `### Added`, `### Changed`, `### Fixed`, `### Removed` (decided by user; `Deprecated` and `Security` from Keep a Changelog are not used). Not yet documented for external contributors (see Q12).
- Every PR adds an entry; only very small changes may skip it, as an exception (decided by user).
- `Changed`, `Fixed` and `Removed` describe differences to the previous release. Until the first release (0.1.0, #16) everything is new, so all entries go under `Added`; a change to an unreleased feature updates or extends its `Added` entry instead (decided by user).
- Entry style: one line, user-facing, issue number at the end, e.g. `- Command-line options ... (#3)`.
- Reference: `CHANGELOG.md`.

## How to …

### How to make a change (contribution workflow)
Derived from `CONTRIBUTING.md` and branch/commit history of issue #1 (`e852151`..`22c6a01`).
1. Work on a branch per issue. Maintainer: `M<milestone>/#<issue>_<topic>` (e.g. `M1/#1_project_setup`), releases `release/v<version>`; external contributors: `feature/<name>` per `CONTRIBUTING.md`.
2. Commit in small, single-topic steps, message `#<issue> <Imperative summary>` (prefix mandatory on issue branches).
3. Run `cargo fmt`, `cargo clippy`, `cargo test`.
4. Add a `CHANGELOG.md` entry under `[unreleased]` (`Added`/`Changed`/`Fixed`/`Removed`); skip only for very small changes.
5. Open a PR against `main`, referencing the issue number.

### How to verify the fail2ban filter
fail2ban is not installed on the development machine; use a container with the target server's distribution (decided by user: Ubuntu 26.04, fail2ban 1.1.0). Derived from #11.
1. Build the image once: `Dockerfile` with `FROM ubuntu:26.04` and `apt-get install -y --no-install-recommends fail2ban python3-systemd`; tag `honeyporter-f2b-test:ubuntu-26.04`.
2. Log file mode: write a sample log with real lines from the release binary plus forged lines (`ERROR CONN src_ip=…`, messages containing `CONN src_ip=…`, a timestamp not at the line start). Run `fail2ban-regex --print-all-matched --print-all-missed /work/sample.log 'honeyporter[mode=file]'` with the filter mounted to `/etc/fail2ban/filter.d/honeyporter.conf`. Only real `CONN` lines may match.
3. Time zone: run once with `-e TZ=Europe/Berlin` and `-v`; the reported time must be the UTC timestamp converted to local time.
4. journald mode (real journal, no root needed): run HoneyPorter as a transient user unit (`systemd-run --user --unit=honeyporter-f2btest --collect …`), emit forged lines from a second unit with `-p SyslogIdentifier=honeyporter`, copy `/var/log/journal/*/user-$(id -u).journal` and run `fail2ban-regex -m "_SYSTEMD_USER_UNIT=<unit>.service" 'systemd-journal[journalfiles=/work/journal/user-1000.journal]' 'honeyporter[mode=journal]'`. User units set `_SYSTEMD_USER_UNIT`, so the test overrides the filter's `_SYSTEMD_UNIT` match.
5. Action parameters such as `blocktype` only take effect inside the ban action (`banaction = %(banaction_allports)s[blocktype=drop]`); as a separate jail option they are silently ignored. Check the resolved rule with `fail2ban-client -d` (e.g. `saddr @<addr_set> drop`).
   Docker variant (`chain_hook=prerouting, chain_priority=-150`, own `table=f2b-honeyporter`): verified in a container netns (`--cap-add NET_ADMIN`, image with `nftables`) with an emulated Docker DNAT (`nat prerouting` priority -100, redirect 8080 → 9090) next to a jail on the default `input` hook: connected before `fail2ban-client set <jail> banip`, timeout after, connected after `unbanip`. The global variant (`action.d/nftables.local` with `[Init]` `chain_hook`/`chain_priority`) applies to `nftables-allports` and `nftables-multiport` (both include `nftables.conf`), parameters in a jail's `banaction` still override it; checked with `fail2ban-client -d`.
6. Jail config: copy both files into the container with `enabled = true`, run `fail2ban-client -t`, then start `fail2ban-server -b` and append a `CONN` line to the log file; `fail2ban-client status honeyporter-file` must show the ban (the `nft` errors are expected, the container has no firewall).

### How to test the systemd unit
Never run systemd in a `--privileged` Docker container on the developer's desktop: it shares `/dev`, `/sys` and `/proc/sys` with the host, takes over VTs and input devices and ended the graphical session (2026-12-02). Use a VM in the user's libvirt session instead (no root, no network, no host devices). Derived from #12.
1. Download the Debian cloud image (`https://cloud.debian.org/images/cloud/trixie/latest/debian-13-genericcloud-amd64.qcow2`), verify it with `SHA512SUMS`, create an overlay: `qemu-img create -f qcow2 -b debian-13.qcow2 -F qcow2 test.qcow2 4G`.
2. Seed ISO (`genisoimage -volid cidata -joliet -rock`) with `user-data`, `meta-data`, the release binary, the unit and a test script. `user-data` `runcmd`: stop and mask `serial-getty@ttyS0.service` (its hangup cuts off output written to `/dev/ttyS0`), mount `LABEL=cidata`, run the test script into a file, `cat` it to `/dev/ttyS0` between markers, `poweroff`.
3. `virt-install --connect qemu:///session --import --osinfo debian13 --network none --graphics none --video vga --serial file,path=serial.log --noautoconsole …`. Without a video device (`--graphics none` alone) the Debian cloud kernel resets right after GRUB.
4. Wait until `virsh -c qemu:///session domstate` is `shut off`, read the output between the markers, `virsh undefine` and delete the overlay.
5. The test script checks: dynamic user and capabilities (`/proc/<pid>/status`: only `CAP_NET_BIND_SERVICE`, `NoNewPrivs: 1`, `Seccomp: 2`), ports < 1024 listening and logging, `systemctl stop` → exit code 0, log file in `/var/log/honeyporter/` (mode `0600`), rotation with `systemctl reload`, `systemd-analyze security`, no restart after exit code 2, restart after 10 s on a bind error. Connect with bash `/dev/tcp` (no `nc` in the cloud image); occupy a port with `python3`.
6. Packages missing in the cloud image (e.g. `logrotate`): the VM has no network, so download the `.deb` files with an unprivileged container (`docker run --rm -v <dir>:/out debian:trixie sh -c 'apt-get update && cd /out && apt-get download logrotate libpopt0'`), put them on the seed ISO and `dpkg -i` them in the test script.
7. Load during rotation: use `examples/load_test` (copy it to the seed ISO); a bash `/dev/tcp` loop is too slow, so rotations see no traffic. Rotate with `logrotate -f` every 0.1 s once the first `CONN` line exists, then count `CONN` lines over all files (`zcat -f`). Derived from #13.
8. Debian package (#14): put two builds on the seed ISO (`cargo deb -o <file>`, the second with `--deb-version <v>-2` and a changed `contrib/honeyporter.toml`, then restore the file) and install them with `apt-get -y -o Dpkg::Options::=--force-confdef -o Dpkg::Options::=--force-confold install ./x.deb` (`DEBIAN_FRONTEND=noninteractive`; works offline when all dependencies are installed). For a fail2ban ban in the VM, add a `dummy` interface with `192.168.1.50/24` and set `ignoreself = false`; it bans `127.0.0.1` as well, so `fail2ban-client stop <jail>` before later connection checks.

### How to prepare a release
Derived from #16 (0.1.0). Branch `release/v<version>`, one PR. Versions: `main` carries `<last release>+dev` between releases; only the tagged release commit carries a release version (OPS-4a, decided by user). No CI exists (OPS-5), so run every check by hand.
0. Dependencies: `cargo update --dry-run` lists outdated crates. Update at least yanked ones in a separate commit before the release commit (`cargo update -p <crate>`, regenerate `THIRD-PARTY-LICENSES.md`); `cargo publish --dry-run` warns about them (`package … in Cargo.lock is yanked`). In #16, `pin-project-lite` 0.2.18 was yanked after the release commit was merged and tagged, so the release commit had to be redone.
1. Release commit `#<issue> Release x.y.z`: set `version` in `Cargo.toml` (from `<prev>+dev` to `x.y.z`), run `cargo build` (updates `Cargo.lock`), `UPDATE_MAN_PAGE=1 cargo test man_page` (the man page contains the version) and regenerate `THIRD-PARTY-LICENSES.md` (CLAUDE.md, Commands; it lists HoneyPorter with its version). `CHANGELOG.md`: rename `[unreleased]` to `[x.y.z] - <date>`, add an empty `[unreleased]` above it, and the links `[unreleased]: …/compare/vx.y.z...HEAD` and `[x.y.z]: …/releases/tag/vx.y.z` (later releases: `…/compare/v<prev>...vx.y.z`).
2. On the release commit: check that `git diff` shows only expected changes, then `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, `groff -man -ww -z docs/man/honeyporter.1`, the MSRV check (CLAUDE.md, Commands), `cargo package --list` (only files from `include`), `cargo package` and test the unpacked crate (`tar -xzf target/package/honeyporter-<v>.crate`, `cargo test --locked` and `cargo deb` inside; `cargo publish --dry-run` puts it under `target/package/tmp-crate/` instead), `cargo publish --dry-run` (read its full output: no warnings allowed), `cargo deb`.
3. Last commit of the branch `#<issue> Set the development version x.y.z+dev`: version `x.y.z+dev`, `Cargo.lock`, man page and `THIRD-PARTY-LICENSES.md` as in step 1; no changelog entry. Run `cargo test`.
4. After the merge (maintainer only, irreversible steps): tag the release commit itself, not the merge commit (`git tag -a vx.y.z <release commit> -m "HoneyPorter x.y.z"`), but push the tag only after the checks below. Publish from a clean checkout of the tag, because cargo cannot see git in this repository and would pack untracked files (CLAUDE.md, pitfalls): `git worktree add <dir> vx.y.z`, then inside `cargo test --locked` and `cargo publish --dry-run` (no warnings, e.g. no yanked crates; otherwise delete the local tag and fix the release first), then push the tag, `cargo publish`, `cargo deb`. Create the GitHub release from the tag with the changelog section and the `.deb`, check the README on crates.io (logo via relative path), remove the worktree and delete the release branch.
5. Fixes for an older release (only if needed): branch `release/vx.y` from its tag, release `x.y.(z+1)` from there and port the fix to `main`.

## Testing
- Unit tests live in `#[cfg(test)] mod tests` at the end of each module; test names describe the behavior (`rejects_duplicate_ports`).
- CLI tests: `Cli::try_parse_from(...)` with a small `parse` helper, `Cli::command().debug_assert()` to validate the definition. Reference: `src/cli.rs` `tests`.
- Validation tests match the exact `ConfigError` variant with `matches!` (`ConfigError` holds `io::Error` and is not `PartialEq`). Reference: `src/config.rs` `tests`.
- File tests use a small `TempFile` helper (unique path in `std::env::temp_dir()`, removed on drop) and `load_from` with an explicit default path. Reference: `src/config_file.rs` `tests`.
- Log file tests use a `TempDir` helper and inject a `Buffer` as stderr fallback (`ReopenableFile::with_fallback`); `/dev/full` simulates a full disk. Never send real signals in unit tests (they would affect the whole test process). Reference: `src/log_file.rs` `tests`.
- End-to-end tests in `tests/` (one file per topic, `mod common;` for the shared helpers in `tests/common/mod.rs`) run the built binary (`env!("CARGO_BIN_EXE_honeyporter")`): always pass `--config` with an empty temp file (a config at the default path must not affect tests), use a free port from `free_port()`, send signals with the `kill` command (no `libc` dependency), and bound every wait with `TIMEOUT`. To prove that queued lines are written on shutdown, the stdout reader pauses after the `listening on` line until the signal is sent, so lines pile up in the log queue. `SIGHUP` reopening is still checked manually. Reference: `tests/shutdown.rs`.
- Real OS errors in end-to-end tests: `prlimit --pid <pid> --nofile=<soft>:` lowers the open file limit of the running binary to the next free fd number, so `accept` fails with `EMFILE`; raising it again tests recovery. Reference: `tests/accept_errors.rs`.
- Check that a new test can fail: temporarily break the code (e.g. `std::process::exit(0)` instead of returning from `main`) and run it; revert afterwards.
- fail2ban compatibility is tested in unit tests with `banned_host(line)`, which mimics the shipped filter anchored directly after the timestamp. Reference: `src/logging.rs` `tests`. The filter itself is verified with `fail2ban-regex` (see "How to verify the fail2ban filter").
- Logging tests: `capture(level, seconds, || ...)` runs code under a scoped subscriber with an in-memory `Buffer` and a fixed `Clock`, then compares exact lines. Backpressure test uses a `GatedWriter` that blocks until opened. Reference: `src/logging.rs` `tests`.
- Network tests bind to `127.0.0.1:0` (or `bind_all(&[0])`) and read the assigned port, never fixed or privileged ports. They use `#[tokio::test]` (current-thread runtime, so spawned tasks see the scoped subscriber), `logging::test_support::test_subscriber` with `tracing::subscriber::set_default`, and a blocking `std::net::TcpStream` client inside `spawn_blocking` with a read timeout. Occupied ports for error tests come from `occupy_port()` (std listener on `0.0.0.0:0`). Do not compare OS error texts literally; check the line prefix instead. Reference: `src/listener.rs` `tests`.

## Git conventions
- Commit messages: imperative, capitalized summary, no trailing period. On an issue-related branch the `#<issue> ` prefix is mandatory (decided by user). Examples:
  - `#1 Add default main function` (`22c6a01`)
  - `#1 Add .idea directory to .gitignore` (`e852151`)
  - Without issue context (example from `CONTRIBUTING.md`): `Add support for HTTP-Banner`
- Co-author trailer for commits created with Claude: `Co-Authored-By: Claude Code <noreply@anthropic.com>`, without any model name or version (decided by user, 2026-12-01).
- Branches (decided by user):
  - Maintainer: `M<milestone>/#<issue>_<snake_case_topic>`, e.g. `M1/#1_project_setup`; releases: `release/v<version>`, e.g. `release/v0.1.0` (commits with the prefix of the release issue, e.g. `#16 `).
  - External contributors (forks): `feature/<name>` as documented in `CONTRIBUTING.md` §2.
  - Claude works for the maintainer, so use the maintainer scheme.
- Default branch: `main` (`origin/main`).
