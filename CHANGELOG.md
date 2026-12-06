# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/).

## [unreleased]

## [0.1.0] - 2026-12-06

### Added
- Basic project setup
- Command-line options `--port`, `--continue-on-bind-error`, `--halt-on-bind-error`, `--log-file`, `--config` and `-v`/`-q` for the log level; invalid port lists (empty, port `0`, duplicates) abort with exit code 2 (#3)
- Shared log for connection events and operational messages with `tracing`: one line per event, connection events labelled `CONN` and always logged, control characters escaped; lines are never dropped under load (#17)
- TOML configuration file with the keys `ports`, `continue_on_bind_error`, `log_file` and `log_level`; read from `/etc/honeyporter/honeyporter.toml` if it exists (path changeable at build time with `HONEYPORTER_DEFAULT_CONFIG`) or from `--config <PATH>`; command-line options override file values (#4)
- Listens on the configured TCP ports on all IPv4 addresses, logs every accepted connection as a `CONN` line and closes it immediately without reading or sending data; a port that cannot be bound stops startup with exit code 1 (#5, #6)
- With `--continue-on-bind-error` (or `continue_on_bind_error = true`), ports that cannot be bound are skipped with a warning; startup still fails with exit code 1 if no port can be bound at all (#7)
- Log file rotation: `SIGHUP` reopens the log file (`logrotate` `create` mode, `systemctl reload`); `copytruncate` works without a signal. While the log file cannot be written, log lines go to stderr and the service keeps running (#8)
- Graceful shutdown on `SIGINT` and `SIGTERM`: stops accepting connections, writes all pending log lines and exits with code 0 (#9)
- Accept errors never stop a listener: errors of a single connection are retried immediately and logged only at `DEBUG`; other errors (e.g. too many open files) pause accepting for 100 ms and are logged when they start, at most once a minute while they last, and when accepting works again (#10)
- Load test client (`examples/load_test.rs`) and procedure with results in `docs/load-test.md` (#10)
- Example `fail2ban` filter and jails in `contrib/fail2ban/` for journald and log file; the filter only matches `CONN` lines and the journald jail only trusts entries of `honeyporter.service`; commented ban actions drop packets silently or also block Docker containers (#11)
- systemd unit `contrib/systemd/honeyporter.service`: runs as a temporary unprivileged user (`DynamicUser=yes`) that may bind ports below 1024 (`CAP_NET_BIND_SERVICE`), provides `/var/log/honeyporter/` for the log file, reopens the log file on `systemctl reload`, restarts on failure except for an invalid configuration (exit code 2) and restricts the service with systemd sandboxing options (#12)
- Example `logrotate` configuration `contrib/logrotate/honeyporter`: daily rotation of `/var/log/honeyporter/*.log` in `create` mode, 14 compressed files; reloads HoneyPorter after rotation only while the service is running (#13)
- Debian package built with `cargo deb`: binary, systemd unit (neither enabled nor started on install), commented configuration template `/etc/honeyporter/honeyporter.toml` without active ports, fail2ban filter and disabled jails in `/etc/fail2ban/`, logrotate configuration; `purge` also removes the log files (#14)
- Man page `honeyporter(1)`, generated from the command-line definition and installed by the Debian package; README quick start (#15)
- Crate metadata and contents for crates.io; licenses of all dependencies in `THIRD-PARTY-LICENSES.md`, installed by the Debian package; license terms for contributions (#16)

[unreleased]: https://github.com/Uekue/honeyporter-rs/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/Uekue/honeyporter-rs/releases/tag/v0.1.0
