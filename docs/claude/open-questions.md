<!-- project-onboarding: as-of=2026-12-01 commit=22c6a01 -->
# Open questions and assumptions

Answered questions are removed; their numbers are not reused.
- Q1 answered: knowledge base is versioned, see `CLAUDE.md` "Knowledge base".
- Q2 answered: `Cargo.lock` is versioned, see `CLAUDE.md` "Don'ts and pitfalls".
- Q3 answered: maintainer branches `M<milestone>/#<issue>_<topic>`, external contributors `feature/<name>`, see `docs/claude/patterns.md` "Git conventions".
- Q4 answered: `#<issue>` commit prefix is mandatory on issue-related branches, see `docs/claude/patterns.md` "Git conventions".
- Q5 answered: CLI arguments + optional config file, CLI overrides file, see `docs/requirements.md` FR-7.
- Q6 answered: `key=value` log line format, see `docs/requirements.md` FR-5.
- Q7 answered: async with `tokio`, see `docs/requirements.md` NFR-5. Dependency policy: see NFR-4 there.
- Q8 answered: MSRV 1.85 via `rust-version` in `Cargo.toml`, see `docs/requirements.md` NFR-6.
- Q9 answered: systemd unit with `DynamicUser=yes` + `AmbientCapabilities=CAP_NET_BIND_SERVICE`, Debian package via `cargo-deb`, releases on GitHub and crates.io, see `docs/requirements.md` section 5.
- Q11 answered: every PR adds a changelog entry (exception: very small changes); categories `Added`/`Changed`/`Fixed`/`Removed`, see `docs/claude/patterns.md` "Changelog".

### Q10: Is CI (e.g. GitHub Actions) planned?
- Context: no `.github/` directory; fmt/clippy/test are only requested in `CONTRIBUTING.md`.
- Status: deliberately left open for now by the maintainer; tracked as OPS-5 in `docs/requirements.md`. Do not add CI workflows without asking.
- Impact: whether Claude should add/maintain workflows; which checks are enforced (e.g. `clippy -D warnings`).

### Q12: How and where are the changelog rules documented for external contributors?
- Context: the rules (entry per PR, categories `Added`/`Changed`/`Fixed`/`Removed`) exist only in the Claude knowledge base (`docs/claude/patterns.md` "Changelog"). `CONTRIBUTING.md` does not mention the changelog; `CHANGELOG.md` only references Keep a Changelog.
- Status: deferred by the maintainer, to be documented later.
- Options: section in `CONTRIBUTING.md`, note at the top of `CHANGELOG.md`, or both.
- Impact: external PRs may miss changelog entries or use other categories.
