<p align="center"><img src="docs/images/logo.png" alt="honeyporter logo" width="200"></p>

# HoneyPorter

HoneyPorter is a simple TCP honeypot written in Rust. It listens on a configurable set of ports where no real service runs, accepts every incoming TCP connection, closes it immediately and logs it. Its intended use is to block hostile systems with [`fail2ban`](https://github.com/fail2ban/fail2ban): anyone who connects to one of these ports has no legitimate reason to do so.

## How it works

```
attacker ──TCP handshake──▶ HoneyPorter (port N) ──log line──▶ fail2ban ──▶ firewall ban
                               └── close immediately
```

1. HoneyPorter listens on every configured port.
2. When a TCP handshake completes, it records source and destination address.
3. It closes the connection immediately. No data is sent or read.
4. It writes one log line per connection.
5. `fail2ban` reads the log and bans the source address.

HoneyPorter does not ban anyone itself. Banning is left to `fail2ban`.

## Quick start

On Debian, with the [Debian package](#debian-package) and `fail2ban` installed:

1. Choose ports where no real service runs on this host and set them in `/etc/honeyporter/honeyporter.toml`:
   ```toml
   ports = [23, 2323, 3389]
   ```
2. Start the service:
   ```bash
   sudo systemctl enable --now honeyporter
   ```
3. Enable the fail2ban jail in `/etc/fail2ban/jail.d/honeyporter.local`, excluding your own networks, and reload fail2ban:
   ```ini
   [honeyporter]
   enabled  = true
   ignoreip = 127.0.0.1/8 ::1 192.168.1.0/24
   ```
   ```bash
   sudo systemctl reload fail2ban
   ```
4. Check: `journalctl -u honeyporter` shows one `CONN` line per connection, `sudo fail2ban-client status honeyporter` lists the banned hosts.

## Features

- Listens on any number of TCP ports (IPv4, all local addresses)
- One stable, `fail2ban`-friendly log line per connection, labelled `CONN` and always logged
- One shared log for connections and operational messages, to stdout (e.g. for journald) or to a log file
- Log file works with `logrotate` (append mode, reopen on `SIGHUP`)
- Log lines are never dropped: under heavy load, HoneyPorter accepts new connections more slowly instead of losing log entries
- Configuration via command-line arguments and an optional TOML file
- Runs as an unprivileged systemd service, also on ports below 1024
- Debian package, example `fail2ban`, `logrotate` and systemd configuration

## Installation

### Debian package

Download the `.deb` from the [GitHub releases](https://github.com/Uekue/honeyporter-rs/releases) and install it:

```bash
sudo apt install ./honeyporter_<version>_amd64.deb
```

The package installs:

| Path | Content |
|---|---|
| `/usr/bin/honeyporter` | the binary |
| `/usr/share/man/man1/honeyporter.1.gz` | man page: `man honeyporter` |
| `/usr/lib/systemd/system/honeyporter.service` | systemd unit, see [Running as a systemd service](#running-as-a-systemd-service) |
| `/etc/honeyporter/honeyporter.toml` | commented configuration template without active ports |
| `/etc/fail2ban/filter.d/honeyporter.conf`, `/etc/fail2ban/jail.d/honeyporter.conf` | fail2ban filter and jails (both disabled), see [fail2ban integration](#fail2ban-integration) |
| `/etc/logrotate.d/honeyporter` | logrotate configuration, see [Log file and log rotation](#log-file-and-log-rotation) |

The service is **not** enabled or started on install, because HoneyPorter needs at least one port. Configure your ports in `/etc/honeyporter/honeyporter.toml` first (see [Configuration](#configuration)), then enable and start it:

```bash
sudo systemctl enable --now honeyporter
```

- The files in `/etc` are configuration files of the package: upgrades keep your changes. If the packaged version changed as well, `apt` asks which one to keep.
- An upgrade restarts the service if it is running; a stopped service stays stopped.
- `sudo apt purge honeyporter` also removes the configuration and the log files in `/var/log/honeyporter/`. Remove your own `/etc/fail2ban/jail.d/honeyporter.local` (see [fail2ban integration](#fail2ban-integration)) yourself.

### From crates.io

```bash
cargo install --locked honeyporter
```

`--locked` builds with the dependency versions HoneyPorter was tested with (`Cargo.lock`). Requires Rust 1.85 or newer. Only the binary is installed; the systemd unit and the fail2ban files are in the repository under `contrib/`.

### From source

Requires Rust 1.85 or newer.

```bash
git clone https://github.com/Uekue/honeyporter-rs.git
cd honeyporter-rs
cargo build --release
```

The `main` branch carries the version of the last release with the suffix `+dev` (e.g. `0.1.0+dev`), so a build from `main` never claims to be a release. To build a release, check out its tag first, e.g. `git checkout v0.1.0`.

To build the Debian package yourself (configuration in `[package.metadata.deb]` in `Cargo.toml`):

```bash
cargo install cargo-deb
cargo deb
```

The package is written to `target/debian/honeyporter_<version>-1_amd64.deb`.

## Configuration

HoneyPorter is configured with command-line arguments, a TOML configuration file, or both. Command-line arguments take precedence over values from the file. A port list given with `--port` replaces the `ports` list from the file completely.

### Command-line arguments

The man page `honeyporter(1)` (`man honeyporter` with the Debian package, otherwise `man -l docs/man/honeyporter.1`) summarizes options, configuration file, log format, signals and exit codes.

| Option | Description | Default |
|---|---|---|
| `--port <PORT>` | Port to listen on. Can be given multiple times. | – (at least one port is required) |
| `--continue-on-bind-error` | Skip ports that cannot be bound instead of exiting (see below). | off |
| `--halt-on-bind-error` | Exit if a port cannot be bound. Overrides `continue_on_bind_error = true` from the configuration file. | on |
| `--log-file <PATH>` | Write the log to this file instead of stdout. | stdout |
| `--config <PATH>` | Read this configuration file instead of the default one. | `/etc/honeyporter/honeyporter.toml` |
| `-v`, `--verbose` | Show more log messages: `-v` debug, `-vv` trace. | info |
| `-q`, `--quiet` | Show fewer log messages: `-q` warnings and errors, `-qq` errors only. | info |

Connection events are always logged, independent of `-v`/`-q`.

Example:

```bash
honeyporter --port 23 --port 2323 --port 3389
```

### Configuration file

```toml
# Ports to listen on
ports = [23, 2323, 3389]

# Skip ports that cannot be bound instead of exiting (default: false)
continue_on_bind_error = false

# Optional: write the log to a file instead of stdout
# log_file = "/var/log/honeyporter/honeyporter.log"

# Level of log messages: "error", "warn", "info" (default), "debug" or "trace".
# Connection events are always logged. -v/-q on the command line override this value.
# log_level = "info"
```

How the configuration file is found:

- **Without `--config`**, HoneyPorter reads `/etc/honeyporter/honeyporter.toml` if it exists. If it does not exist, only the command-line arguments are used.
- **With `--config <PATH>`**, HoneyPorter reads the given file. If it does not exist or cannot be read, HoneyPorter exits with an error.
- Relative paths (e.g. `log_file`) are resolved against the working directory of HoneyPorter, not against the location of the configuration file. Under systemd the working directory is `/`, so use absolute paths.
- Unknown keys, invalid values (e.g. a misspelled `log_level`), invalid ports or an empty port list are errors: HoneyPorter exits with code `2`. For errors in the file, the message names the file and the position of the problem.

The default path can be changed at build time with the environment variable `HONEYPORTER_DEFAULT_CONFIG`:

```bash
HONEYPORTER_DEFAULT_CONFIG=/usr/local/etc/honeyporter.toml cargo build --release
```

### Bind errors

If a port cannot be bound at startup (already in use, missing permission), HoneyPorter by default exits with an error message and a non-zero exit code. This way, configuration mistakes are noticed immediately.

With `--continue-on-bind-error` (or `continue_on_bind_error = true`), the port is skipped with a warning and HoneyPorter continues with the remaining ports. If no port can be bound at all, it still exits with an error.

If the configuration file sets `continue_on_bind_error = true`, `--halt-on-bind-error` restores the default behavior for a single run. The two options cannot be combined.

## Log format

HoneyPorter writes one shared log for connections and operational messages. Every entry is exactly one line:

```
<timestamp> <LABEL> [<message>] [<key>=<value> ...]
```

```
2026-12-01T10:14:59Z INFO listening on 0.0.0.0:23
2026-12-01T10:15:00Z WARN skipping port 2323: cannot listen on 0.0.0.0:2323: Address already in use (os error 98)
2026-12-01T10:15:03Z CONN src_ip=192.168.1.50 src_port=51234 dst_ip=192.168.1.10 dst_port=23
```

The timestamp is RFC 3339 in UTC with second precision. The label is either a log level (`ERROR`, `WARN`, `INFO`, `DEBUG`, `TRACE`) or `CONN`.

### Connection events

Every accepted connection produces one line with the label `CONN`:

| Field | Meaning |
|---|---|
| `src_ip`, `src_port` | Address and port of the connecting host |
| `dst_ip`, `dst_port` | Local address and port the connection was accepted on |

- `CONN` lines are always logged, independent of `-v`/`-q` or `log_level`.
- Only connection events are labelled `CONN`. Operational messages never are, even if they contain an IP address.
- Line breaks and other control characters in messages are escaped, so a single entry can never span several lines.

The `CONN` line format is a stable interface for `fail2ban` filters. Future versions will only append new fields at the end of the line; existing fields will not be renamed, reordered or removed.

### Startup errors

Errors that occur before the log is set up (invalid configuration, log file cannot be opened) are printed to stderr. HoneyPorter then exits with code `2` (invalid configuration) or `1` (other startup errors).

### Stopping

On `SIGINT` (Ctrl+C) or `SIGTERM` (`systemctl stop`), HoneyPorter logs `received SIGTERM, shutting down`, stops accepting connections, writes all pending log lines and exits with code `0`. If all listeners stop unexpectedly while running, HoneyPorter exits with code `1`.

### Log file and log rotation

With `--log-file`, HoneyPorter appends to the given file. It works with both `logrotate` modes:

- `copytruncate`: works without further configuration.
- `create` (default): send `SIGHUP` after rotation, and HoneyPorter reopens the log file. The systemd unit maps `systemctl reload honeyporter` to `SIGHUP`.

[`contrib/logrotate/honeyporter`](contrib/logrotate/honeyporter) rotates `/var/log/honeyporter/*.log` daily in `create` mode and keeps 14 compressed files. The Debian package installs it to `/etc/logrotate.d/honeyporter`; to install it manually:

```bash
sudo install -m 644 contrib/logrotate/honeyporter /etc/logrotate.d/honeyporter
```

```
/var/log/honeyporter/*.log {
    daily
    rotate 14
    missingok
    notifempty
    compress
    delaycompress
    sharedscripts
    postrotate
        if systemctl is-active --quiet honeyporter.service; then
            systemctl reload honeyporter.service
        fi
    endscript
}
```

- After rotation, `systemctl reload` makes HoneyPorter reopen the log file. Lines written in between still go to the rotated file, which is therefore compressed only one rotation later (`delaycompress`). No line is lost.
- The reload is skipped while the service is stopped; at the next start, HoneyPorter opens the new file anyway. Errors of a reload while the service runs are reported by `logrotate`.
- Only needed for a log file: when HoneyPorter logs to the journal (default), journald handles rotation.

If the log file cannot be written (e.g. disk full, directory removed), HoneyPorter keeps accepting connections. It reports the problem once on stderr, writes the affected log lines to stderr instead and tries the file again with every new line; once that works, it reports that the file is writable again.

If the log file is moved or deleted by other means than the `logrotate` setups above, send `SIGHUP` (`systemctl reload honeyporter`) afterwards. Until then, HoneyPorter keeps writing to the old, no longer visible file, and fail2ban does not see those lines.

When logging to stdout, `SIGHUP` is ignored.

## Running as a systemd service

The unit [`contrib/systemd/honeyporter.service`](contrib/systemd/honeyporter.service) runs HoneyPorter without root privileges. The Debian package installs it; to install it manually:

```bash
sudo install -m 644 contrib/systemd/honeyporter.service /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable --now honeyporter
```

The unit expects the binary at `/usr/bin/honeyporter`. If it is installed elsewhere (e.g. with `cargo install`), override `ExecStart` with `sudo systemctl edit honeyporter`:

```ini
[Service]
ExecStart=
ExecStart=/usr/local/bin/honeyporter
```

What the unit does:

- `DynamicUser=yes`: systemd creates a temporary unprivileged user for the service.
- `AmbientCapabilities=CAP_NET_BIND_SERVICE`: allows binding ports below 1024; no other capability is available.
- Logs go to the journal by default. For a log file, set `log_file = "/var/log/honeyporter/honeyporter.log"`: `LogsDirectory=honeyporter` provides this directory, and only the service and root can read or write the file.
- `systemctl reload honeyporter` sends `SIGHUP`, which reopens the log file (see [Log file and log rotation](#log-file-and-log-rotation)).
- On failure, e.g. when a port is in use, systemd restarts HoneyPorter after 10 seconds. An invalid configuration (exit code `2`) is not restarted; fix it and start the service again.
- Sandboxing: read-only file system except the log directory, no access to home directories, devices or kernel settings, only IPv4/IPv6 sockets, system call filter. `systemd-analyze security honeyporter` rates the unit `1.4 OK`.

When you run HoneyPorter manually and want to use ports below 1024, either run it as root or grant the capability to the binary:

```bash
sudo setcap cap_net_bind_service=+ep /usr/bin/honeyporter
```

## fail2ban integration

[`contrib/fail2ban/`](contrib/fail2ban/) contains a filter and a jail configuration with two jails, tested with fail2ban 1.1. The Debian package installs them to `/etc/fail2ban/filter.d/` and `/etc/fail2ban/jail.d/` with both jails disabled; otherwise copy them there. Enable the jail that matches your log setup:

| Jail | HoneyPorter logs to | fail2ban reads |
|---|---|---|
| `honeyporter` | stdout (default, systemd service) | journald entries of `honeyporter.service` |
| `honeyporter-file` | log file (`--log-file`) | `/var/log/honeyporter/*.log` |

```ini
# /etc/fail2ban/jail.d/honeyporter.local
[honeyporter]
enabled = true
```

```bash
sudo systemctl reload fail2ban
```

Settings in `honeyporter.local` override `honeyporter.conf`, and package upgrades never touch them. Don't edit `honeyporter.conf` itself: with your changes there, every upgrade that changes the file asks which version to keep. If fail2ban finds `honeyporter.local` but no filter (e.g. after `apt purge honeyporter`), it logs an error and skips the jail.

The jail in `/etc/fail2ban/jail.d/honeyporter.conf` (excerpt):

```ini
[honeyporter]
enabled   = false
filter    = honeyporter[mode=journal]
backend   = systemd
maxretry  = 1
bantime   = 1d
banaction = %(banaction_allports)s
```

- `maxretry = 1` bans a host on its first connection: there is no legitimate reason to connect to a honeypot port. `banaction_allports` blocks the host on all ports, not only on the honeypot port. Which packets are blocked exactly (e.g. only TCP or all protocols, reject or drop) depends on your fail2ban ban action and its parameters; check it against your firewall setup.
- Make sure the honeypot ports are not used by real services, and exclude your own addresses (monitoring, port scans) with `ignoreip`.
- Banned hosts are rejected by default. To drop their packets silently instead, set the commented line `banaction = %(banaction_allports)s[blocktype=drop]` of the jail in `honeyporter.local` (nftables; with iptables actions use `blocktype=DROP`).
- On a host running Docker, banned hosts can still reach the containers unless you change the ban action, see [Docker](#docker).
- The filter parameter `mode` must match the jail's backend: `mode=journal` with `backend = systemd`, `mode=file` (default) for the log file.

The filter only matches lines whose label is `CONN`, anchored directly after the timestamp; an operational message that contains `CONN src_ip=...` never leads to a ban:

```ini
failregex-file    = ^\s?CONN src_ip=<ADDR> src_port=\d+ dst_ip=\S+ dst_port=\d+(?: |$)
failregex-journal = ^\S+ [^\s\[]+(?:\[\d+\])?: \d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}Z CONN src_ip=<ADDR> src_port=\d+ dst_ip=\S+ dst_port=\d+(?: |$)
```

> **Warning: only trust log lines written by HoneyPorter itself.** Whoever can write a `CONN` line can get any address banned, including your own.
>
> - journald: the filter selects entries by `_SYSTEMD_UNIT=honeyporter.service`, a field set by journald that other processes cannot forge. Never match on `SYSLOG_IDENTIFIER=honeyporter` instead: any local user can write journal entries with that identifier (`logger -t honeyporter ...`).
> - Log file: the file and its directory must only be writable by HoneyPorter. The systemd unit ensures this (`DynamicUser=yes` with `LogsDirectory=honeyporter`).

### Docker

Packets to ports published by Docker containers are forwarded (DNAT in `prerouting`) and never pass the `input` hook that fail2ban's nftables actions use by default: banned hosts can still reach the containers. To block them for the host and all containers, let all nftables jails filter in `prerouting` before Docker's DNAT (priority -100) with `/etc/fail2ban/action.d/nftables.local`:

```ini
[Init]
chain_hook     = prerouting
chain_priority = -150
```

Then restart fail2ban with `systemctl restart fail2ban`: a reload cannot change the hook of the existing chain.

- This changes all nftables jails of the host, which is usually wanted: a host banned by any jail cannot reach the containers either, and jails for services running in containers only work this way. If the host routes traffic for other machines, banned hosts are blocked for that traffic, too.
- Banned hosts are rejected by default. Linux 7.2 accepts `reject` in a `prerouting` chain; check that your kernel does, too:
  ```bash
  sudo nft add table inet f2b-check && sudo nft add chain inet f2b-check c '{ type filter hook prerouting priority -150; }' && sudo nft add rule inet f2b-check c reject; echo $?; sudo nft delete table inet f2b-check
  ```
  If adding the rule fails (non-zero exit code), add `blocktype = drop` to the `[Init]` section.
- To change only the HoneyPorter jail instead, set the commented line `banaction = %(banaction_allports)s[blocktype=drop, table=f2b-honeyporter, chain_hook=prerouting, chain_priority=-150]` of the jail in `honeyporter.local`. It uses its own table, because the other jails share the default chain on the `input` hook.

## Limitations

- Only completed TCP handshakes are detected. Half-open SYN scans are not logged.
- No services are emulated: no banners, no payload is read.
- IPv4 only, listening on all local addresses. IPv6, configurable bind addresses and port ranges are planned for a later milestone.
- Linux only.

## Contributing

Contributions are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md) and the [Code of Conduct](CODE_OF_CONDUCT.md).

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.

The licenses of the crates HoneyPorter is built from are listed in [THIRD-PARTY-LICENSES.md](THIRD-PARTY-LICENSES.md); the Debian package installs this file to `/usr/share/doc/honeyporter/`.

### Contribution

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
