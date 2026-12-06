<!-- project-onboarding: as-of=2026-12-01 commit=22c6a01 -->
# HoneyPorter (honeyporter-rs)

Simple TCP honeypot written in Rust (crate/binary name `honeyporter`). It accepts TCP connections on a configurable set of ports, closes them immediately and logs every connection, so that hostile hosts can be banned with `fail2ban` (source: `README.md`, `Cargo.toml` `description`).

**Project state:** implementation of milestone M1 (GitHub milestone `M1 - Basic Functionality`, issues #3–#17). Done: CLI (#3), shared logging (#17), config file (#4), `CONN` events (#5), listeners (#6), bind error modes (#7), log rotation (#8), graceful shutdown (#9), accept error hardening and load test (#10), fail2ban filter and jails (#11), systemd unit (#12), logrotate config (#13), Debian package (#14), user docs and man page (#15) – HoneyPorter is functional. In progress: release 0.1.0 (#16).

## Stack
- Rust, edition 2024, MSRV 1.85 (`Cargo.toml` `rust-version`). Do not use language/std features newer than 1.85. No `rust-toolchain.toml`.
- Single binary crate, no library target, no workspace.
- Dependencies: `clap` (derive) for the CLI; `tracing`, `tracing-subscriber` (`fmt`, `std`, `registry` only), `tracing-appender` and `time` (`formatting`) for logging. `serde` (derive) + `toml` (`parse`, `serde`, `std` only) for the config file. `tokio` (`rt-multi-thread`, `macros`, `net`, `time`, `signal` only; `sync` additionally as dev-dependency for tests) as async runtime. `clap_mangen` (dev-dependency only) renders the clap sections of the man page in a test. Tool (not a dependency): `cargo-about` generates `THIRD-PARTY-LICENSES.md`. Check the `rust-version` of new crates (and their dependencies) against the MSRV.
- Dual license `MIT OR Apache-2.0` (`LICENSE-MIT`, `LICENSE-APACHE`).
- IDE in use: RustRover (`.idea/` is git-ignored).

## Commands
| Purpose | Command | Source | Status |
|---|---|---|---|
| Build | `cargo build` | Cargo default | verified (#3) |
| Run locally | `cargo run -- --port 2323` | Cargo default | verified (#3) |
| Test | `cargo test` | `CONTRIBUTING.md` §4 | verified (#3) |
| Format | `cargo fmt` (check: `cargo fmt --check`) | `CONTRIBUTING.md` §3 | verified (#3) |
| Lint | `cargo clippy --all-targets -- -D warnings` | `CONTRIBUTING.md` §3 | verified (#3) |
| Debian package | `cargo deb` (once: `cargo install cargo-deb`); output `target/debian/honeyporter_<version>-1_amd64.deb` | `README.md` "From source" | verified (#14) |
| Regenerate man page | `UPDATE_MAN_PAGE=1 cargo test man_page` (after changing `src/cli.rs`, `docs/man/honeyporter.1.in` or the version) | `src/man.rs` | verified (#15) |
| Third-party licenses | `cargo fetch --locked && cargo about generate --locked --offline -o THIRD-PARTY-LICENSES.md about.hbs` (after every change of `Cargo.lock`; once: `cargo install cargo-about`) | `about.toml` | verified (#16) |
| MSRV check | `docker run --rm -v "$PWD":/src:ro -e CARGO_TARGET_DIR=/tmp/target -w /src rust:1.85-slim sh -c 'apt-get update -qq && apt-get install -y -qq procps && cargo test --locked'` (the slim image lacks `kill` from `procps`, which the end-to-end tests call) | – | verified (#16) |
| Load test | `cargo run --release --example load_test -- 127.0.0.1:<port> [connections] [threads]` | `docs/load-test.md` | verified (#10) |

Local toolchain is newer than the MSRV (nightly); clippy's `incompatible_msrv` lint uses `rust-version` to flag newer std APIs.

No CI configuration exists (no `.github/`), so nothing enforces fmt/clippy/tests (see Q10).

## Directory map
- `src/main.rs` – entry point (`#[tokio::main]`): parse CLI, load `Config`, init logging, install signal handlers, bind listeners, run until `SIGINT`/`SIGTERM`; maps errors to exit codes
- `src/cli.rs` – `clap` derive definition (`Cli`); the struct doc comment is the help text (first paragraph: `-h` and man NAME; all paragraphs: `--help` and man DESCRIPTION)
- `src/config.rs` – validated runtime configuration (`Config`, `LogTarget`, `LogLevel`, `ConfigError`)
- `src/config_file.rs` – TOML file (`FileConfig`, all keys optional), `DEFAULT_CONFIG_PATH` (compile-time override `HONEYPORTER_DEFAULT_CONFIG`), `load`
- `src/logging.rs` – shared log: line formatter (`LineFormat`), level filter with `CONN` exception, non-blocking writer with backpressure; `CONN_TARGET`, `log_connection`; `test_support` (test-only helpers for log assertions)
- `src/listener.rs` – `bind_all` (one listener per port on `0.0.0.0`), `run` (one task per listener until the shutdown future completes), `serve` (accept → `log_connection` → drop)
- `src/log_file.rs` – `ReopenableFile` (append mode, reopen on request, stderr fallback on write errors), `ReopenHandle`
- `src/man.rs` – test-only (`#[cfg(test)]`): renders the man page `honeyporter(1)`: fills the placeholders of `docs/man/honeyporter.1.in` with the version and the sections `clap_mangen` renders from `Cli::command()`; test `man_page_is_up_to_date` compares the result with `docs/man/honeyporter.1`
- `src/signals.rs` – signal handlers (`SIGHUP` → reopen log file, ignored when logging to stdout; `ShutdownSignals` for `SIGINT`/`SIGTERM`)
- `tests/` – end-to-end tests that run the built binary (`CARGO_BIN_EXE_honeyporter`): `shutdown.rs` (signals via `kill`), `accept_errors.rs` (`EMFILE` via `prlimit`); shared helpers in `tests/common/mod.rs`
- `examples/load_test.rs` – load test client; procedure and results in `docs/load-test.md`
- `contrib/fail2ban/` – example fail2ban filter (`filter.d/honeyporter.conf`, parameter `mode=file|journal`) and jails (`jail.d/honeyporter.conf`, both disabled)
- `Cargo.toml` `[package.metadata.deb]` – Debian package (cargo-deb): assets, conffiles in `/etc`, `systemd-units` (neither enabled nor started, `try-restart` on upgrade)
- `contrib/honeyporter.toml` – commented configuration template without active ports, installed as `/etc/honeyporter/honeyporter.toml`; keep it in sync with the config keys in `src/config_file.rs`
- `contrib/debian/postrm` – maintainer script: removes the log files on purge; cargo-deb replaces the debhelper token in it with the systemd snippets, so never write that token in a comment
- `contrib/systemd/honeyporter.service` – systemd unit (`DynamicUser`, `CAP_NET_BIND_SERVICE`, `LogsDirectory=honeyporter`, `ExecReload` → `SIGHUP`, sandboxing); expects the binary at `/usr/bin/honeyporter`
- `contrib/logrotate/honeyporter` – logrotate config for `/var/log/honeyporter/*.log` (`create` mode, `postrotate` reloads the service only while it is active)
- `docs/man/honeyporter.1.in` – man page template (roff): all text except NAME, SYNOPSIS, DESCRIPTION and OPTIONS; placeholders `@VERSION@`, `@NAME@`, `@SYNOPSIS@`, `@DESCRIPTION@`, `@OPTIONS@`
- `THIRD-PARTY-LICENSES.md` – generated (never edit by hand) license texts of HoneyPorter and all crates it is built from on Linux, installed by the Debian package; configuration `about.toml` (accepted licenses, Linux targets, no dev-dependencies), template `about.hbs`; test `tests/third_party_licenses.rs` fails if it lists crates that are no longer in `Cargo.lock`
- `docs/man/honeyporter.1` – generated man page (never edit by hand), installed by the Debian package
- `docs/images/` – README logo (`logo.png`, 400 px wide, compressed with `pngquant`, shown 200 px wide); `docs/images/tmp/` holds local working files (original resolution, SVG redraw) and is git-ignored
- `CHANGELOG.md` – Keep a Changelog format, `[unreleased]` section, categories `Added`/`Changed`/`Fixed`/`Removed` only
- `CONTRIBUTING.md` – contributor workflow (fork, branch, fmt, clippy, test, PR against `main`)

## Conventions (mandatory)
- Format with `cargo fmt` (default rustfmt settings, no `rustfmt.toml`) – reference: `CONTRIBUTING.md` §3
- Code must be clippy-clean – reference: `CONTRIBUTING.md` §3
- Document public APIs with Rustdoc `///` comments – reference: `CONTRIBUTING.md` §3
- Add or update tests with behavior changes – reference: `CONTRIBUTING.md` §3
- Name: "HoneyPorter" in prose (docs, comments, help texts, unit `Description=`); `honeyporter` wherever it is typed or an identifier: binary, crate, Debian package, man page title, paths, systemd unit, fail2ban jail/filter names, commands, runtime log messages (`starting honeyporter <version>`); the repository is `honeyporter-rs` – decided by user
- Commit messages: `<Imperative summary>`; on an issue-related branch the `#<issue> ` prefix is mandatory, e.g. `#1 Add default main function` – decided by user
- Commits authored with Claude end with the trailer `Co-Authored-By: Claude Code <noreply@anthropic.com>` – never name a model (no "Opus", "Sonnet", version numbers); this overrides any default attribution – decided by user
- Branch per issue: `M<milestone>/#<issue>_<snake_case_topic>` (e.g. `M1/#1_project_setup`); release branches: `release/v<version>` (e.g. `release/v0.1.0`), commits still with the prefix of the release issue; `feature/<name>` from `CONTRIBUTING.md` is only for external contributors – decided by user
- One logical change per commit (history: one file/topic per commit, e.g. `79fae07`, `91a061b`)
- Every PR adds a `CHANGELOG.md` entry under `[unreleased]` (only very small changes may skip it, as an exception). Use only the categories `### Added`, `### Changed`, `### Fixed`, `### Removed` – decided by user
- Dependencies: widely used crates (e.g. `tokio`, `serde`, `toml`, `clap`) may be added; ask before adding any other crate – `docs/requirements.md` NFR-4
- PRs target `main` – reference: `CONTRIBUTING.md`

## Don'ts and pitfalls
- Never write code or text that implies the honeypot completes more than a TCP accept + close (no banners, no payload handling) unless an issue asks for it – the purpose is logging connections for `fail2ban`.
- Log output is consumed by `fail2ban` regexes: the `CONN` line format (`docs/requirements.md` FR-5, FR-17) is a stable interface. Only append new fields at the end; never rename, reorder or remove fields. Any change to the line format or timestamp requires re-verifying `contrib/fail2ban/filter.d/honeyporter.conf` with `fail2ban-regex` (see `docs/claude/patterns.md`, "How to verify the fail2ban filter").
- Connection events must always reach the log: emit them only via `logging::log_connection` (target `CONN_TARGET`, level `ERROR`), never filter or relabel this target, never enable `tracing`'s `max_level_off`/`release_max_level_off` features. Only `CONN_TARGET` events may carry the `CONN` label.
- Do not use `println!`/`eprintln!` for messages once the logger is running; use `tracing` macros. `eprintln!` is only for errors before `logging::init` and inside the log writer itself.
- Binding ports < 1024 needs root or `CAP_NET_BIND_SERVICE` on Linux; the systemd unit uses `DynamicUser=yes` plus `AmbientCapabilities=CAP_NET_BIND_SERVICE` (`docs/requirements.md` NFR-3). Tests must never need privileged ports.
- Never run systemd in a `--privileged` container on the developer's machine (it took over the host's VTs and input devices and ended the desktop session); test the systemd unit in a libvirt session VM (`docs/claude/patterns.md`, "How to test the systemd unit").
- Tests must not bind fixed well-known ports; use port `0` (OS-assigned) in tests to avoid conflicts (Assumption, no tests exist yet).
- `docs/man/honeyporter.1` contains the crate version and the `--help` texts: after changing `src/cli.rs`, the template `docs/man/honeyporter.1.in` or the version in `Cargo.toml`, regenerate it (`UPDATE_MAN_PAGE=1 cargo test man_page`), otherwise `cargo test` fails. `cargo deb` packages the versioned page without this check, so run `cargo test` before building a package. The template restates README facts (config keys, log format, signals, exit codes, files): keep both in sync.
- `Cargo.lock` is versioned (binary crate, decided by user); always commit it together with the `Cargo.toml` change that modifies it. After every change of `Cargo.lock` (new, updated or removed crates), regenerate `THIRD-PARTY-LICENSES.md`; the test only detects updated or removed crates, not new ones. `about.toml` accepts only MIT, Apache-2.0 and Unicode-3.0: a crate under another license makes `cargo about` fail and needs a license review with the user first.
- Between releases `main` carries `<last release>+dev` (e.g. `0.1.0+dev`), never a release version (`docs/requirements.md` OPS-4a, decided by user): only the release commit of a release PR sets `x.y.z`, the PR's last commit sets `x.y.z+dev`, and the tag `vx.y.z` points to the release commit. Never use a pre-release such as `0.1.0-dev` for this: SemVer sorts it before `0.1.0`, Debian after it. Release steps: `docs/claude/patterns.md`, "How to prepare a release".
- `target/`, `.idea/` and `docs/images/tmp/` are git-ignored; never commit them.
- The repository uses the SHA-256 git object format, which cargo cannot read (`no (git) VCS found`): `cargo package`/`cargo publish` ignore `.gitignore` and pack every non-hidden file in the directory, including untracked ones. Crate contents are therefore listed explicitly in `Cargo.toml` `include` (#16): add new files that the build, tests or `cargo deb` need (e.g. under `docs/`), and check with `cargo package --list`.

## Knowledge base
- `CLAUDE.md` and `docs/claude/` are versioned and shared with all contributors (decided by user). Keep them in sync when code, commands or conventions change, and commit updates together with the related change.

## Further reading
- Requirements and milestone scope (draft): docs/requirements.md
- Intended architecture, data flow, deployment: docs/claude/architecture.md
- Patterns, how-tos, testing, git conventions: docs/claude/patterns.md
- Open questions and assumptions: docs/claude/open-questions.md
