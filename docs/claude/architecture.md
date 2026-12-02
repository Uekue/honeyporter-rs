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

Shutdown (`SIGINT`/`SIGTERM`): stop and await all listener tasks (listeners closed, last lines queued) → return from `main` → `WorkerGuard` drop writes the queue (at most about 1 s) → exit code 0 (`docs/requirements.md` FR-10a).

Only completed handshakes are logged (userspace `accept`), not half-open SYN scans, which would need raw sockets/packet capture (`docs/requirements.md` FR-12). A completed connection that the client resets before `accept` is still logged: Linux returns it from `accept` with the peer address. Therefore always take the peer address from `accept`, never from `getpeername` (fails with `ENOTCONN` for such sockets). Details: `docs/load-test.md`.

## External interfaces
| Type | Direction | Config key | Location |
|---|---|---|---|
| TCP listeners (configurable port set) | in | `--port` / `ports` (`docs/requirements.md` FR-1, FR-7e) | `src/listener.rs` |
| Log output for `fail2ban` | out | stdout (default) or `--log-file` / `log_file`, logrotate-safe; `key=value` format (`docs/requirements.md` FR-4, FR-5, FR-13, FR-14) | `src/logging.rs`, `src/log_file.rs` |
| Signals | in | `SIGHUP` reopens the log file; `SIGINT`/`SIGTERM` stop gracefully (FR-10a, FR-14a) | `src/signals.rs` |

## Deployment topology
- Planned for M1: Linux service under systemd, distributed as Debian package built with `cargo-deb` (proposed), see `docs/requirements.md` section 5. Nothing exists yet; no CI (see Q10).
- Distribution: GitHub releases and crates.io (`docs/requirements.md` OPS-4); source on GitHub `Uekue/honeyporter-rs` (`Cargo.toml` `repository`).

## Configuration
- CLI arguments plus an optional TOML config file; CLI overrides file values. Default path `/etc/honeyporter/honeyporter.toml`, changeable at compile time via env var (`docs/requirements.md` FR-7–FR-7f).
- Concurrency: async with `tokio` (`docs/requirements.md` NFR-5).
