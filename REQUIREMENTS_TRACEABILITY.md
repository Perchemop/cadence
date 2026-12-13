# Requirements Traceability

Every in-scope requirement (from `docs/scope.md`) maps to implementation and
tests. Status mirrors `docs/parity.md`; this file records *where* each
requirement lives.

| ID | Requirement | Implemented in | Verified by | Status |
|---|---|---|---|---|
| R1 | Project model (activities, relationships, settings) | `cadence-core/src/model.rs` | unit tests in `model.rs` | done |
| R2 | CPM engine: forward/backward pass, total/free float, critical path | `cadence-core/src/engine.rs` | unit tests in `engine.rs` (concrete dates) | done |
| R3 | Dependency logic FS/SS/FF/SF with lag/lead | `cadence-core/src/engine.rs` | link-type unit tests | done |
| R4 | Cycle detection with diagnostics | `cadence-core/src/engine.rs` (`SchedError::Cycle`) | cycle unit tests | done |
| R5 | Command layer, single mutation path, undo/redo | `cadence-commands/src/lib.rs` | commands unit tests | done |
| R6 | Working-day calendar arithmetic (Mon–Fri + holidays) | `cadence-core/src/model.rs` (`Calendar`) | calendar unit tests | done |
| R7 | CLI schedule table (headless engine proof) | `cadence-app/src/main.rs` | manual + demo | done |
| R8 | WBS hierarchy | `cadence-core/src/wbs.rs`, `cadence-commands` (WBS commands) | unit tests in `wbs.rs` + commands tests (undo, delete guards) | done |
| R9 | Multiple named calendars, per-activity selection | `cadence-core/src/calendar_set.rs`, engine per-activity resolution | `calendar_set.rs` tests, mixed-calendar engine tests, commands tests | done |
| R10 | SQLite project-file persistence | `cadence-persistence/src/lib.rs` (versioned schema, transactional save/load) | persistence unit tests (full round-trip, overwrite, missing file, newer schema, dangling references, invalid data) | done |
| R11 | Constraints (ASAP/ALAP, dates) | `cadence-core/src/model.rs` (`Constraint`), `engine.rs` (constraint-aware passes), `cadence-commands` (`SetActivityConstraint`), persistence schema v2 | engine constraint tests, command undo test, persistence round-trip and v1→v2 migration test | done |
| R12 | Property-based engine tests | `crates/core/tests/properties.rs` (proptest) | 5 property tests covering calendar invariants, DAG scheduling, ALAP, constraints | done |
| R13 | Interactive Gantt + activity table | `cadence-ui-egui` (Gantt view, sortable table, inspector, dependency drag) | Phase-2 QC gate in `docs/qc/phase-2.md` | done |
| R14 | Design system, light/dark, keyboard, a11y | `cadence-ui-egui` (design tokens, themes, keyboard shortcuts, pointer-free link form, AccessKit summary) | `docs/qc/phase-2.md`; `ACCESSIBILITY.md` records the keyboard pass, AccessKit path, WCAG AA contrast tests and remaining toolkit limits | done |
| R15 | Resources: dictionary, assignments, histograms, leveling | `cadence-core/src/model.rs` (`Resource`), `engine.rs` (`resource_histogram`, `resource_conflicts`, `level_resources`), `cadence-commands`, `cadence-persistence` (schema v3), `cadence-ui-egui` Resources view | engine tests in `engine.rs`, command tests in `cadence-commands`, persistence round-trip test, `docs/qc/phase-3.md` | done |
| R16 | Baselines + variance | `cadence-core/src/model.rs` (`Baseline`), `engine.rs` (`capture_baseline`), `cadence-commands`, `cadence-persistence`, `cadence-ui-egui` Baselines view | engine, command and persistence tests; variance table and EVM panel in the Baselines view | done |
| R17 | Progress updating + EVM | `cadence-core/src/model.rs` (cost/percent/actual-date fields), `engine.rs` (`evm_metrics`), `cadence-commands` (`SetActivityProgress`, `SetActivityActualCost`, `SetActivityBudget`, `SetActivityActualDates`), `cadence-persistence` (schema v4), `cadence-ui-egui` (inspector progress section, Gantt progress overlay) | command tests (undo/redo, range and date validation), persistence round-trip and v3→v4 migration tests, EVM unit tests | done |
| R18 | Open interchange (JSON/CSV/XML), printing/PDF | `cadence-interchange` (MSPDI, MPX, CSV, JSON), CLI `export-xml`/`import-xml`/`export-mpx`/`import-mpx`/`export-csv`/`import-csv`/`export-json`/`import-json`; Markdown and PDF reports in `cadence-core/src/report.rs` + `cadence-core/src/pdf.rs`, CLI `cadence report`/`cadence print`, GUI **Save report**/**Print report…** | round-trip and hand-written-document tests in all four format modules, CSV-vs-MSPDI and JSON-vs-MSPDI equivalence tests, report and PDF-writer unit tests | done |

| R19 | Open-source project documents (conduct, security, accessibility, vision, governance, contributors) | root: `CODE_OF_CONDUCT.md`, `SECURITY.md`, `ACCESSIBILITY.md`, `VISION.md`, `GOVERNANCE.md`, `CONTRIBUTORS.md` | reviewed in `docs/qc/project-health.md` | done |
| R20 | Contribution surface: issue forms, pull request checklist, labels | `.github/ISSUE_TEMPLATE/`, `.github/PULL_REQUEST_TEMPLATE.md` | template files + workflow runs | done |
| R21 | Security in CI: secret scanning, dependency licence/advisory checks, dependency review, SAST, SBOM | `.github/workflows/security.yml`, `.github/workflows/release.yml`, `deny.toml`, `.github/dependabot.yml` | security workflow runs on `main` and on the pull request | done |
| R22 | GUI-006 toast notifications | `crates/ui-egui/src/lib.rs` (toast fields, lifecycle, rendering) | headless test suite + CI artefact verification | done |
| R23 | GUI-007 driving-chain toggle | `crates/ui-egui/src/lib.rs` (Gantt toolbar, `show_driving_chain` + `PathStyle::DrivingChain`) | headless test suite + CI artefact verification | done |
| R24 | GUI-008 empty/loading/error states | `crates/ui-egui/src/lib.rs` (empty states, skeletons, validation) | headless test suite + CI artefact verification | done |
| R25 | Vibecheck scanner/fixes | `.github/workflows/`, `crates/assistant/src/http.rs`, `.gitignore` | CI gates: secret/personal-data scans, scheme validation, toolchain SHA-pin | done |
| R22 | Protected default branch with required status checks | repository settings | state recorded in `docs/qc/project-health.md` | done |
| R23 | Reproducible dependency graph: current `Cargo.lock`, regenerated in CI | `Cargo.lock`, `.github/workflows/lockfile.yml` | lockfile workflow run + freshness check | in progress (D19) |
| R24 | Machine-readable schedule output (--json) for scripts and assistive technology | `cadence-interchange/src/schedule.rs`, CLI `cadence [--json]`, `cadence load <file> --json` | unit tests parsing the document in `schedule.rs`; documented in `docs/usage.md` | done |
| R25 | Crash reporting with consent: local crash log, preview, pre-filled GitHub issue | `cadence-app/src/crash_report.rs` (panic hook), `cadence-ui-egui/src/crash.rs` (preview/URL), GUI **Crash report** and **Report a bug…** | crash module unit tests (title, body, URL encoding); dialog interactive-only; documented in `README.md` and `docs/usage.md` | done |
| R26 | Opt-in update check against GitHub Releases, fail-soft offline, cached | `crates/update-check/src/update_check.rs` (shared suite crate, re-exported as `cadence-ui-egui/src/update_check`), CLI `cadence check-updates`, GUI **Updates** window | version-comparison, malformed-tag and cache-serialisation tests; network path opt-in and interactive; documented in `README.md`, `docs/usage.md`, D22 | done |
| R27 | Programme audit tool: schedule-quality checks over a construction programme | `cadence-core/src/audit.rs` (18 checks), `cadence-core/src/compare.rs` (forensic + baseline comparison), `cadence-interchange/src/audit.rs` + `compare.rs` (`kind: "audit"` / `"comparison"` documents), CLI `cadence audit` + `cadence audit-compare`, GUI **Audit** view (`Ctrl+6`), `engine::schedule_with_minimum_starts` | 39 audit + 10 comparison unit tests + interchange document tests; manual GUI hands-on per release | done |
| R28 | Progress-driven rescheduling: residual work scheduled from a data date, as an explicit engine mode (D24) | `cadence-core/src/engine.rs` (`schedule_with_progress`, `activity_progress`, `ProgressState`, `ActivityProgress`), CLI `cadence reschedule`, GUI **Production** view preview | 16 in-module engine unit tests (progress classification/rounding, complete/in-progress/not-started, successor logic, milestone, empty, cycle, determinism, D15 preservation, mandatory-constraint honouring in progress mode: D10 weekend rounding both passes, pin overrides network logic, pins never move recorded actuals) + 2 `properties.rs` tests (`progress_mode_honours_mandatory_constraints`, `progress_mode_mandatory_constraint_rounding_agrees_between_passes`) | done |
| R29 | Per-assignment resource units and a single resource cost rate (D25) | `cadence-core/src/model.rs` (`Resource::cost_per_unit`, `Activity::assignment_units`, `units_for`/`set_units_for`/`resource_cost`), `engine.rs` (units-aware histogram/conflicts/leveling), `cadence-commands` (`SetAssignmentUnits`, `SetResourceCostRate`), `cadence-persistence` (schema v10), `cadence-interchange` (JSON units/rate), GUI Resources view, report resource cost | model, engine, command, persistence (v9→v10 migration), interchange and report unit tests | done |
| R30 | Lookahead / field planning: rolling window, published snapshots, owner/promise tracking, diary, location clash detection, production tracking | `cadence-core/src/lookahead.rs` (window extraction), `engine.rs` (`capture_lookahead_snapshot`), `model.rs` (`LookaheadSnapshot*`, `DailyNote`, `ProductionEntry`), `clash.rs` (`location_clashes`), `cadence-commands` (`CaptureLookaheadSnapshot`/`RemoveLookaheadSnapshot`/`RestoreLookaheadSnapshot`, `SetActivityOwner`/`SetActivityPromise`, diary/production commands), `cadence-persistence` (schema v5–v8), GUI **Lookahead** (`Ctrl+7`), **Diary** (`Ctrl+8`) and **Production** (`Ctrl+9`) views | window and snapshot unit tests in `lookahead.rs`/`engine.rs`, snapshot command capture/remove/restore undo tests, promise delay-reason validation tests, clash unit tests, persistence snapshot+diary round-trip tests, GUI views | done |
| R31 | Standard MSPDI named calendars and per-activity selections round-trip through `WeekDays`, non-recurring date-level `Exceptions`, and CalendarUID | `cadence-interchange/src/mspdi.rs` import/export, standard-schema fixture, and module documentation | Red run `47621056435`: two expected failures on macOS/Windows; Ubuntu/ARM stopped at formatting. Green run `47623961681`: all required checks green. Recurrence red run `48296213927` (6,943 versus 3 holidays on all four platforms); green run `48298528629`: all required checks green | done |
| R32 | MSPDI WBS string codes and outline hierarchy | Open design recorded in `docs/gaps.md` and CAP-046; JSON remains the lossless WBS path | Red run `47625642805` exposed the lossy numeric node mapping. Green run `47627333796` verifies unsupported WBS no longer blocks scheduling; full preservation remains unimplemented | partial |

When a slice lands, this table and `docs/parity.md` are updated in the same
commit.

## Future expansion (approved 2026-10-27, queued)

The owner approved all three notes on 2026-10-27 (audit tool first). They carry
requirement IDs once their first slice lands; until then they are traceable to
their research note.

| Candidate | Research note | Status |
|---|---|---|
| Programme audit tool (audit a construction programme inside Cadence) | `docs/research/schedule-audit.md` | approved 2026-10-27 — next slice (will become R27) |
| Lookahead / field planning (Aphex-inspired) | `docs/research/aphex-integration.md` | done — R30 |
| Optional AI integration (document understanding, proposals, advice) | `docs/research/ai-integration.md` | approved 2026-10-27 — DONE: foundation (RP-1), HTTP provider backends (RP-2), command-stack wiring, prompt/parser seam landed (2026-11-16/17/18); review panel UI landed (2026-11-27): RP-3 view shell + enabling state, RP-4 request flow + apply-discard, RP-5 AccessKit harness pass; all verified through CI green runs on all supported platforms.
