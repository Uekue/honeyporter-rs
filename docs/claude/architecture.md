<!-- project-onboarding: as-of=2026-12-01 commit=22c6a01 -->
# Architecture

Status: **nothing is implemented yet.** This file describes the *intended* design. Requirements and decisions are tracked in `docs/requirements.md`; update this file as soon as real code exists.

## Components
| Component | Purpose | Entry point | Runtime |
|---|---|---|---|
| `honeyporter` binary | Listen on configured TCP ports, accept, log, close | `src/main.rs` `main()` (template only) | Native Linux process, systemd service with `DynamicUser=yes`, Debian package (`docs/requirements.md` NFR-1, OPS-1–OPS-3) |

## Data flows
Intended flow (source: `README.md`):

```
attacker host ──TCP SYN/ACK handshake──▶ honeyporter listener (port N)
                                            │ accept()
                                            ├─▶ log line (peer IP, port, …)  ──▶ log sink ──▶ fail2ban filter/jail ──▶ firewall ban
                                            └─▶ close connection immediately
```

1. Listen on each configured port.
2. On a completed TCP handshake (`accept`), take peer address and local port.
3. Emit one log entry per connection.
4. Close the socket immediately (no data exchanged).
5. `fail2ban` (external, not part of this repo) parses the log and bans the source.

Log lines travel from the accept tasks to a single log writer through a bounded queue. When the queue is full, accept tasks wait (backpressure); log lines are never dropped (`docs/requirements.md` FR-16).

Only completed handshakes are logged (userspace `accept`), not half-open SYN scans, which would need raw sockets/packet capture (`docs/requirements.md` FR-12).

## External interfaces
| Type | Direction | Config key | Location |
|---|---|---|---|
| TCP listeners (configurable port set) | in | CLI argument / config file key, names not defined yet | not implemented |
| Log output for `fail2ban` | out | stdout (default) or log file, logrotate-safe; `key=value` format (`docs/requirements.md` FR-4, FR-5, FR-13, FR-14) | not implemented |

## Deployment topology
- Planned for M1: Linux service under systemd, distributed as Debian package built with `cargo-deb` (proposed), see `docs/requirements.md` section 5. Nothing exists yet; no CI (see Q10).
- Distribution: GitHub releases and crates.io (`docs/requirements.md` OPS-4); source on GitHub `Uekue/honeyporter-rs` (`Cargo.toml` `repository`).

## Configuration
- CLI arguments plus an optional TOML config file; CLI overrides file values. Default path `/etc/honeyporter/honeyporter.toml`, changeable at compile time via env var (`docs/requirements.md` FR-7–FR-7f).
- Concurrency: async with `tokio` (`docs/requirements.md` NFR-5).
