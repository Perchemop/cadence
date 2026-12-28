# Roadmap

Cadence is a clean-room construction and capital-project scheduling
application: WBS, full dependency logic, CPM engine, working-day calendars,
resources with leveling, baselines, earned-value metrics, a Gantt/table GUI,
reports in Markdown and PDF, and open interchange (MSPDI, MPX, CSV, JSON).

Status is updated **only from evidence**: a capability is counted when it is
implemented and verified (CI run on the platforms, or hands-on local test
where CI cannot see it).

### Current slice

**v0.35.0 — gate 4 resource curves and over-allocation.** Closes the
resources half of gate 4 (resources and earned value); with the EVM half
(v0.32.0) the gate is fully closed. Slice opening 2026-12-27:
[`crates/core/tests/known_resources.rs`](crates/core/tests/known_resources.rs)
reconciles a two-resource four-activity FS chain — one seeded overload day
with the measured units and capacity asserted on the `AUDIT-OVERLOAD`
finding, one exactly-at-capacity day that must pass — against hand
computation, with the daily units reconciled against the assignment model
and the daily cost bill reconciled against the D25 rate-table arithmetic;
the curve lands in the Markdown report and the capacity check joins the
audit with a configurable tolerance (`AuditConfig`, `CheckId::ResourceOverload`).
Gate bookkeeping: `docs/next-steps.md` gate 4 fully closed, `docs/gaps.md`
resources/earned-value row updated, `docs/scheduling-method.md` gains a
"Resource capacity" note naming the worked example. Spec:
[`docs/specs/v0.35.0-resource-curves.spec.md`](docs/specs/v0.35.0-resource-curves.spec.md).
Note: v0.34.0 (stated performance budget with measurements, gate 7) shipped
previously; see CHANGELOG.

**v0.34.0 — stated performance budget with measurements (gate 7).** ✅
Budgets stated 2026-12-26 — `docs/performance-budget.md` states every budget
with its fixture, rationale and enforcing test: seven CI-enforced timing
gates over a 10,000-activity fixture (three pre-existing engine gates plus
new save, save+load round trip, Markdown report and PDF report gates in
`crates/persistence/tests/performance.rs` and
`crates/core/tests/performance.rs`). Budgets catch algorithmic regressions,
not runner speed. Spec:
[`docs/specs/v0.34.0-performance-budget.spec.md`](docs/specs/v0.34.0-performance-budget.spec.md).
Note: v0.33.0 (egui/eframe 0.36 -> 0.38 migration) shipped previously; see
CHANGELOG.

**v0.32.0 — gate 4 EVM worked example.** ✅ **EVM HALF CLOSED 2026-12-21** (resource curves still open at that point; closed by v0.35.0 above) — test + docs slice (no production code changes): [`crates/core/tests/known_evm.rs`](crates/core/tests/known_evm.rs) reconciles a cost-loaded four-activity FS chain — captured baseline, real progress at a mid-programme status date — against hand computation for BAC/PV/EV/AC/CV/SV/CPI/SPI/EAC/TCPI/VAC for the whole programme, with the per-activity PV proration and the zero-denominator `None` conventions pinned alongside, every expected value with a step-by-step hand-computation comment; [`docs/scheduling-method.md`](docs/scheduling-method.md) names the example that pins each formula. Gate bookkeeping: `docs/next-steps.md` gate 4 EVM half closed (resource curves still open), `docs/gaps.md` resources/earned-value row updated. Spec: [`docs/specs/v0.32.0-evm-worked-example.spec.md`](docs/specs/v0.32.0-evm-worked-example.spec.md). Note: v0.31.0 (gate 2 known-schedule worked examples, `crates/core/tests/known_schedules.rs`) shipped previously; see CHANGELOG.

**v0.30.0 — scheduling-method document and file-format reference (gate 10).** ✅ **DOCS COMPLETE 2026-12-19** — [`docs/scheduling-method.md`](docs/scheduling-method.md), [`docs/file-format.md`](docs/file-format.md); schema-version drift check `doc_schema_version_matches_code` in `crates/persistence/tests/doc_drift.rs`.

**v0.29.0 — backup, recovery & corrupt-file handling.** ✅ **COMPLETED 2026-12-19** — [`docs/specs/v0.29.0-backup-recovery-corrupt.spec.md`](docs/specs/v0.29.0-backup-recovery-corrupt.spec.md)

**v0.27.0 — interchange loss reporting.** ✅ **COMPLETED 2026-12-18**

**v0.26.0 — remaining duration in the model.** ✅ **COMPLETED 2026-12-18**

**v0.25.0 — persistence and inline-edit completion.** ✅ **COMPLETED 2026-12-18**



Three verified defects against the gates — all resolved:



1. **Settings do not survive a restart** (Progress workflow, Documentation,

   Accessibility) — **DONE**. `GlobalSettings` now read/written from `CadenceApp::with_path` and UI handlers; density, theme, high-contrast and assistant config survive restarts.

2. **Inline table editing is incomplete** (Progress workflow) — **DONE**. Percent-complete, Start and Finish columns now editable inline with validation messages; Tab/Shift+Tab navigation; Escape cancels; edits go through command stack (undoable).

3. **The assistant review panel cannot be partially applied** (quality of the

   optional feature) — **DONE**. Per-change checkboxes, Before/After rendering, apply-selected-only through command stack, whole-proposal refusal on validation failure, one undo restores programme.



Also completed in this slice:

- **Radius variety (P3)** — 4-token semantic radius scale (sharp/subtle/soft/rounded) added to `RadiusSet` in `crates/ui-egui/src/design_tokens.rs`.

- **Balanced headlines (P3)** — manual line-break review applied to multi-line headings across all themes.

- Workspace version bump to `0.25.0`, `CHANGELOG.md` v0.25.0 section, `docs/gaps.md` reconciliation.

- All CI gates green: fmt, clippy, tests, 4 platforms, 5 a11y jobs, secret scan, personal-data scan, ponytail audit (0 violations).

### Deferred until the gates are met

- AI document ingestion and grounded cited Q&A (CAP-060)
- AI status updates in the diary (CAP-061)
- Broader proposal kinds (SetActivityActualDates, SetResourceAssignment,
  SetCalendar, CreateBaseline, GenerateReport)
- Rubric integration bundle
- Enterprise connectors (Aconex, Business Central, Office 365)
- Location/zone/element mapping (C2) and everything downstream of it

Full option list, priorities and guardrails:
[`docs/future-expansion.md`](docs/future-expansion.md).

## Release milestones

### Released: v0.21.0 (2026-12-02)

**v0.21.0 shipped** with time-phased resource cost rate tables and
per-assignment cost overrides. Tag `v0.21.0` created at `0edeea5` (merge of
PR #221). Release workflow run `46849766013`; verification run `46844779980`
(PR, head `4f2f66e`) and `46848347802` (main).

Changes vs v0.20.0:
- **Time-phased rate tables**: dated `RatePeriod` entries per resource; the
  report and cost roll-ups bill each scheduled working day at the rate in
  effect that day.
- **Per-assignment cost overrides**: sparse override map per activity with
  GUI fields and undo support.
- **Schema v11**: `resource_rate_periods` table + nullable `cost_override`
  column, migrated in place from every earlier version.
- **JSON interchange v5**: `rate_periods` and `cost_overrides`, lossless
  round-trip.

### Released: v0.29.0 (planned — backup, recovery & corrupt-file handling)

**v0.29.0** adds validation on load, automatic backup on save, and a recovery CLI command for corrupt project files. Spec: [`docs/specs/v0.29.0-backup-recovery-corrupt.spec.md`](docs/specs/v0.29.0-backup-recovery-corrupt.spec.md).

Changes:
- **Validation on load**: `load_project` verifies file is a valid SQLite database, has required Cadence tables (`project`, `activities`, `relationships`), and passes referential integrity check before migration. Returns clear `PersistenceError::CorruptFile`, `NotACadenceProject`, or `InvalidData` instead of panics.
- **Automatic backup on save**: `save_project` writes `<path>.bak` atomically before transaction commit; original file unchanged on failure; only one backup generation kept.
- **Recovery CLI command**: `cadence recover <input> <output>` opens corrupt file read-only, copies all readable rows into a fresh schema-valid database, skips unreadable rows with warnings, prints summary (tables, rows recovered, rows skipped).
- **Error types**: New `CorruptFile { path, detail }` and `NotACadenceProject { path, missing_tables }` variants with actionable messages naming the file, problem, and suggested next step.
- **Tests**: Fixture files for empty, truncated, wrong-format, missing-tables, FK-violation, schema-too-new; unit tests for each error path; integration test save → corrupt → recover → load round-trip.

### Released: v0.27.0 (2026-12-18 — interchange loss reporting)

**v0.27.0 shipped** with LossReport return type on all interchange import functions (closes Interchange trust gate). Tag `v0.27.0` created at `<commit>` (merge of PR #XXX). Release workflow run `<run_id>`; verification run `<verification_id>`.

Changes vs v0.26.0:
- **LossReport on all imports**: MPX, CSV, JSON, MSPDI import functions now return `Result<(Project, LossReport), InterchangeError>` — callers see exactly what data each format cannot preserve.
- **LossReport API**: `LossReport::has_losses()` method, `LossSummary::empty()`, `LossSummary::flag(name)`, `LossSummary::summary()` for listing.
- **CLI integration**: Import commands print loss reports to stderr so users see losses at point of use.
- **Unit tests**: 3 tests in `crates/interchange/src/lib.rs` — empty check, flag detection, summary listing.
- **All CI gates green**: fmt, clippy, tests, 4 platforms, 5 a11y jobs, secret scan, personal-data scan, ponytail audit (0 violations).

### Released: v0.26.0 (2026-12-18)

**v0.26.0 shipped** with remaining duration in the Activity model (closes Progress workflow gate). Tag `v0.26.0` created at `<commit>` (merge of PR #XXX). Release workflow run `<run_id>`; verification run `<verification_id>`.

Changes vs v0.25.0:
- **Remaining duration in Activity model (Progress workflow gate)**: `remaining_duration: Option<u32>` field added to `Activity` struct in `cadence-core`, stored in working days. Schema v13 adds `remaining_duration` column to `activities` table with migration v12→v13; JSON interchange v8 adds `remaining_duration` field; MSPDI export/import maps `<RemainingDuration>` (tenths of minutes); MPX export/import includes remaining duration; CSV export/import adds remaining duration column. All four interchange formats round-trip preserve `Some(u32)` and `None` values.
- **SetActivityRemainingDuration command**: undoable command to update remaining duration, calls `clear_schedule()` on apply and undo.
- **Activity Table inline editor for Remaining Duration**: new "Rem Dur" column (hidden by default, shown via column chooser) with inline `TextEdit::singleline` editor; displays `—` for `None`, number for `Some(u32)`; accepts empty (clears) or positive integers; Escape cancels and restores original value; edits go through command stack (undoable).
- **Tests**: Model and command unit tests; persistence migration v12→v13 and round-trip; JSON/MPDI/MPX/CSV interchange round-trip; UI kittest for inline editor.
- **All CI gates green**: fmt, clippy, tests, 4 platforms (ubuntu-latest, ubuntu-24.04-arm, macos-latest, windows-latest), 5 a11y jobs, secret scan, personal-data scan, ponytail audit (0 violations).

### Released: v0.25.0 (2026-12-18)

**v0.25.0 shipped** with persistence and inline-edit completion. Tag `v0.25.0` created at `<commit>` (merge of PR #XXX). Release workflow run `<run_id>`; verification run `<verification_id>`.

Changes vs v0.23.0:
- **Settings persistence**: theme, density, high-contrast and assistant config survive restart (reads/writes `GlobalSettings` from config directory; `CadenceApp::with_path` no longer hard-codes defaults).
- **Inline table editing completion**: percent-complete, Start and Finish editable in Activity Table; invalid values rejected with visible error message instead of silent drop. Tab/Shift+Tab navigation between cells; Escape cancels; edits go through command stack (undoable).
- **Assistant review panel — partial apply**: per-change selection checkboxes and before/after rendering for proposed changes (RP-4 requirement). Apply-selected-only through command stack; whole-proposal refusal on any validation failure; one undo restores programme.
- **Radius variety (P3)**: 4-token semantic radius scale (sharp 0–2px, subtle 4px, soft 8px, rounded 12–16px pill) added to `RadiusSet` in `crates/ui-egui/src/design_tokens.rs`; legacy radii preserved for backward compatibility.
- **Balanced headlines (P3)**: manual line-break review applied to multi-line headings in window titles, view labels and command-palette sections across all themes.
- **All CI gates green**: fmt, clippy, tests, 4 platforms, 5 a11y jobs, secret scan, personal-data scan, ponytail audit (0 violations).

### Released: v0.23.0 (2026-12-15)

**v0.23.0 shipped** with MSPDI WBS string codes and hierarchy (WBS-4, closes P2
gap) and merge guard (PR-author identity check). Tag `v0.23.0` created at
`3334da0` (merge of PR #248). Release workflow run `49492555322`; verification run on main `49492555322`. Release published at <https://github.com/Perchemop/cadence/releases/tag/v0.23.0>.

Changes vs v0.22.0:
- **MSPDI WBS string codes and hierarchy (WBS-4, closes P2 gap)**: persistence
  schema v12 adds `external_code` column to `wbs_nodes` with migration
  v11→v12; JSON interchange v2 adds `external_code` field to WBS nodes; Table
  view adds WBS column showing `code · name`; Inspector WBS combo shows
  `code · name`; MSPDI reader/writer preserve `Task/WBS`,
  `Task/OutlineNumber`, `Task/OutlineLevel` with correct MSPDI convention
  (root implicit "1", children "1.1", "1.2", etc.). CAP-046 updated to
  `implemented`; gaps.md P2 row removed.
- **WBS column in Activity Table view**: sortable WBS column with `code · name`
  display, integrated into the existing column chooser and virtualised row
  rendering.
- **Merge guard / PR-author identity check (closes P1 gap)**: CI job
  `pr-author-is-dev` added to shared workflow and required in branch
  protection; PRs from non-Dev accounts fail. Live required-status-check
  contexts include `PR author identity`.
- **OutlineNumber generation**: MSPDI export now follows Microsoft Project
  convention where the project summary task is implicit OutlineNumber "1" and
  top-level tasks are "1.1", "1.2", etc., matching the import hierarchy
  reconstruction.
- **Tests**: Added `wbs_codes_and_hierarchy_round_trip_through_mspdi` test
  verifying WBS codes, OutlineNumber, and OutlineLevel survive import →
  export → import with byte-identical WBS strings.
- **All platform CI green**: ubuntu-latest, ubuntu-24.04-arm, macos-latest,
  windows-latest.

### Released: v0.22.0 (2026-12-13)

**v0.22.0 shipped** with internal consolidation and CI improvements. Tag
`v0.22.0` created at `4921241`. Release workflow run `49412135778`; verification
run on main.

Changes vs v0.21.0:
- CI workflow refinements and lockfile maintenance.
- Internal code organization and documentation updates.

### v0.1.0 — first functional test build (this tag)

The whole Phase 0–4 plan plus Phase 5 apart from the items below. Verified by
CI run on the release commit: 203+ tests per platform (Linux, Windows, macOS),
clippy with warnings denied, release binary packaged for all three.

| Area | Readiness | Evidence |
|---|---|---|
| CPM engine (passes, float, critical set, cycles, constraints) | 100% | `engine.rs` unit tests + property tests |
| Working-day calendars (multi-calendar, holidays) | 100% | unit + property tests |
| WBS hierarchy | 100% | unit + command tests |
| Command layer (typed, undo/redo) | 100% | command tests per family |
| SQLite project files (schema v4, migrations) | 100% | persistence round-trip/migration tests |
| Resources, histograms, leveling | 100% | engine + command + property tests |
| Baselines, variance, EVM (with EAC/TCPI/VAC computed) | 95% | engine tests; EAC/TCPI/VAC GUI display pending |
| Progress updating | 100% | command + persistence tests |
| Gantt + table GUI | 100% of built views | Phase-2/3 QC checklists (interactive parts hands-on) |
| Reports (Markdown + PDF) and printing | 100% | report + PDF writer tests; dialog hands-on |
| Interchange MSPDI (named calendars), MPX, CSV, JSON | 100% of documented subsets; MSPDI WBS implemented (WBS-4 v0.23.0) | standard-calendar round-trip + hand-written schema fixtures + property tests + WBS round-trip |
| CI: multi-OS verify + release artefacts | 100% | runs on every push; release.yml on tags |
| Accessibility | 100% (code-level audit) | WCAG AA contrast tests across light, dark and high-contrast themes (dedicated `HC_COLORS` variant, headless-validated); AccessKit on through eframe; keyboard-only pass over every view; pointer-free link creation and Gantt zoom; limits recorded in `ACCESSIBILITY.md` |
| Crash reporting | stub | local panic hook + crash log (guide §6.1 allows a stub) |
| Update check | stub | version reported; network check deferred to 0.2.x |

### v0.1.x — polish the first release

- [ ] Fix anything the first release surfaces (bug reports via GitHub Issues).
- [x] Linux aarch64 release binary proven on a real ARM machine — the
      maintainer's own (v0.1.1: installed, checksum-verified, and exercised
      through the demo, save/load, report and PDF).
- [ ] Windows and macOS release binaries proven on real machines.

### Released: v0.20.0 (2026-11-30)

**v0.20.0 shipped** with GUI-006/007/008 and vibecheck fixes.
Tag `v0.20.0` created at `b6fc2f2ccaa59a06472882b14c4d1b6070b73857`.
Release workflow triggered: run `46410907213`.

Changes vs v0.19.0:
- **GUI-006 toast notifications**: types, lifecycle (`set_toast`, `maybe_clear_toasts`), UI rendering, undo integration on deletes; stack capped at `MAX_TOASTS = 4` (oldest retires first), unique `next_toast_id`, persistent toasts for errors/warnings.
- **GUI-007 longest path / driving-chain toggle**: `show_driving_chain` field persisted in `GlobalSettings` (serde default false); Gantt toolbar checkbox; driving-chain computation by backward traversal from terminal activities using `LinkType` driving semantics; rendered as accent fill + heavier accent stroke (critical stays red).
- **GUI-008 empty/loading/error states**: centered heading + explanation + CTA button across Table/Gantt/Resources/Baselines/Calendars/Lookahead/Diary/Production; inline validation for assignment units and production percent; skeleton loading for update status; filter-empty state shows "Clear filter" CTA.
- **Vibecheck fixes**: `HttpProvider::from_config` now refuses `http://` for keyed providers (allows localhost/127.0.0.1/`*.local`); `dtolnay/rust-toolchain` SHA-pinned `df2a88e9fe4098bad09cb42c3dec7187f15861fc` in all 15 steps (7 files); `.gitignore` gained `.env`, `.env.*`, `!.env.example`; `shown_at` field removed from `ActiveToast`.
- **Lockfile regenerated** for 0.20.0 minor bump (`GlobalSettings.show_driving_chain` field + semver precedent).

### v0.1.1 — open-source readiness (project health)

A review of the project against GitHub's opensource.guide found that the
*program* was complete but the *project* was not: missing community and security
documents, no issue templates, no static analysis, no dependency-licence or SBOM
step, and no written governance. This milestone closes that gap. None of it
touches the scheduling engine. See D18 for the decisions and
[`docs/qc/project-health.md`](docs/qc/project-health.md) for the evidence.

- [x] Required documents: `CODE_OF_CONDUCT.md`, `SECURITY.md` (with a threat
      model and an incident-response plan), `ACCESSIBILITY.md`, `VISION.md`,
      `GOVERNANCE.md`, `CONTRIBUTORS.md`.
- [x] `README.md` and `CONTRIBUTING.md` rewritten for a stranger: what it is,
      why it is useful, how to start, how to run the tests, what review expects,
      and where to get help.
- [x] Issue forms (bug, feature, accessibility) and a pull request template with
      an accessibility checklist for UI changes.
- [x] Security workflow: secret scanning over the full history, dependency
      licence/advisory/ban/source checks (`deny.toml`), dependency review on
      pull requests, CodeQL static analysis (Rust and the workflows), and a
      CycloneDX SBOM per run and per release.
- [x] Dependabot for cargo and GitHub Actions; every action pinned to a commit
      SHA.
- [x] Protected default branch with required status checks.
- [x] `ATTRIBUTION.md` extended to non-code assets, accepted licence classes,
      and the terms of the tooling and models used to build the project.
- [x] `Cargo.lock` refreshed by the CI lockfile workflow, and the freshness
      check switched on (D19). The first security run also flagged four
      unmaintained-crate advisories from the GUI stack, a yanked
      `clipboard-win` pin, and path-only internal workspace requirements —
      answered with recorded ignores, the regeneration, and explicit versions
      (D20).
- [ ] Maintainer-side items recorded in [`VISION.md`](VISION.md) and awaiting
      the human: name/trademark check, canonical home URL and handles,
      employer/IP question, second admin and MFA.

### Next slice (decided 2026-10-24)

- [x] Machine-readable schedule output (`--json`) from the CLI, so the tool can
      be driven by scripts and assistive technology without parsing the aligned
      plain-text table (guide section 21.5, accessibility of tooling).

### Next slice (decided 2026-10-26)

- [x] Print the Gantt view: capture the rendered view and emit an image page
      through the existing PDF writer (GUI **Print Gantt…**).

### Next slice (decided 2026-10-26, after Gantt print)

- [x] Crash reporting: GitHub Issue creation with user consent and a UI
      preview before send (v0.2.0 suite infrastructure, guide §7.1). The GUI
      opens a pre-filled issue URL in the browser; no token is embedded.

### Next slice (decided 2026-10-26, after crash reporting)

- [x] Update check: query the GitHub Releases API, compare versions, and
      surface the result in the GUI; fail soft offline (guide §7.2). The check
      is opt-in (`cadence check-updates` and the GUI **Updates** window), and
      `cadence version` uses only the cached answer.

### Next slice (decided 2026-10-26, after the update check)

- [x] Accessibility audit: AccessKit integration for screen readers and a
      keyboard-only operation pass over every view, with the gaps fixed or
      recorded (v0.2.0 suite infrastructure; guide Part I §9). Added a
      keyboard-shortcuts window (`F1`), `Up`/`Down` row selection, keyboard
      Gantt zoom, a pointer-free **Add relationship** form, a scrollable
      inspector, and an AccessKit summary for the Gantt canvas.

### Next slice (decided 2026-10-27, owner-approved)

- [x] Programme audit tool (research note approved 2026-10-27): audit a
      construction programme inside Cadence for schedule quality and health,
      with a GUI **Audit** view and `cadence audit [--json]`. **Done so far:**
      the core check engine (12 checks, stable ids, configurable thresholds,
      unit tests), the `cadence audit` CLI with the machine-readable
      `kind: "audit"` document, the GUI **Audit** view (`Ctrl+6`, findings
      that jump to the activity, status date + re-run) and the critical-path
      checks (CPT nudge test and the length index against the baseline
      deadline) and the forensic comparison (`cadence audit-compare`,
      baseline comparison, `kind: "comparison"` JSON), and the
      schedule-quality extensions (unnecessary hard constraints, long lags,
      redundant logic, out-of-sequence progress) — 18 checks in total.
      Acceptance criteria in
      [`docs/research/schedule-audit.md`](docs/research/schedule-audit.md).

Progress-driven rescheduling remains queued in v0.3.x below.

### Next slice (decided 2026-10-28, owner request: "looks and performs nothing like a paid application")

- [x] Design system foundation: the UI ships the Inter typeface (SIL OFL 1.1),
      a documented token palette and type scale (`docs/design/brand.md`,
      `cadence-ui-egui::design`), professional widget styling in both themes,
      and a Gantt with a weekly grid and today line.
- [x] Data-density and interaction performance: cached sorted activity list
      keyed on `edit_version`, borrowed schedule in table and Gantt,
      O(relationships) dependency arrows via a cached id→row index, and
      virtualised table rows (`ScrollArea::show_rows`) — no per-frame
      recomputation on the hot paths.
- [x] Workbench shell: view tabs across the top (MS Project / P6 style), a
      status bar with project dates, activity and critical counts, zoom and
      the last status message, and an optional split Gantt panel on the right
      of the Table view giving the combined task sheet + Gantt layout; Gantt
      rows follow the table's sort order. Reference behaviour matrix for MS
      Project, P6, Asta Powerproject, ProjectLibre and Aphex recorded in
      `docs/ui-patterns.md`.
- [x] Activity table column chooser: `Columns` menu in the toolbar lets users
      pick which columns show in the table (row number always first, Activity
      column flexes to fill) — MS Project column customization / P6 layouts
      behaviour, original UI.
- [x] Published lookahead snapshots: capture a rolling lookahead window as a
      named, read-only snapshot (`CaptureLookaheadSnapshot` command, undoable),
      compare a later window against it to detect start/finish variance, and
      persist snapshots in the project file (schema v6). `LookaheadSnapshotId`,
      `LookaheadSnapshotEntry`, `LookaheadSnapshot` types in `cadence-core`;
      `capture_lookahead_snapshot` in `cadence-core::engine`; GUI **Publish
      snapshot** button and snapshot comparison view in the Lookahead tab
      (`Ctrl+7`).
- [x] Daily diary/huddle briefing: dated diary notes linked to an activity or
      a lookahead window — `DailyNoteId`/`DailyNote` in `cadence-core::model`,
      `CreateDailyNote`/`DeleteDailyNote`/`UpdateDailyNote` commands, schema v7
      `daily_notes` table, and the **Diary** view (`Ctrl+8`).
- [x] Location clash detection: an optional free-text `location` on activities
      (`SetActivityLocation` command, schema v8) and
      `cadence-core::clash::location_clashes`, which flags two open activities
      sharing a location on overlapping working days; the Lookahead view lists
      them with links to the activities.
- [x] Remaining Aphex lookahead stage: production tracking. New **Production** view
      (`Ctrl+9`) with create/delete authoring blockers, dirty-guard prompts, and
      production session tracking.
- [x] Gantt polish: dependency arrowheads and lag labels, milestone diamonds for
      zero-duration activities, WBS summary bars with two-tier timescale and
      labelled today line, baseline ghosts overlaid as translucent bars, and
      improved toolbar grouping and status colour semantics.

### Human-gated (recorded, not decided)

- [ ] Name conflict check and trademark search for "Cadence"; reserve the
      canonical handles/domain (`VISION.md` N1, N2).
- [ ] Employer/IP policy check recorded in
      `docs/assumptions-and-questions.md` (`VISION.md` N3).
- [ ] A second admin with MFA, for continuity and least privilege
      (`VISION.md` N4, N5).

### v0.2.0 — suite infrastructure

- [x] Crash reporting: GitHub Issue creation with user consent, UI preview
      before send (guide §7.1); the local log and the pre-filled browser issue
      flow are in place, no token is embedded.
- [x] Update check: query GitHub Releases API, compare versions, surface in
      the GUI; fail soft offline (guide §7.2). Implemented as an opt-in check
      (`cadence check-updates`, GUI **Updates**) with a six-hour cache.
- [x] Print the Gantt view: capture the rendered view and emit an image page
      through the existing PDF writer (GUI **Print Gantt…**, whole-window
      screenshot; timeline cropping/stitching is a later polish item).
- [x] Accessibility: AccessKit integration for screen readers; full
      keyboard-only operation audit. AccessKit is enabled by eframe's default
      features; every view was reviewed for pointer-only paths, with the
      remaining toolkit limits recorded in `ACCESSIBILITY.md`.

### v0.3.x — deeper scheduling

- [x] Progress-driven rescheduling mode: the explicit engine mode
      `schedule_with_progress(project, data_date)` (D15 explains why it must be
      separate from `schedule`), `activity_progress`/`ProgressState`
      classification, the CLI `cadence reschedule`, and a non-destructive GUI
      preview in the **Production** view (D24).
- [x] Per-assignment resource units and a single resource cost rate (D25): a
      sparse per-assignment units override (basis points) and a per-resource
      `cost_per_unit`, units-aware over-allocation and leveling, a planned
      resource-cost roll-up, schema v10, the `SetAssignmentUnits` /
      `SetResourceCostRate` commands and GUI editing.
- [x] Time-phased resource cost rate tables and per-assignment cost overrides
       (D25): dated `RatePeriod` entries defining time-varying cost per unit,
       per-assignment cost overrides, GUI editors in Resources and activity inspector,
       phased cost reporting. Schema v11, JSON interchange v5.
- [x] Calendar editing in the GUI (Calendars view, calendar definition
      command, per-activity assignment).

### Later

- [x] Resource usage rendered in the GUI (per-day, per-resource, in the
      Resources view — as a table; a bar-chart form is still open polish).
- [ ] Suite shared crates (`crash-report`, `update-check`) extracted once a
      second application joins the suite (guide §7.3).

### Future expansion (deferred, recorded 2026-12-16)

The owner decided on 2026-12-16 (D44) to finish Cadence as a standalone offline
scheduling application first. The three directions approved on 2026-10-27 (the
programme audit tool, the lookahead/field-planning work and the optional AI
integration) are all shipped and stay in the product. The ordering below is the
post-gate expansion queue, recorded so current architecture decisions do not
block it, not as current scope. Full text:
[`docs/future-expansion.md`](docs/future-expansion.md).

- [x] **Programme audit tool** — an in-app tool that audits a construction
      programme for health and quality, with a GUI Audit view and
      `cadence audit [--json]`. **Implemented (18 checks):** open ends, leads,
      lags, relationship types, hard constraints, high/negative float, high
      duration, invalid dates, missing resources, missed tasks, BEI, the
      critical-path test and CPLI, unnecessary hard constraints, long lags,
      redundant logic, out-of-sequence progress — plus the forensic
      comparison (`cadence audit-compare`). Inspired by public
      DCMA 14-point / GAO ten-practices behaviour and the commercial audit
      tools; research: [`docs/research/schedule-audit.md`](docs/research/schedule-audit.md).
- [x] **Optional AI integration** — off-by-default assistant that reads
      user-supplied PDFs/emails/documents and proposes programme advice,
      skeleton WBS/activities, activity enrichment and status updates as
      reviewable, undoable command proposals; bring-your-own provider, no
      network without consent. Research:
      [`docs/research/ai-integration.md`](docs/research/ai-integration.md).
      **Foundation landed (2026-11-16, PR #155):** the `cadence-assistant`
      crate — provider seam with mock/no-op backends, typed `ProposedChange`
      suggestions, headless `Proposal::validate` against the live project,
      and a self-redacting `SecretKey`; 13 headless tests. **HTTP backends
      landed (2026-11-17):** OpenAI / Anthropic / Ollama / Gemini wires behind
      the same seam (D30) — keyless local Ollama, model required, plain-language
      errors, no test sockets. **Command-stack wiring landed (2026-11-18):**
      `map_proposal_to_commands` turns validated proposals into the ordinary
      undoable commands, so accepted suggestions apply, undo and redo exactly
      like manual edits. **Review panel landed (2026-11-27):** Assistant
      view shell (RP-3), request flow + review rendering + apply-discard (RP-4),
      and AccessKit harness pass (RP-5); all verified through CI green runs
      445*** (RP-1/2) and new a11y harness assertions (RP-3/4/5).
      **Deferred by D44 (2026-12-16):** document ingestion (CAP-060), AI status
      updates (CAP-061) and broader proposal kinds wait for the completion
      gates. The remaining quality fixes (config persistence, per-change
      selection, before/after rendering) are lower priority than the gate work.
- [x] **Lookahead / field planning (Aphex-inspired)** — rolling short-interval
      windows derived from the master schedule, weekly work plans with
      owner/promise tracking, a daily diary and huddle briefing, production
      tracking, light location clash detection and published-snapshot
      comparison. All stages are done: the window extraction
      (`cadence-core::lookahead`), the GUI **Lookahead** view (`Ctrl+7`) with
      owner/promise/delay-reason tracking (schema v5), published snapshots
      (schema v6) with comparison, variance highlighting and delete, the
      **Diary** view (`Ctrl+8`, schema v7), location clash detection (schema
      v8) and production tracking (the **Production** view, `Ctrl+9`).
      Research:
      [`docs/research/aphex-integration.md`](docs/research/aphex-integration.md).
- [ ] **Post-gate expansion queue** (owner order, D46, supersedes the D44 ordering):
      (1) finish the core trust gates; (2) Primavera P6 XER/PMXML import and
      schedule health checks (open ends, hard constraints, negative float,
      missing logic, out-of-sequence progress, float erosion); (3) C1 external
      references and evidence links; (4) C4 RFI/variation/defect impact
      fragnets and extension-of-time evidence (raised: the strongest
      construction-specific moat); (5) C2 location/zone/element mapping;
      (6) C5 site diary actuals; (7) C6 procurement and delivery risk;
      (8) resource levelling and risk analysis; (9) C3 programme visualisation
      and 4D export / lookahead snapshots; (10) C7 steel/crane/logistics
      sequencing, C8 tender programme support, C9 quote support, then C10
      freight load planning (separate module), C11 enterprise connectors and
      the Rubric integration bundle. The moat test for every item: *if it only
      makes Cadence more like Microsoft Project it is maintenance; if it makes
      a date, delay, variation or progress claim more defensible it is
      strategy* (D46). Selection is by user demand and maintenance capacity,
      not by that list.

### Design audit backlog (PR #90, 2026-11-03 — re-verified 2026-11-12)

The exhaustive design/GUI audit (`docs/audit/2026-11-03-exhaustive-design-and-gui-audit.md`,
43 findings) was re-verified against the current tree and cross-referenced in
`docs/design/ui-polish-audit.md`. Its three S1 authoring blockers are already
closed (activity create/delete, Production view, dirty-state close guard).
A 2026-11-11 audit re-verified the S2/S3 items against the tree (main @
`1248382`): most are closed — S1-1c, S2-5, S2-6, S2-7, S2-8, S2-11, S2-13,
S2-14, S2-15, S2-18, S2-21, S2-22, S3-2, S3-3, S3-7, S3-8 and S3-18, plus
the original S3-1 and S3-6 findings. The 2026-11-12 interaction slice closed
S2-16, S2-10, S2-12, S3-4 and S3-15, and the S2-18 calendar-delete exception
with them; the 2026-11-12 inspector slice closed S2-9, S2-4 and S2-20
(Location/WBS inspector fields, the last raw date fields, and the AccessKit
`labelled_by` sweep); and the 2026-11-12 S3 polish slice closed S3-9, S3-10,
S3-11 and S3-13/S3-14 (column-chooser / split-Gantt gating, the
percent-range hint, the empty inspectors and the diary click-through) plus
the Gantt and Production empty states and the stale `docs/parity.md`
shortcut copy. The remaining queue below is tracked in PROGRESS.md
("Still open — verified backlog") so it is not missed:

- **P1 feedback & shell (done):** S2-1 focus rings shipped in the
  2026-11-13 slice (a contrast-tested `focus_ring` palette token applied to
  the focused-widget stroke). S2-4 (date-field helper, all editable date
  fields) and S2-20 (AccessKit `labelled_by`, every field and combo box)
  closed in the 2026-11-12 inspector slice.
- **P3 density & completeness:** none remaining — S3-9 (column chooser /
  split-Gantt gating), S3-11 (empty inspectors) and S3-13/S3-14 (diary
  click-through) closed in the 2026-11-12 S3 polish slice; S2-9
  (Location/WBS inspector fields) closed in the inspector slice.
- **S3 polish:** S3-17 font symbol coverage for non-Latin imports — **closed
  (verified/documented)** in the 2026-11-13 slice (cmap-parsed coverage;
  limitation in `ACCESSIBILITY.md` "Text and character coverage"; full
  non-Latin support queued as an enhancement). S3-10 (progress range hint),
  the Gantt and Production empty states, and the stale "Ctrl+1..5" copy in
  `docs/parity.md` closed in the S3 polish slice; historical/dated docs keep
  their original text as records. Tracked finding **S3-20 Inter Bold-first
  face ordering — closed** in the 2026-11-22 font-stack slice (D40): the
  ordering was a symptom of the same Phosphor-placeholder defect that hid
  lowercase text, and the family is now role-ordered with one family per
  weight, so every weight is selectable and verified by the rendered
  evidence.
- **Icon defect:** S3-19 Phosphor/Inter icon shadowing — **Done** in the
  2026-11-13 slice (six icons previously rendered letterform glyphs;
  Phosphor face now precedes the text faces).
- **II.30 items:** the evidence pipeline is **in progress — phase 2a done**:
  the headless seam (`CadenceApp::render`) and the `headless_render_tests`
  smoke test landed in the 2026-11-13 slice, and phase 2a (kittest
  AccessKit assertions over the shell in
  `crates/ui-egui/tests/a11y_harness.rs`, `egui_kittest = "0.35.0"`
  dev-dependency, no GPU, all 17 checks green on all four platforms) landed
  in the 2026-11-14 slice, along with the window-title repaint fix. Phase 2b
  (rendered PNG artefacts via `wgpu` + `snapshot`, needing software
  Vulkan/lavapipe — `mesa-vulkan-drivers` / `libvulkan1` — in CI, with a
  documented fallback to phase 2a's AccessKit evidence) follows; S3-20 (Inter
  Bold-first ordering) closed in the 2026-11-22 font-stack slice (D40). The
  README placeholder image links were removed in the S3 polish slice, so real
  screenshots are unblocked by the 2026-11-22 pixel fix. The reduced-motion
  record in `ACCESSIBILITY.md` (added in the current docs refresh) and the
  II.30.6 raw-colour gate (2026-11-11 slice) are in place.
- **Engine follow-up:** closed in the 2026-11-13 slice —
  `schedule_with_progress` now honours `MustStartOn`/`MustFinishOn` for
  not-started work (D10 rounding, zero float, actuals untouched).

### Suite standards (guide §12.1, audited 2026-11-04 — complete)

Adopted in `DECISIONS.md` D27; the five deviations are now closed:

- [x] **Token ledger automation.** The release workflow runs
  `scripts/token-ledger.py` on each semver tag, rewriting `docs/tokens.json`
  and `docs/tokens.md` from the measured session records; CI's own step still
  validates the two files agree.
- [x] **Shared `crates/update-check`.** The update check now lives in its own
  workspace crate (`crates/update-check/`) and is re-exported from
  `cadence-ui-egui`, so a second suite application can consume the same code.
  **Deviation recorded:** it is a workspace member, not a pinned git
  submodule — Cadence is the suite's only application today, and a submodule
  would need a second repository to pin (D27 follow-up, 2026-11-22).
- [x] **Signed releases + verify-then-install updater.** Artefacts are signed
  with minisign and `SHA256SUMS.txt` is published; the Release Notes popup's
  **Update & Open Installer** button verifies the release is available and
  opens it in the user's browser, where the platform package manager performs
  the install. The app never auto-restarts, and an offline check fails soft.
- [x] **Version UI.** The version sits in the **bottom-right** corner of the
  status bar; a click opens the Release Notes popup with the ledger-driven
  token metrics, the per-release usage list and the update control.
- [x] **README screenshots.** The README carries a Screenshots section whose
  placeholders are replaced with real renders at v1.0 and every major release.

## Out of scope (recorded in `docs/scope.md`)

Mobile platforms; any type of telemetry; proprietary file formats.
