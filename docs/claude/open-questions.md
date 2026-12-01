<!-- project-onboarding: as-of=2026-12-01 commit=22c6a01 -->
# Open questions and assumptions

Answered questions are removed; their numbers are not reused.
- Q1 answered: knowledge base is versioned, see `CLAUDE.md` "Knowledge base".
- Q2 answered: `Cargo.lock` is versioned, see `CLAUDE.md` "Don'ts and pitfalls".
- Q3 answered: maintainer branches `M<milestone>/#<issue>_<topic>`, external contributors `feature/<name>`, see `docs/claude/patterns.md` "Git conventions".
- Q4 answered: `#<issue>` commit prefix is mandatory on issue-related branches, see `docs/claude/patterns.md` "Git conventions".
- Q5 answered: CLI arguments + optional config file, CLI overrides file, see `docs/requirements.md` FR-7.
- Q7 answered: async with `tokio`, see `docs/requirements.md` NFR-5. Dependency policy is tracked as NFR-4 there.
- Q6 answered: `key=value` log line format, see `docs/requirements.md` FR-5.
- Q8 answered: MSRV 1.85 via `rust-version` in `Cargo.toml`, see `docs/requirements.md` NFR-6.

### Q9: Release channel?
- Decided: systemd unit with `DynamicUser=yes` and `AmbientCapabilities=CAP_NET_BIND_SERVICE`, Debian packaging via `cargo-deb` (`docs/requirements.md` NFR-3, OPS-1–OPS-3).
- Open: release channel – GitHub releases, crates.io (`docs/requirements.md` OPS-4).
- Impact: release process, packaging metadata.

### Q10: Is CI (e.g. GitHub Actions) planned?
- Context: no `.github/` directory; fmt/clippy/test are only requested in `CONTRIBUTING.md`.
- Impact: whether Claude should add/maintain workflows; which checks are enforced (e.g. `clippy -D warnings`).

### Q11: Must every PR add a `CHANGELOG.md` entry?
- Context: `CHANGELOG.md` uses Keep a Changelog with an `[unreleased]` section; rule not documented.
- Assumption: yes, for user-visible changes.
- Impact: Claude's PR checklist.
