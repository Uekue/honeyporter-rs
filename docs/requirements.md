# HoneyPorter – Requirements

Status: **M1 scope agreed.** Remaining open items: OPS-5 (CI).

## Status legend
- **Confirmed** – agreed by the maintainer or stated in `README.md` / `Cargo.toml`
- **Proposed** – suggestion, not yet agreed
- **Open** – needs a decision

## 1. Purpose and context

HoneyPorter is a lightweight TCP honeypot. It listens on a configurable set of ports where no real service runs. Any host that opens a connection to one of these ports is considered hostile. HoneyPorter accepts the connection, closes it immediately and logs it. `fail2ban` reads the log and bans the source address.

HoneyPorter itself does **not** ban anyone. Banning is delegated to `fail2ban`.

```
attacker ──TCP handshake──▶ HoneyPorter (port N) ──log line──▶ fail2ban ──▶ firewall ban
                               └── close immediately
```

## 2. Milestones

| Milestone | Goal | Status |
|---|---|---|
| M1 | Minimal honeypot usable with `fail2ban` and installable as a Debian package: listen, accept, close, log (stdout or logrotate-safe file); CLI + TOML config; example `fail2ban` and systemd configuration; Debian packaging; first release `0.1.0` on GitHub and crates.io. | Confirmed |
| M2+ | Port ranges (FR-8), IPv6 and configurable bind addresses (FR-9), further items to be defined. | Confirmed |

M1 issues: GitHub milestone `M1 - Basic Functionality`.

## 3. Functional requirements

### 3.1 Listening and connection handling

| ID | Requirement | Milestone | Status |
|---|---|---|---|
| FR-1 | Listen for TCP connections on a configurable set of ports. | M1 | Confirmed |
| FR-1a | In M1, HoneyPorter listens on all IPv4 addresses (`0.0.0.0`); bind addresses are not configurable yet (see FR-9). | M1 | Confirmed |
| FR-2 | Accept each incoming connection and close it immediately, without sending or reading any payload. | M1 | Confirmed |
| FR-8 | Support port ranges in addition to single ports (e.g. `2000-2010`). | M2+ | Confirmed |
| FR-9 | Listen on IPv4 and IPv6; configurable bind address(es). | M2+ | Confirmed |
| FR-10 | Shut down gracefully on `SIGINT` / `SIGTERM`. | M1 | Confirmed |
| FR-10a | Shutdown sequence: log `received SIGINT`/`SIGTERM, shutting down`, stop all listener tasks and close the listeners, write all queued log lines, exit with code `0`. The handlers are installed before the ports are bound, so a stop request during startup is not lost. Writing the queued lines waits at most about 1 s (fixed limit of `tracing-appender`); if the log output is blocked longer (e.g. a stdout pipe nobody reads), the remaining lines are lost. If every listener task ends unexpectedly at runtime, HoneyPorter exits with code `1` (FR-18). | M1 | Confirmed |
| FR-11 | If a configured port cannot be bound at startup (in use, no permission), HoneyPorter aborts with a clear error message and a non-zero exit code (default). The boolean setting `--continue-on-bind-error` (CLI flag) / `continue_on_bind_error` (config file, default `false`) switches to "continue" mode: the port is skipped and a warning is logged. `--halt-on-bind-error` explicitly selects the default behavior and overrides `continue_on_bind_error = true` from the config file; `--continue-on-bind-error` and `--halt-on-bind-error` together are an error. | M1 | Confirmed |
| FR-11a | In "continue" mode, HoneyPorter still aborts if *no* port could be bound. | M1 | Confirmed |
| FR-12 | Only completed TCP handshakes (userspace `accept`) are detected; half-open SYN scans are not. | M1 | Confirmed |

### 3.2 Logging

| ID | Requirement | Milestone | Status |
|---|---|---|---|
| FR-3 | Log every accepted connection, one line per connection. | M1 | Confirmed |
| FR-4 | Each log line contains: timestamp, source IP (`src_ip`), source port (`src_port`), destination IP (`dst_ip`, the local address the connection was accepted on), destination port (`dst_port`). | M1 | Confirmed |
| FR-5 | Connection log line format: RFC 3339 UTC timestamp (second precision), the label `CONN`, then `key=value` pairs; no message text. New fields are only ever appended at the end, so existing `fail2ban` filters keep working. Example: `2026-12-01T10:15:03Z CONN src_ip=192.168.1.50 src_port=51234 dst_ip=192.168.1.10 dst_port=23` | M1 | Confirmed |
| FR-6 | Ship an example `fail2ban` filter and jail configuration in the repository. | M1 | Confirmed |
| FR-6a | The example `fail2ban` filter is anchored directly after the timestamp, i.e. it only matches lines whose label is `CONN`. Defense in depth: today no operational message contains attacker-controlled text, but an unanchored pattern would match `CONN src_ip=…` inside a future message (e.g. one containing a reverse DNS name) and could ban an arbitrary address. | M1 | Confirmed |
| FR-6b | Example `fail2ban` files in `contrib/fail2ban/`: one filter with the parameter `mode` (`file`, default: log file, timestamp removed by fail2ban's date detection; `journal`: journald line `<host> <identifier>[<pid>]: <timestamp> CONN …`), and two disabled jails, `honeyporter` (journald, `backend = systemd`) and `honeyporter-file` (`logpath = /var/log/honeyporter/*.log`). journald entries are selected by `journalmatch = _SYSTEMD_UNIT=honeyporter.service`, never by `SYSLOG_IDENTIFIER` (forgeable by any local user). Jails use `maxretry = 1`, `bantime = 1d` and `banaction = %(banaction_allports)s` (reject); a commented alternative `banaction = %(banaction_allports)s[blocktype=drop]` drops packets silently, and a second one `banaction = %(banaction_allports)s[blocktype=drop, table=f2b-honeyporter, chain_hook=prerouting, chain_priority=-150]` also blocks banned hosts for Docker containers (published ports are DNAT'd in prerouting and bypass the `input` hook; own table, since other jails share `f2b-table`/`f2b-chain` on `input`). For Docker hosts, the README recommends the global setting for all nftables jails instead (`/etc/fail2ban/action.d/nftables.local`, `[Init]` with `chain_hook = prerouting`, `chain_priority = -150`); HoneyPorter does not ship this file, since it changes all jails of the host. Only addresses are matched (`<ADDR>`), never host names. Verified with `fail2ban-regex` (fail2ban 1.1.0, Ubuntu 26.04). | M1 | Confirmed |
| FR-13 | One shared log for connection events and operational messages (FR-17). It goes to stdout by default; optionally a log file can be configured instead. | M1 | Confirmed |
| FR-14 | Log rotation (e.g. `logrotate`) of the log file during operation must neither crash nor impair the service: no lost listeners, no blocked accept loops, no unbounded memory growth. After rotation, new entries go to the new file. | M1 | Confirmed |
| FR-14a | Rotation mechanism: open the log file in append mode (safe with `copytruncate`) and reopen it on `SIGHUP` (for `create` mode with a `postrotate` signal). Ship an example `logrotate` config. A `SIGHUP` handler is always installed; when logging to stdout, `SIGHUP` is ignored instead of terminating the process (default signal action). | M1 | Confirmed |
| FR-16 | Log lines are never dropped. Lines are passed to the log writer through a bounded queue; if the writer cannot keep up, the accept tasks are throttled (backpressure) until the queue has room. Rationale: a connection that is not accepted is no loss, since an attacker will likely retry later; a lost log line means a missed ban. This keeps memory bounded (NFR-2) without violating FR-3. Implemented with `tracing-appender`'s non-blocking writer in non-lossy mode (`lossy(false)`, bounded queue of 10 000 lines): logging callers block while the queue is full. | M1 | Confirmed |
| FR-14b | Example `contrib/logrotate/honeyporter` for `/var/log/honeyporter/*.log`: `daily`, `rotate 14`, `missingok`, `notifempty`, `compress` with `delaycompress` (lines written between rotation and reopen still go to the rotated file), `sharedscripts`; `postrotate` runs `systemctl reload honeyporter.service` only while the service is active, so rotation of a stopped service raises no error. Tested in a Debian 13 VM with logrotate 3.22 under load: no lost lines. | M1 | Confirmed |
| FR-15 | Errors while writing the log (disk full, file removed, permission lost) never terminate the service or stop accepting connections; they are reported on stderr and writing is retried (e.g. reopen on next entry). | M1 | Confirmed |
| FR-15a | While the log file cannot be written, the affected log lines are written to stderr instead, so they are not lost (under systemd they end up in the journal). Only the transitions into and out of this state are reported (`error: cannot write log file …`, `log file … is writable again`), not every failed line. | M1 | Confirmed |
| FR-17 | Logging uses `tracing`. Every event is one line: `<timestamp> <LABEL> [<message>] [<key>=<value> ...]`. The label is the level (`ERROR`, `WARN`, `INFO`, `DEBUG`, `TRACE`), except for connection events: only events with the dedicated connection target are labelled `CONN`. `CONN` events are always logged, independent of the configured level (FR-7g); internally they are emitted at level `ERROR` so that they also survive static or global level limits. The line format is produced by an own formatter, independent of the default format of `tracing-subscriber`. | M1 | Confirmed |
| FR-17a | Control characters (e.g. line breaks) in messages and field values are escaped, so every event is exactly one line. This prevents forged `CONN` lines that could make `fail2ban` ban arbitrary addresses. | M1 | Confirmed |
| FR-18 | Exit codes: `0` success, `1` startup or runtime error (e.g. log file cannot be opened, port cannot be bound), `2` invalid configuration (same code as `clap` uses for invalid arguments). | M1 | Confirmed |

### 3.3 Configuration

| ID | Requirement | Milestone | Status |
|---|---|---|---|
| FR-7 | Configuration via CLI arguments and an optional config file. CLI arguments override values from the file; a CLI port list replaces the file's list completely (no merging of lists). | M1 | Confirmed |
| FR-7a | Config file format: TOML. | M1 | Confirmed |
| FR-7b | Without `--config`, HoneyPorter reads the default config file if it exists; if it does not exist, it runs with CLI arguments only. Default path: `/etc/honeyporter/honeyporter.toml`. | M1 | Confirmed |
| FR-7c | The default config path can be changed at compile time via the environment variable `HONEYPORTER_DEFAULT_CONFIG` (read with `option_env!`). | M1 | Confirmed |
| FR-7d | `--config <path>` reads the given file instead of the default; if that file does not exist or cannot be read, HoneyPorter aborts with an error. | M1 | Confirmed |
| FR-7e | Every setting is available both as CLI argument and as config file key: `--port <PORT>` (repeatable) / `ports` (list), `--continue-on-bind-error` and `--halt-on-bind-error` / `continue_on_bind_error` (FR-11), `--log-file <PATH>` / `log_file` (FR-13), `-v`/`--verbose` and `-q`/`--quiet` / `log_level` (FR-7g). The config file itself is selected with `--config <PATH>` (FR-7d). | M1 | Confirmed |
| FR-7f | Invalid configuration (unknown keys, invalid ports, empty port list) aborts at startup with a clear error message. | M1 | Confirmed |
| FR-7g | Level of operational log messages: default `info`; `-v` → `debug`, `-vv` → `trace`; `-q` → `warn` (warnings and errors), `-qq` → `error` (errors only). Repeating beyond the last level keeps it; `-v` and `-q` together are an error. Config file key `log_level` with `"error"`, `"warn"`, `"info"`, `"debug"`, `"trace"`; `-v`/`-q` override the file value. Connection events are always logged, independent of the level. | M1 | Confirmed |

## 4. Non-functional requirements

| ID | Requirement | Milestone | Status |
|---|---|---|---|
| NFR-1 | Target platform: Linux; primary distribution target Debian (and derivatives). | M1 | Confirmed |
| NFR-2 | Robust against connection floods: bounded memory and tasks, no crash under load. | M1 | Confirmed |
| NFR-2a | Accept errors never stop a listener. Errors of a single pending connection (e.g. reset by the peer before it was accepted, `ECONNABORTED`) are logged at `DEBUG` and the next connection is accepted immediately, since a peer can cause them at will. Other errors (e.g. `EMFILE`, `ENFILE`, `ENOBUFS`) pause accepting on that port for 100 ms; they are logged as `WARN` when they start, as a `WARN` reminder with the number of failed attempts at most once a minute while they last, and as `INFO` when accepting works again. The listen backlog stays at `tokio`'s default of 1024 (overflows only delay connections during floods). Manual load test procedure and results: `docs/load-test.md`. | M1 | Confirmed |
| NFR-3 | Privileged ports (< 1024) are bound without root: the systemd unit grants `AmbientCapabilities=CAP_NET_BIND_SERVICE` to the `DynamicUser` (see OPS-3). When started manually, ports < 1024 need root or the capability on the binary. | M1 | Confirmed |
| NFR-4 | Minimal dependency footprint. Widely used, well-established crates (e.g. `tokio`, `serde`, `toml`, `clap`) may be added without asking; any other new crate needs the maintainer's approval first. | M1 | Confirmed |
| NFR-5 | Concurrency model: async with `tokio`. | M1 | Confirmed |
| NFR-6 | Minimum supported Rust version (MSRV): 1.85, declared via `rust-version` in `Cargo.toml`. | M1 | Confirmed |
| NFR-7 | Code is `cargo fmt`-formatted and clippy-clean; core logic covered by tests (`cargo test`). | M1 | Confirmed (`CONTRIBUTING.md`) |

## 5. Packaging and operations

| ID | Requirement | Milestone | Status |
|---|---|---|---|
| OPS-1 | Ship an example systemd unit that runs HoneyPorter without root (`DynamicUser=yes`, see OPS-3) and with `AmbientCapabilities=CAP_NET_BIND_SERVICE` for privileged ports (see NFR-3). | M1 | Confirmed |
| OPS-1a | Unit details (`contrib/systemd/honeyporter.service`): `Type=exec`, `ExecStart=/usr/bin/honeyporter` without arguments (configuration from the default path), `ExecReload` sends `SIGHUP` (log file reopen), `Restart=on-failure` with `RestartSec=10s` and `RestartPreventExitStatus=2` (no restart loop on an invalid configuration), `UMask=0077` (log file only readable by the service and root), `CapabilityBoundingSet=CAP_NET_BIND_SERVICE` and sandboxing (`ProtectSystem=strict`, `ProtectHome=yes`, `PrivateDevices=yes`, `RestrictAddressFamilies=AF_INET AF_INET6`, `SystemCallFilter=@system-service ~@privileged @resources`, among others); `systemd-analyze security`: 1.4 OK. Tested in a Debian 13 VM (systemd 257). | M1 | Confirmed |
| OPS-2 | Provide everything needed to build a Debian package (`.deb`), preferably via a Cargo plugin. | M1 | Confirmed |
| OPS-2a | Use `cargo-deb` with `[package.metadata.deb]` in `Cargo.toml`; the package installs the binary, the default config (`/etc/honeyporter/honeyporter.toml` as conffile), the systemd unit, and the example `fail2ban` and `logrotate` files. | M1 | Confirmed |
| OPS-2b | The package installs `/etc/honeyporter/honeyporter.toml` as a commented template without active ports. The service is **not** enabled or started on install; the administrator configures ports first and then enables the service. | M1 | Confirmed |
| OPS-2c | The package installs the `fail2ban` filter and jails directly into `/etc/fail2ban/filter.d/` and `/etc/fail2ban/jail.d/` as conffiles, with both jails disabled. The administrator enables a jail in an own `/etc/fail2ban/jail.d/honeyporter.local`, so upgrades never ask about the jail file and the filter always matches the installed log format. | M1 | Confirmed |
| OPS-2d | Package details: `Section: net`, `Suggests: fail2ban, logrotate`, logrotate config as conffile `/etc/logrotate.d/honeyporter`, README, CHANGELOG and both license texts under `/usr/share/doc/honeyporter/`. Upgrades restart the service only if it is running (`try-restart`); `remove` stops it; `purge` also removes the log files (`/var/log/private/honeyporter`, symlink `/var/log/honeyporter`). Tested in a Debian 13 VM: install, upgrade with a locally changed conffile, remove, purge, reinstall. | M1 | Confirmed |
| OPS-3 | The systemd unit uses `DynamicUser=yes`; no dedicated system user is created by the package. A log file must live in a directory managed via `LogsDirectory=honeyporter` (i.e. `/var/log/honeyporter/`). | M1 | Confirmed |
| OPS-4 | Releases are published both as GitHub releases and on crates.io. The first release `0.1.0` is part of M1. | M1 | Confirmed |
| OPS-4a | Only the tagged release commit `v<version>` carries a release version. Between releases, `main` carries the last release version with the build metadata `+dev` (e.g. `0.1.0+dev`), so binaries, man page and Debian packages built from `main` never claim to be a release; Debian sorts `0.1.0+dev-1` after `0.1.0-1` and before `0.1.1-1`, and crates.io rejects publishing it. The release PR ends with a commit that sets the dev version; the tag points to the release commit before it. | M1 | Confirmed |
| OPS-5 | CI (e.g. GitHub Actions running fmt, clippy, tests, `.deb` build). | ? | Open |
| OPS-6 | Man page `honeyporter(1)`: the text is the roff template `docs/man/honeyporter.1.in` with the sections CONFIGURATION FILE, LOG FORMAT, SIGNALS, EXIT STATUS, FILES, EXAMPLES and SEE ALSO; NAME, SYNOPSIS, DESCRIPTION and OPTIONS are rendered with `clap_mangen` (dev-dependency) from the `clap` definition and inserted together with the version. The rendered page is versioned as `docs/man/honeyporter.1`; a test fails if it is out of date (regenerate with `UPDATE_MAN_PAGE=1 cargo test man_page`), so it is never edited by hand. `cargo deb` packages the versioned page and does not run the test: before building a package, run `cargo test` (release checklist #16; enforced by CI once OPS-5 exists). The Debian package installs it as `/usr/share/man/man1/honeyporter.1.gz`. | M1 | Confirmed |

## 6. Out of scope

- Emulating services, sending banners, capturing payloads
- Banning hosts itself (delegated to `fail2ban`)
- Detecting half-open SYN scans (would require raw sockets / packet capture)
- Platforms other than Linux
- syslog output (stdout/journald and log file cover M1)
- Port ranges and IPv6 in M1 (planned for M2+, see FR-8, FR-9)
