<!-- project-onboarding: as-of=2026-12-01 commit=22c6a01 -->
# Open questions and assumptions

Answered questions are removed; their numbers are not reused (Q1 answered: knowledge base is versioned, see `CLAUDE.md` "Knowledge base").

### Q2: Should `Cargo.lock` be committed?
- Context: `Cargo.lock` is untracked (working tree), not ignored by `.gitignore`. For binary crates Cargo recommends committing it.
- Assumption: it will be committed as part of issue #1.
- Impact: reproducible builds; whether Claude may include it in commits.

### Q3: Which branch naming scheme is authoritative?
- Context: `CONTRIBUTING.md` §2 says `feature/your-feature-name`; the actual branch is `M1/#1_project_setup`.
- Assumption: `M<milestone>/#<issue>_<topic>` for the maintainer, `feature/...` for external contributors.
- Impact: branch names Claude proposes; possibly a CONTRIBUTING update.

### Q4: Is the `#<issue>` prefix in commit messages mandatory?
- Context: all commits since `e852151` use it; the example in `CONTRIBUTING.md` ("Commit Guidelines") does not.
- Assumption: mandatory for work on issues.
- Impact: commit message format.

### Q5: How should the port set (and other settings) be configured?
- Context: `README.md` promises "a configurable set of Ports"; its `## Configuration` section is empty.
- Options: CLI arguments (e.g. `clap`), config file (TOML/YAML), environment variables, a combination; port ranges?
- Impact: first dependencies, README content, architecture.

### Q6: What exactly is logged, in which format and where?
- Context: logs are the interface to `fail2ban` (`README.md`).
- Sub-questions: destination (stdout/stderr for journald, syslog, file); line format and timestamp; fields (source IP/port, local port, IPv4/IPv6); log crate (`log`/`env_logger`, `tracing`, plain `println!`); only completed handshakes (`accept`) or also half-open SYN scans (raw sockets)?
- Assumption: only completed handshakes, one line per connection.
- Impact: core functionality, `fail2ban` filter compatibility, privileges.

### Q7: Which concurrency model and dependency policy?
- Context: `[dependencies]` is empty.
- Options: blocking `std::net` with one thread per port, or async runtime (`tokio`); preference for minimal dependencies?
- Impact: code structure, testability, binary size.

### Q8: Is there a minimum supported Rust version (MSRV) or a pinned toolchain?
- Context: edition 2024 implies Rust ≥ 1.85; no `rust-version` in `Cargo.toml`, no `rust-toolchain.toml`.
- Impact: which language/std features Claude may use.

### Q9: Target platforms and deployment?
- Context: no Dockerfile, systemd unit or packaging. `fail2ban` implies Linux.
- Sub-questions: Linux only? Run as systemd service / container? Privileged ports (< 1024) via root, `CAP_NET_BIND_SERVICE`, or port redirection? IPv6 support? Privilege dropping after bind?
- Impact: defaults, docs, security design.

### Q10: Is CI (e.g. GitHub Actions) planned?
- Context: no `.github/` directory; fmt/clippy/test are only requested in `CONTRIBUTING.md`.
- Impact: whether Claude should add/maintain workflows; which checks are enforced (e.g. `clippy -D warnings`).

### Q11: Must every PR add a `CHANGELOG.md` entry?
- Context: `CHANGELOG.md` uses Keep a Changelog with an `[unreleased]` section; rule not documented.
- Assumption: yes, for user-visible changes.
- Impact: Claude's PR checklist.
