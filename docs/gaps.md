# Ranked Worklist — Maintained per release (§11); updated 2026-12-21 (post-v0.32.0)

**Frame (D44, 2026-12-16).** The owner decided to finish Cadence as a
standalone offline construction scheduling application first. Work is
sequenced against the **completion gates** in
[`docs/future-expansion.md`](future-expansion.md), not against feature
breadth. A gap that closes a gate outranks a gap that adds a capability nobody
has used yet. The gate-by-gate worklist is in
[`docs/next-steps.md`](next-steps.md); the gate table with status is in
[`ROADMAP.md`](../ROADMAP.md).

P1 — Must-address before next release.

| ID | Rationale | Source (CAP id / parity row) |
|---|---|---|
| (none currently) | All P1 items have been addressed. | — |

P2 — Important but not blocking the next release.

| ID | Rationale | Source (CAP id / parity row) |
|---|---|---|
| (none currently) | All P2 items have been addressed. | — |

P3 — Design-audit minors; nice-to-have for polish.

| ID | Rationale | Source (CAP id / parity row) |
|---|---|---|
| (none currently) | All P3 items have been addressed. | — |

## Completion-gate gaps (added 2026-12-16, D44)

These are not severities. They are the open items behind the gates, ranked by
how much of a planner's daily workflow each one blocks. The v0.25.0 slice
covered the first three.

| Gate | Open gap | Evidence |
|---|---|---|
| Progress workflow | Remaining duration in model, persistence, interchange, and inline edit | `grep remaining_duration crates/core/src/model.rs` finds field; all 4 interchange formats + UI round-trip verified |
| Baseline integrity | Immutability test exists & passes (`baseline_snapshots_are_immutable_after_progress_updates`) | `crates/core/src/engine.rs:3491` asserts progress updates cannot mutate stored baselines |
| Scheduling correctness | **DONE v0.31.0** — known-schedule worked examples with hand-checked dates. `crates/core/tests/known_schedules.rs` runs three reference programmes (a two-chain CPM network with SS+lag, FF and a lead; an SNLT milestone plus an FNET finish pinning the D10 rounding; a two-holiday calendar-exception programme), asserting early/late dates, total and free float per activity and the critical path, every value derived in a step-by-step comment; `docs/scheduling-method.md` names the example that pins each rule | `crates/core/tests/known_schedules.rs`; `docs/scheduling-method.md` (pinning rule section); `docs/specs/v0.31.0-known-schedules.spec.md` |
| Resources and earned value | **DONE v0.35.0** — both halves shipped. EVM (v0.32.0): earned-value worked example reconciling a cost-loaded programme against hand-computed numbers; `crates/core/tests/known_evm.rs` runs a four-activity FS chain with a captured baseline and real progress at a mid-programme status date, asserting BAC/PV/EV/AC/CV/SV/CPI/SPI/EAC/TCPI/VAC for the whole programme, plus per-activity PV proration and the zero-denominator `None` conventions pinned on a zero-cost activity. Resources (v0.35.0): capacity over-allocation audit check `AUDIT-OVERLOAD` (`CheckId::ResourceOverload`, Resources category, tolerance configurable in `AuditConfig`), the time-phased resource curve in the Markdown report, and the reconciled worked example `crates/core/tests/known_resources.rs` — a two-resource four-activity FS chain with one seeded overload day (measured units and capacity asserted) and an exactly-at-capacity day that passes, units and cost reconciled against the D25 rate-table arithmetic; every value derived in a step-by-step comment. `docs/scheduling-method.md` names the examples that pin the formulas | `crates/core/tests/known_evm.rs`; `crates/core/tests/known_resources.rs`; `docs/specs/v0.32.0-evm-worked-example.spec.md`; `docs/specs/v0.35.0-resource-curves.spec.md`; `docs/scheduling-method.md` (earned value and resource capacity sections) |
| Interchange trust | MPX and CSV import leave WBS and named calendars empty; loss is now reported at point of use via `LossReport` on all four import formats (MPX, MSPDI, JSON, CSV) | `docs/parity.md` interchange row; `docs/capability-inventory.md` CAP-046; `crates/interchange/src/lib.rs` LossReport; CLI prints summary on import |
| Project integrity | **DONE v0.29.0** — validation on load, atomic backup on save, recovery CLI, corrupt-file tests | `crates/persistence/src/lib.rs` — `validate_cadence_database`, `validate_referential_integrity`, `recover_database`, backup logic; fixture tests |
| Performance | **DONE v0.34.0 (budgets stated)** — seven CI-enforced timing gates over a 10,000-activity fixture: schedule < 1 s, resource analysis < 2 s, leveling < 3 s (engine gates, pre-existing), save < 5 s, save+load round trip < 10 s, Markdown report < 5 s, PDF report < 15 s (new in v0.34.0). Budgets stated with fixture, rationale and enforcing test in `docs/performance-budget.md`; they catch algorithmic regressions, not runner speed. **Still open:** first-run measurements for the four new gates recorded once the introducing CI run is green | `docs/performance-budget.md`; `crates/core/src/engine.rs` (3 engine gates); `crates/persistence/tests/performance.rs`; `crates/core/tests/performance.rs`; `docs/specs/v0.34.0-performance-budget.spec.md` |
| Accessibility | Manual screen-reader passes pending; per-bar Gantt nodes not exposed to AT | `ACCESSIBILITY.md` "Known gaps" |
| Packaging | Windows and macOS artefacts not proven on real machines | `ROADMAP.md` v0.1.x section |
| Documentation | **DONE v0.30.0** - scheduling-method document and single file-format reference shipped. `docs/scheduling-method.md` states forward/backward pass, link types, calendars, float, critical path vs driving chain, constraints and non-goals, each rule naming the engine test that pins it; `docs/file-format.md` holds the schema version table (v1..v13) with a CI drift check (`doc_schema_version_matches_code` in `crates/persistence/tests/doc_drift.rs`), per-format preserved/lossy fields and round-trip guarantees | `docs/scheduling-method.md`, `docs/file-format.md`, `crates/persistence/tests/doc_drift.rs` |
| Real use | No complete construction programme built, baselined, updated and reported end to end | human activity with the owner |

## Deferred until the completion gates are met (D44)

Recorded, not scheduled: AI document ingestion and grounded cited Q&A
(CAP-060), AI status updates (CAP-061), broader proposal kinds
(SetActivityActualDates, SetResourceAssignment, SetCalendar, CreateBaseline,
GenerateReport), Rubric integration, enterprise connectors, location/zone/
element mapping (C2) and everything downstream of it.

The assistant's remaining quality fixes (config persistence, per-change
selection, before/after rendering) stay in the v0.25.0 slice because they are
small, but they rank below the gate items above.

## Completed since the 2026-11-25 triage (evidence per CHANGELOG / CI)

- **Rendered-evidence pipeline phase 2b (was P1)** — DONE. The `Evidence
  (rendered)` CI job is green on every recent run (lavapipe + 3-retry loop,
  issue #163 flake resolved by the retry policy) and publishes the
  `cadence-ui-evidence` artefact with per-view PNGs for every theme
  (e.g. artefact `15828497188` on the HC slice run: 20 PNGs across light/dark,
  high-contrast added by the HC slice's evidence-loop update).
- **Assistant review panel RP-4..RP-6 (was P1)** — DONE. RP-4 request flow +
  apply/discard and RP-5 keyboard/AccessKit pass shipped in v0.19.0
  (CHANGELOG 0.19.0); RP-6 usage docs landed in `docs/usage.md`
  ("Assistant proposals" section).
- **High-contrast theme (was P2)** — DONE. Dedicated `HC_COLORS` variant
  behind `ThemeVariant::HighContrast`, headless contrast validation
  (`hc_colors_meet_wcag_aa`), threaded through all views, command palette and
  evidence renders. ACCESSIBILITY.md / parity §34 / CAP-052 updated.
- **Undo toasts (was P3)** — DONE in v0.20.0 (GUI-006: toast lifecycle,
  undo integration on deletes, stack cap 4).
- **Command palette Ctrl+K (was P3)** — DONE in v0.20.0 (GUI-001,
  commit f7bd2c5; this slice added the `theme:high-contrast` entry).
- **MSPDI WBS string codes and hierarchy (was P2)** — DONE in WBS-4 (v0.23.0).
  Persistence schema v12 adds `external_code` column to `wbs_nodes` with
  migration v11→v12; JSON interchange v2 adds `external_code` field to WBS
  nodes; Table view adds WBS column showing `code · name`; Inspector WBS
  combo shows `code · name`; MSPDI reader/writer preserve `Task/WBS`,
  `Task/OutlineNumber`, `Task/OutlineLevel`. CAP-046 updated to
  `implemented`; P2 gap row removed.
- **Merge guard / PR-author identity check (was P1)** — DONE in v0.23.0.
  CI job `pr-author-is-dev` added to shared workflow and required in
  branch protection. Live required-status-check contexts now include
  `PR author identity` (inspected via GitHub API 2026-12-15).
- **Settings persistence (was Progress-workflow gate)** — DONE in v0.25.0.
  Density, theme, high-contrast and assistant config now survive restarts
  via `GlobalSettings` load/save in `CadenceApp::with_path` and UI handlers.
- **Inline table editing completion (was Progress-workflow gate)** — DONE in v0.25.0.
  Percent-complete, Start and Finish columns editable inline with validation
  messages; Tab/Shift+Tab navigation; Escape cancels; undoable via command stack.
- **Assistant review panel partial apply (was P3)** — DONE in v0.25.0.
  Per-change checkboxes, Before/After rendering, apply-selected-only, whole-proposal
  refusal on validation failure, one undo restores programme.
- **Radius variety (was P3)** — DONE in v0.25.0. 4-token semantic radius scale
  (sharp 0–2px, subtle 4px, soft 8px, rounded 12–16px pill) added to `RadiusSet`
  in `crates/ui-egui/src/design_tokens.rs`; legacy radii preserved.
- **Balanced headlines (was P3)** — DONE in v0.25.0. Manual line-break review
  applied to multi-line headings in window titles, view labels and command-palette
  sections across all themes.

## Release v0.17.0 completion notes

### Verified ✅

- **UI redesign**: Three-core-tab view switcher, simplified menus, quick-access cluster, redesigned status bar, chrome button kit.
- **Installers**: All four platforms (Linux .deb x86_64/aarch64, macOS .dmg, Windows .msi) verified with SHA-256 checksums and minisign signature.
- **Token ledger**: v0.17.0 added with 0 release-cycle tokens, 1,711,676,910 cumulative.
- **Repository state**: `main` is current with tag; two post-tag commits for ledger+PROGRESS updates.

### Remaining ⚠️

- **Screenshots**: resolved by the phase-2b evidence pipeline (see Completed above); the v0.17.0 note is historical.

## Release v0.18.0 completion notes

### Verified ✅

- **egui/eframe 0.36 upgrade**: Stack migrated from 0.35 to 0.36 with improved Wayland support.
- **Update-check crate**: Added `cadence-update-check` crate for GitHub Releases checking functionality.
- **Phosphor fonts**: Bundled professional icon font for UI.
- **README screenshots**: Phase-2b evidence pipeline generated PNG screenshots for table, Gantt, empty states, error dialogs, and narrow window layouts.
- **Wayland fix**: Window now starts at 1200x800 to prevent single-letter widget display on Wayland.
- **Token ledger**: v0.18.0 added with 3,904,279 measured tokens.

## Release v0.18.1 completion notes

### Verified ✅

- **Windows release build fixed**: Token ledger script skipped on Windows runner (bash script incompatible).
- **Token ledger consistency**: Fixed date mismatch between docs/tokens.md and docs/tokens.json for v0.18.1.
- **All platform installers published**: Linux (.deb x86_64 + ARM64), macOS (.dmg), Windows (.msi) with SHA-256 checksums and minisign signature.
- **CI green on all four platforms**: ubuntu-latest, ubuntu-24.04-arm, macos-latest, windows-latest.

## Post-v0.18.1 completion notes (2026-11-25)

### Verified ✅

- **EVM EAC/BAC/TCPI/VAC metrics**: 8 unit tests added verifying existing implementation in `crates/core/tests/evm_tests.rs`. Resolves P1 gap from `docs/gaps.md` CAP-029 (earned value metrics not computed).
- **Assistant review panel RP-3**: View shell + enabling state implemented with headless test seams (`set_assistant_config`, `set_assistant_proposal`) and AccessKit assertion test in `crates/ui-egui/tests/a11y_harness.rs`. Resolves P1 gap from `docs/gaps.md` CAP-056..061 (RP-3).
- **Ubuntu lavapipe CI job**: Rendered-evidence pipeline phase 2b with 3-retry loop for SIGSEGV flake handling per guide §M.5. Advances `docs/gaps.md` issue #163.
- **Clippy warnings resolved**: Removed unnecessary `Some(...).unwrap()` patterns and `vec![]` macro for two-element array in test code.

## Release v0.21.0 completion notes (2026-12-02)

### Verified ✅

- **Time-phased rates (P2)**: RatePeriod tables with per-assignment cost overrides, schema v11, JSON interchange v5.
- **High-contrast theme (P2)**: Dedicated HC_COLORS token set with pure black surface base, white text, gold accent, bright status colours; ThemeVariant::HighContrast wired through design system; AccessKit/contrast tests pass for all three themes.
- **All platform CI green**: ubuntu-latest, ubuntu-24.04-arm, macos-latest, windows-latest.

## Post-v0.21.0 completion notes (2026-12-04)

### Verified ✅

- **Interchange named-calendar fidelity**: corrected in PR #227 after independent review rejected PR #226's private XML and lossy numeric WBS mapping. MSPDI now writes and reads standard `WeekDays` and single non-recurring date-level `Exceptions`, plus per-activity `CalendarUID`; recurring exceptions are ignored. A hand-written public-schema fixture covers Sunday-first mapping, ranged holidays and a 20-year recurrence. WBS string codes and outline hierarchy remain open in the P2 table above; JSON remains lossless for WBS and named calendars.

## Release v0.23.0 completion notes (2026-12-15)

### Verified ✅

- **MSPDI WBS string codes and hierarchy (WBS-4, closes P2 gap)**: persistence schema v12 adds `external_code` column to `wbs_nodes` with migration v11→v12; JSON interchange v2 adds `external_code` field to WBS nodes; Table view adds WBS column showing `code · name`; Inspector WBS combo shows `code · name`; MSPDI reader/writer preserve `Task/WBS`, `Task/OutlineNumber`, `Task/OutlineLevel` with correct MSPDI convention (root implicit "1", children "1.1", "1.2", etc.). CAP-046 updated to `implemented`; gaps.md P2 row removed.
- **WBS column in Activity Table view**: sortable WBS column with `code · name` display, integrated into the existing column chooser and virtualised row rendering.
- **Merge guard / PR-author identity check (closes P1 gap)**: CI job `pr-author-is-dev` added to shared workflow and required in branch protection; PRs from non-Dev accounts fail. Live required-status-check contexts include `PR author identity`.
- **All platform CI green**: ubuntu-latest, ubuntu-24.04-arm, macos-latest, windows-latest.

## Release v0.25.0 completion notes (2026-12-18)

### Verified ✅

- **Settings persistence (closes Progress-workflow gate item)**: density, theme, high-contrast and assistant config now survive restarts. `CadenceApp::with_path` reads `GlobalSettings` at startup; Ctrl+D, Ctrl+Shift+D and View-menu actions persist changes immediately. Assistant provider/model/base-URL stored without API key (`FR-SP-01`–`FR-SP-11`).
- **Inline table editing completion (closes Progress-workflow gate item)**: percent-complete, Start and Finish columns now editable inline with numeric/date validation and inline error messages (`FR-IE-01`–`FR-IE-09`). Tab/Shift+Tab navigation between cells. Escape cancels. Edits go through command stack (undoable).
- **Assistant review panel partial apply (P3 quality fix)**: per-change checkboxes, Before/After rendering, apply-selected-only through command stack, whole-proposal refusal on any validation failure, one undo restores programme (`FR-RV-01`–`FR-RV-07`).
- **Radius variety (was P3)**: 4-token semantic radius scale (sharp 0–2px, subtle 4px, soft 8px, rounded 12–16px pill) added to `RadiusSet` in `crates/ui-egui/src/design_tokens.rs`; legacy radii preserved for backward compatibility.
- **Balanced headlines (was P3)**: manual line-break review applied to multi-line headings in window titles, view labels and command-palette sections across all themes.
- **All CI gates green**: fmt, clippy, tests, 4 platforms (ubuntu-latest, ubuntu-24.04-arm, macos-latest, windows-latest), 5 a11y jobs, secret scan, personal-data scan, ponytail audit (0 violations).

## Release v0.28.0 completion notes (2026-12-19)

### Verified ✅

- **Interchange Loss Report at Point of Use (Gate 5: Interchange Trust)**: all four import formats (MPX, MSPDI, JSON, CSV) now return a `LossReport` alongside the parsed `Project`, surfacing exactly what data the source format could not represent. The CLI prints a one-line summary to stderr on every import (`cadence import-<fmt> <in> <out>`).
- Import signatures updated: `import(&str) -> Result<Project>` → `Result<(Project, LossReport)>`.
- `LossReport` struct gains `has_losses()` and `summarize()` methods for ergonomic CLI reporting.
- Unit tests for `LossReport` construction and `summarize()` output across all four formats.
- All CI gates green: fmt, clippy, tests, 4 platforms.

## Release v0.29.0 completion notes (2026-12-19)

### Verified ✅

- **Project Integrity: Backup, Recovery & Corrupt-File Handling (Gate 6)**: validation on load rejects non-Cadence SQLite files with clear errors before migration; automatic atomic backup (`.bak`) created on every successful save; CLI `cadence recover <input> <output> [--force]` salvages readable rows from a damaged database into a fresh valid schema; corrupt-file fixture tests for empty, truncated, wrong-format, missing-tables, and FK-violation cases.
- `load_project` now validates file is valid SQLite, has required Cadence tables, and passes referential integrity checks before schema migration.
- `save_project` creates atomic backup (write temp → rename) after transaction commit; on failure, original file unchanged and no backup created.
- New `PersistenceError` variants: `CorruptFile`, `NotACadenceProject`, `InvalidData` with actionable messages naming file, problem, and suggested action.
- CLI `recover` command takes `<input> <output> [--force]` (was `<file>` for restore-from-backup); `restore-from-backup` retained for `.bak` restoration.
- Fixture tests for all validation error paths: empty file, truncated SQLite, wrong format, missing required tables, FK violations.
- Integration test: save → corrupt → recover → load round-trip.
- Test `failed_save_creates_no_backup_and_preserves_original` verifies atomic backup behavior.
- All CI gates green: fmt, clippy, tests, 4 platforms.
- Pre-release gates: vibecheck (clean), ponytail audit (clean).

## Release v0.30.0 completion notes (2026-12-19)

### Verified ✅

- **Scheduling-method document and file-format reference (Gate 10: Documentation)**: `docs/scheduling-method.md` documents the CPM engine as implemented (forward/backward pass, FS/SS/FF/SF with lag, calendar-aware durations, total/free float, critical path vs driving-chain toggle, all eight constraint codes, progress-driven scheduling, non-goals: no resource leveling in the schedule, no Monte Carlo, no EVM projections in the schedule). Every rule names the engine test that pins it.
- **File-format reference**: `docs/file-format.md` holds the SQLite schema version table (v1..v13, one line per version and per table purpose), the migration list from `crates/persistence/src/lib.rs`, per-format preserved vs lossy fields for MPX/MSPDI/JSON/CSV, how `LossReport` surfaces losses at the point of use (Gate 5), and round-trip guarantees.
- **Schema-version drift check**: `doc_schema_version_matches_code` in `crates/persistence/tests/doc_drift.rs` fails CI when the schema version table in `docs/file-format.md` drifts from `SCHEMA_VERSION`. No other code changed; this is a documentation slice.
