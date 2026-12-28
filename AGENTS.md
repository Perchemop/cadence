# AGENTS.md

Guidance for AI coding agents and contributors working on **Cadence**, a
clean-room, offline construction scheduling application in Rust (egui/eframe).

Read first: `README.md`, `CONTRIBUTING.md`, `ROADMAP.md`, `CHANGELOG.md`,
`docs/architecture.md`, `docs/decisions.md`, `docs/clean-room.md`.

## Rules

- **Clean-room.** Never consult or copy proprietary source, decompiled
  material, UI trade dress, icons, fonts, string tables or internal
  algorithms from commercial scheduling products. Public documentation,
  public standards and original work only (see `docs/clean-room.md`).
- **Offline.** No telemetry, no account, no network call in scheduling,
  persistence, reporting or interchange paths. Network features are opt-in
  and user-gated.
- **Verification is CI.** The maintainer's machine is resource-constrained,
  so maintainer-side verification runs in GitHub Actions: push a branch,
  open a pull request, and treat green CI (fmt, clippy with warnings denied,
  full tests on Linux, Windows and macOS, security and lockfile checks) as
  the signal. Contributors with capable machines should run
  `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`
  and `cargo test --workspace` locally before opening a pull request.
- **`main` is protected.** Changes land by merging a green pull request,
  never by direct push and never by weakening branch protection.
- **Every mutation goes through the command layer** (`crates/commands`) so
  undo/redo stays complete. No panics in non-test code; return rich
  `Result` types. Derived schedule data is never persisted.
- **Tests with changes.** Behaviour changes need tests; scheduling changes
  need property or known-schedule coverage where the convention is pinned
  (see `docs/decisions.md` D6, D7, D10, D15, D29).
- **Accessibility is acceptance criteria.** UI changes keep keyboard paths,
  AccessKit labels and WCAG AA contrast; new limitations are recorded in
  `ACCESSIBILITY.md`.
- **Dependencies are a decision.** A new dependency needs a permissive
  licence, an `ATTRIBUTION.md` entry and justification in the pull request.
- **No secrets.** Never commit API keys, tokens or credentials.
- **Docs stay true.** If a change alters behaviour, update `README.md`,
  `docs/usage.md` and `CHANGELOG.md` in the same pull request. Do not add
  process records, diaries or per-session logs to the repository.
