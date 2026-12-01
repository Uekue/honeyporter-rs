<!-- project-onboarding: as-of=2026-12-01 commit=22c6a01 -->
# Patterns and conventions

No code patterns exist yet (`src/main.rs` is the cargo template). This file records the process conventions that do exist and must be extended with real code patterns (error handling, logging, config access, concurrency model) once they are established. Agreed design decisions (config, logging format, `tokio`) are in `docs/requirements.md`; code-level patterns are still for the user to decide.

## Code style
- Rule: default `rustfmt` formatting, clippy-clean code, Rustdoc `///` on public APIs.
- Reference: `CONTRIBUTING.md` §3 "Make Your Changes".
- No `rustfmt.toml`/`clippy.toml` exists, so default settings apply.

## Changelog
- Rule: maintain `CHANGELOG.md` in Keep a Changelog 1.0.0 format; new entries go under `## [unreleased]`.
- Categories: only `### Added`, `### Changed`, `### Fixed`, `### Removed` (decided by user; `Deprecated` and `Security` from Keep a Changelog are not used). Not yet documented for external contributors (see Q12).
- Every PR adds an entry; only very small changes may skip it, as an exception (decided by user).
- Reference: `CHANGELOG.md` (entry `- Basic project setup`).

## How to …

### How to make a change (contribution workflow)
Derived from `CONTRIBUTING.md` and branch/commit history of issue #1 (`e852151`..`22c6a01`).
1. Work on a branch per issue. Maintainer: `M<milestone>/#<issue>_<topic>` (e.g. `M1/#1_project_setup`); external contributors: `feature/<name>` per `CONTRIBUTING.md`.
2. Commit in small, single-topic steps, message `#<issue> <Imperative summary>` (prefix mandatory on issue branches).
3. Run `cargo fmt`, `cargo clippy`, `cargo test`.
4. Add a `CHANGELOG.md` entry under `[unreleased]` (`Added`/`Changed`/`Fixed`/`Removed`); skip only for very small changes.
5. Open a PR against `main`, referencing the issue number.

## Testing
- No tests exist. `CONTRIBUTING.md` requires adding/updating tests "if necessary" and running `cargo test`.
- Assumption for a start: unit tests in `#[cfg(test)] mod tests` inside the module; network tests bind to `127.0.0.1:0` and read the assigned port, never fixed ports.

## Git conventions
- Commit messages: imperative, capitalized summary, no trailing period. On an issue-related branch the `#<issue> ` prefix is mandatory (decided by user). Examples:
  - `#1 Add default main function` (`22c6a01`)
  - `#1 Add .idea directory to .gitignore` (`e852151`)
  - Without issue context (example from `CONTRIBUTING.md`): `Add support for HTTP-Banner`
- Co-author trailer for commits created with Claude: `Co-Authored-By: Claude Code <noreply@anthropic.com>`, without any model name or version (decided by user, 2026-12-01).
- Branches (decided by user):
  - Maintainer: `M<milestone>/#<issue>_<snake_case_topic>`, e.g. `M1/#1_project_setup`.
  - External contributors (forks): `feature/<name>` as documented in `CONTRIBUTING.md` §2.
  - Claude works for the maintainer, so use the maintainer scheme.
- Default branch: `main` (`origin/main`).
