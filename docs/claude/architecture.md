<!-- project-onboarding: as-of=2026-12-01 commit=22c6a01 -->
# Architecture

Status: **nothing is implemented yet.** This file describes the *intended* design as stated in `README.md` and `Cargo.toml`. Update it as soon as real code exists.

## Components
| Component | Purpose | Entry point | Runtime |
|---|---|---|---|
| `honeyporter` binary | Listen on configured TCP ports, accept, log, close | `src/main.rs` `main()` (template only) | Native process, Linux assumed (see Q9) |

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

Assumption: "log full TCP handshakes" (`Cargo.toml` `description`) means only completed handshakes are logged (userspace `accept`), not half-open SYN scans, which would need raw sockets/packet capture (see Q6).

## External interfaces
| Type | Direction | Config key | Location |
|---|---|---|---|
| TCP listeners (configurable port set) | in | not defined yet (see Q5) | not implemented |
| Log output for `fail2ban` | out | not defined yet (see Q6) | not implemented |

## Deployment topology
- Not defined. No Dockerfile, systemd unit, packaging or CI exists (see Q9, Q10).
- Distribution channel: GitHub repository `Uekue/honeyporter-rs` (`Cargo.toml` `repository`). `Cargo.toml` has `keywords`/`categories` set, suggesting a crates.io release is intended *(assumption)*.

## Configuration
- Mechanism not defined. `README.md` has an empty `## Configuration` section (uncommitted working-tree change at the time of analysis) (see Q5).
