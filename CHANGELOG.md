# Changelog

All notable changes to Cadence are documented here. The format loosely
follows Keep a Changelog; releases use git tags.

## [0.37.0] - 2026-12-31

### Added
- **Column budget with horizontal-scroll fallback (F-01/F-01b, PR #305)**: the
  table sheds low-priority columns (Float, Critical, Progress, Rem Dur) before
  touching the Activity column; when even minimum widths cannot fit, the table
  switches to a horizontal ScrollArea sized to the full column sum instead of
  collapsing Activity below its 220 px minimum.
- **Full-screen empty-state card (F-03, PR #307)**: on an empty project the
  shell shows an onboarding card with a "Create first activity" CTA; the
  design-QA gate asserts the CTA is fully visible inside the default window.
- **Collapsible, resizable inspector (F-04, PR #307)**: the right inspector
  panel collapses and resizes with remembered state across the session.
- **Design-QA gate (F-24, PR #307)**: kittest evidence job is now a gate -
  layout invariants (labels inside their panel, CTA visibility, realistic
  fixture at 1000x700/1200x800/1920x1080 in Table/Gantt/empty/error/narrow
  states) are asserted against the AccessKit tree via `bounding_box()`;
  reintroducing a layout defect fails CI.

### Changed
- **Gantt origin pad, label fallback, one timescale (v0.37.0 spec
  deliverable 4, audit F-02)**: the timeline now begins with a left pad of
  max(14 days, 48 px) before the project start date, so day-zero bars,
  baseline ghosts and the month band containing the origin are no longer
  clipped by the panel edge; timescale bands are clipped to the pad. Bar
  labels are measured: centred when they fit the bar minus 8 px, placed
  right of the bar in text colour when the row has room, otherwise
  ellipsised with the full name on a tooltip. Exactly one timescale system
  remains: the shared `timescale_bands` helper; the hand-rolled month-label
  loop that overlapped the same header is deleted.
- **Sane defaults + WBS sort (F-05, PR #305)**: WBS default sort and sane
  default settings shipped with the layout budget column work.

### Removed
- **Repository cleanup**: removed process records, completed tickets and
  shipped-version specs, superseded audits and research notes, duplicate
  specs and design-token exports, agent configuration, the token-accounting
  subsystem (scripts, ledger, CI and release gates, in-app metrics), and the
  vendored vibecheck/ponytail pre-release gate. Governance and contributor
  credit folded into `CONTRIBUTING.md`; decision records trimmed to
  `docs/decisions.md`; clean-room record consolidated in
  `docs/clean-room.md`. Git history preserves every removed file.

## [0.36.0] - 2026-12-28

### Added
- **Import data-loss disclosure in the GUI (Gate 5 close-out)**: importing MPX, MSPDI or CSV through the GUI now shows a modal — "Import completed with data loss" — listing the categories the chosen format could not preserve (WBS codes, named calendars, resource cost rates, assignment units, baselines) plus any format-specific notes, using the same plain-language summary the CLI prints to stderr (`LossReport::summarize`). A single Acknowledge button, Enter, or closing the window dismisses the disclosure and records the import in the status bar as "Imported <path> (with data loss)"; acknowledging never rolls the import back. Lossless imports (the native JSON round-trip) stay silent. CLI behaviour is unchanged. Headless coverage: `crates/ui-egui/tests/import_loss_disclosure.rs` (a lossy CSV import raises the disclosure and acknowledging records the import; a lossless JSON import raises nothing). Spec: `docs/specs/v0.36.0-import-loss-disclosure.spec.md`.

## [0.35.0] - 2026-12-28

### Added
- **Resource curves and over-allocation (gate 4, resources half; with this, gate 4 is fully closed)**: `AUDIT-OVERLOAD` (`CheckId::ResourceOverload`, category Resources) fires when summed assigned units exceed a resource's capacity on any (date, resource) pair — each finding carries the measured units, the capacity, the date and a suggested fix (reduce units, re-level, or raise capacity deliberately); tolerance is configurable in `AuditConfig` (default 0). New resource curve report in `crates/core/src/report.rs`: time-phased per-resource usage over the programme window (units assigned per resource and per activity, per working day) with the flat cost bill derived from the D25 rate table, reconciling the sum of daily units against total assigned units and the sum of daily cost against the EVM AC basis for resource-costed activities — tying the resources half to the shipped EVM half. The curve lands as a section in the existing Markdown report (`resource_curve_section`). Reconciled worked example `crates/core/tests/known_resources.rs` (same hand-checked pattern as `known_evm.rs`/`known_schedules.rs`): a two-resource four-activity chain with a by-design one-day overload (finding asserted with measured units and capacity) and an exactly-at-capacity day (no finding), every expected value derived in comments. Gate bookkeeping: `docs/next-steps.md` gate 4 fully closed; `docs/gaps.md` resources/earned-value row updated; ROADMAP current-slice updated; `docs/scheduling-method.md` gains a "Resource capacity" note naming the worked example. Spec: `docs/specs/v0.35.0-resource-curves.spec.md`.

### Security
- Accepted `RUSTSEC-2026-0724` (zbus 5: a D-Bus message with an unknown header field can cut a program off from the bus) in `deny.toml` with the documented no-upgrade-path rationale: zbus 5 is still pulled by `accesskit_unix`/`atspi` (screen-reader support) and `ashpd` (save dialog); the affected crates were merged into zbus 6 and are no longer released standalone, so no safe upgrade exists until those stacks migrate. Re-check on the next accesskit/ashpd bump. (#294)

## [0.34.0] - 2026-12-27

### Added
- **Stated performance budget with measurements (Gate 7)**: `docs/performance-budget.md` records every budget with its fixture, rationale and enforcing test. Four new CI-enforced timing gates over the same 10,000-activity FS-chain fixture as the engine gates: save < 5 s (`save_ten_thousand_activities_stays_fast`), save+load round trip < 10 s (`load_round_trip_ten_thousand_activities_stays_fast`), Markdown report < 5 s (`markdown_report_ten_thousand_activities_stays_fast`), PDF report < 15 s (`pdf_report_ten_thousand_activities_stays_fast`). Budgets catch algorithmic regressions, not runner speed. Gate bookkeeping: `docs/next-steps.md` gate 7 and `docs/gaps.md` Performance row updated. Spec: `docs/specs/v0.34.0-performance-budget.spec.md`.

## [0.33.0] - 2026-12-22

### Changed
- **egui/eframe UI stack migrated 0.36 -> 0.38** (PR #276, supersedes dependabot #265/#266/#268/#269): `egui`, `eframe`, `egui_extras` and `egui_kittest` to 0.38, `egui-phosphor` to 0.15, `jiff` to 1.0; the dead mutable `egui-gantt` git dependency removed. Source updates for the 0.38 API: `Id::new` -> `Id::unique` (4 sites); the queued screenshot event replaced by `ScreenshotCallback` (shared `gantt_capture` field); deprecated `Visuals::striped` -> `Visuals::grid`/`Visuals::table` `.striped`; egui_kittest 0.38 bootstrap-frame missing-glyph panic -> Cadence fonts installed via `with_context_setup` at all four harness sites; egui_extras 0.38 `DatePickerButton` tear-off-calendar emoji (U+1F4C6) is not in the Inter + Phosphor stack -> `show_icon(false)`; egui_kittest 0.38 automatic accessible-name check -> the Diary "Note" field is tied to its label with `Response::labelled_by`. No production scheduling behaviour changes; the app renders identically apart from the date-picker icon.

## [0.32.0] - 2026-12-21

### Added
- **Earned value: worked example reconciled against hand computation (Gate 4, EVM half)**: `crates/core/tests/known_evm.rs` - three reconciled examples over two hand-checked programmes, every expected value derived in comments so the arithmetic is reviewable without running code: (1) a cost-loaded four-activity FS chain reconciling BAC, PV, EV, AC, CV, SV, CPI, SPI, EAC, TCPI and VAC against a mid-programme status date, pinning the planned-value proration window (inclusive of the status date), EV = BAC x percent_complete, EAC = BAC/CPI with BAC fallback, TCPI = (BAC-EV)/(BAC-AC) and VAC = BAC - EAC; (2) per-activity baseline PV proration against the baseline calendar; (3) the `None` conventions - CPI `None` when AC is zero, SPI `None` when PV is zero, EAC falling back to BAC.
- `docs/scheduling-method.md` gains an "Earned value" companion section naming `known_evm.rs` as the reconciled worked example; the existing non-goal wording is intact (the schedule itself still forecasts nothing).

### Changed
- Gate 4 EVM half closed in ROADMAP, gap analysis and next-steps (resource curves remain open).

## [0.31.0] - 2026-12-20

### Added
- **Scheduling correctness: known-schedule worked examples (Gate 2)**: `crates/core/tests/known_schedules.rs` - three hand-checked reference programmes, every expected value derived in comments so the arithmetic is reviewable without running code: (1) an AACE-style 6-activity CPM network with one SS+lag link, one FF link and one negative-lag lead, asserting early/late dates, total and free float for every activity and naming the critical path; (2) a constraint programme where an SNLT milestone and an FNET finish override the forward pass, pinning the D10/D29 rounding rules; (3) a calendar-exception programme with a 5-day week and two holidays, durations in working days.
- `docs/scheduling-method.md` rules now pin the worked example that demonstrates them (same pattern as the v0.30.0 engine-test pinning).

### Changed
- Gate 2 closed in ROADMAP, gap analysis and next-steps.

## [0.30.0] - 2026-12-20

### Added
- **Documentation gate (Gate 10)**: `docs/scheduling-method.md` - forward/backward pass, link types, calendars, float, critical path vs driving chain, constraints and non-goals, each rule naming the engine test that pins it; `docs/file-format.md` - schema version table (v1..v13) with CI drift check, per-format preserved/lossy fields and round-trip guarantees.
- Doc drift test (`crates/persistence/tests/doc_drift.rs`) binding both documents to the implementation.

### Changed
- README, ROADMAP, gap analysis and next-steps refreshed to match shipped state.

### Fixed
- Corrupted match block in `crates/interchange/src/json.rs` repaired with rustfmt sweep and a missing recovery round-trip test (PR #254).

## [0.29.0] — 2026-12-19

### Added
- **Project Integrity: Backup, Recovery & Corrupt-File Handling (Gate 6)**: validation on load rejects non-Cadence SQLite files with clear errors before migration; automatic atomic backup (`.bak`) created on every successful save; CLI `cadence recover <input> <output> [--force]` salvages readable rows from a damaged database into a fresh valid schema; corrupt-file fixture tests for empty, truncated, wrong-format, missing-tables, and FK-violation cases.
- **Pre-release gate: vibecheck and ponytail (D45)** — mandatory `workflow_dispatch` gate run before any tag publish. `pre-release-gate.yml` runs vendored vibecheck scanner (`--fail-on high --strict`) and ponytail audit (TODO/FIXME/XXX/HACK/dbg! zero-tolerance, `todo!()/unimplemented!()` budget 5, `#[allow(dead_code)]` budget 3). `release.yml` blocks tag publish unless a successful gate run is an ancestor of the tag.
- **Vendored vibecheck scanner** — `ribato22/vibecheck` commit 40dbe9e (v1.2.10, MIT) copied to `.github/scripts/vibecheck/` with `Attribution.md`.
- **Ponytail audit script** — deterministic subset: `TODO/FIXME/XXX/HACK` markers, `dbg!` macros, commented-out code zero-tolerance; `todo!()/unimplemented!()` and `#[allow(dead_code)]` budgets.

### Changed
- `load_project` now validates file is valid SQLite, has required Cadence tables, and passes referential integrity checks before schema migration.
- `save_project` creates atomic backup (write temp → rename) after transaction commit; on failure, original file unchanged and no backup created.
- New `PersistenceError` variants: `CorruptFile`, `NotACadenceProject`, `InvalidData` with actionable messages naming file, problem, and suggested action.
- CLI `recover` command takes `<input> <output> [--force]` (was `<file>` for restore-from-backup); `restore-from-backup` retained for `.bak` restoration.
- **D45 recorded in DECISIONS.md** — pre-release gate decision with token metrics injection via `scripts/token-ledger.py` and release notes.

### Tests
- Fixture tests for all validation error paths: empty file, truncated SQLite, wrong format, missing required tables, FK violations.
- Integration test: save → corrupt → recover → load round-trip.
- Test `failed_save_creates_no_backup_and_preserves_original` verifies atomic backup behavior.

### Fixed
- **Pre-release gate YAML parse error** — removed empty `env:` block that made workflow invalid.

### Added
- **Interchange Loss Report at Point of Use (Gate 5: Interchange Trust)**: all four import formats (MPX, MSPDI, JSON, CSV) now return a `LossReport` alongside the parsed `Project`, surfacing exactly what data the source format could not represent. The CLI prints a one-line summary to stderr on every import (`cadence import-<fmt> <in> <out>`).

### Changed
- Import signatures: `import(&str) -> Result<Project>` → `Result<(Project, LossReport)>`.
- `LossReport` struct gains `has_losses()` and `summarize()` methods for ergonomic CLI reporting.

### Tests
- Unit tests for `LossReport` construction and `summarize()` output across all four formats.

## [0.28.0] — 2026-12-19

Backfilled 2026-12-21 from git history and the ROADMAP "interchange loss
reporting" entry (which the ROADMAP labels v0.27.0; no `v0.27.0` tag exists —
the work shipped under the `v0.28.0` tag).

### Added
- **Interchange loss reporting at point of use (Gate 5: Interchange Trust)**: MPX,
  MSPDI, JSON and CSV import functions now return a `LossReport` alongside the
  parsed `Project`, so callers see exactly what data each source format cannot
  preserve. The CLI prints the loss summary to stderr on every import.
- `LossReport` API: `has_losses()`, `LossSummary::empty()`,
  `LossSummary::flag(name)` and `LossSummary::summary()` for listing.

### Changed
- Import signatures: `import(&str) -> Result<Project>` becomes
  `Result<(Project, LossReport)>` across all four formats.

### Tests
- Unit tests for `LossReport` construction, the empty check, flag detection and
  summary listing across all four formats.

## [0.24.0] — 2026-12-15

Backfilled 2026-12-21 from git history and the ROADMAP WBS-4 entry (the ROADMAP
lists this WBS persistence work under v0.23.0; it was tagged `v0.24.0`).

### Added
- **WBS persistence and UI display**: persistence schema v12 adds the WBS
  `external_code` column (migration v11 to v12); the Table view shows a WBS
  column and the Inspector WBS combo shows `code · name`.
- **MSPDI OutlineNumber generation** following the Microsoft Project convention
  (project summary task is implicit OutlineNumber "1", top-level tasks "1.1",
  "1.2", ...), matching the import hierarchy reconstruction.

### Tests
- `wbs_codes_and_hierarchy_round_trip_through_mspdi` verifies WBS codes,
  OutlineNumber and OutlineLevel survive import to export to import with
  byte-identical WBS strings.

## [0.23.0] — 2026-12-15

### Added
- **MSPDI WBS string codes and hierarchy (WBS-4, closes P2 gap)**: persistence schema v12 adds `external_code` column to `wbs_nodes` with migration v11→v12; JSON interchange v2 adds `external_code` field to WBS nodes; Table view adds WBS column showing `code · name`; Inspector WBS combo shows `code · name`; MSPDI reader/writer preserve `Task/WBS`, `Task/OutlineNumber`, `Task/OutlineLevel` with correct MSPDI convention (root implicit "1", children "1.1", "1.2", etc.). CAP-046 updated to `implemented`; gaps.md P2 row removed.
- **WBS column in Activity Table view**: sortable WBS column with `code · name` display, integrated into the existing column chooser and virtualised row rendering.

### Changed
- **OutlineNumber generation**: MSPDI export now follows Microsoft Project convention where the project summary task is implicit OutlineNumber "1" and top-level tasks are "1.1", "1.2", etc., matching the import hierarchy reconstruction.

### Tests
- Added `wbs_codes_and_hierarchy_round_trip_through_mspdi` test verifying WBS codes, OutlineNumber, and OutlineLevel survive import → export → import with byte-identical WBS strings.

## [0.22.0] — 2026-12-13

## [0.21.0] — 2026-12-02

### Added
- **Time-phased resource cost rate tables and per-assignment cost overrides**: resources can have dated `RatePeriod` entries defining time-varying cost per unit, and activities can override the cost for individual assignments. The rate table editor is available in the Resources inspector, and cost overrides appear in the activity inspector. The report shows phased costs for scheduled activities. Schema v11 adds `resource_rate_periods` table and nullable `cost_override` column on assignments; JSON interchange v5 adds `rate_periods` array and `cost_overrides` sparse object.

### Tests
- Added AccessKit assertions for the rate table editor and cost override fields.

## [0.20.0] — 2026-11-30

### Added
- **GUI-006 toast notifications**: types, lifecycle (`set_toast`, `maybe_clear_toasts`), UI rendering, undo integration on deletes; stack capped at `MAX_TOASTS = 4` (oldest retires first), unique `next_toast_id`, persistent toasts for errors/warnings.
- **GUI-007 longest path / driving-chain toggle**: `show_driving_chain` field persisted in `GlobalSettings` (serde default false); Gantt toolbar checkbox; driving-chain computation by backward traversal from terminal activities using `LinkType` driving semantics; rendered as accent fill + heavier accent stroke (critical stays red).
- **GUI-008 empty/loading/error states**: centered heading + explanation + CTA button across Table/Gantt/Resources/Baselines/Calendars/Lookahead/Diary/Production; inline validation for assignment units and production percent; skeleton loading for update status; filter-empty state shows "Clear filter" CTA.
- **Vibecheck fixes**: `HttpProvider::from_config` now refuses `http://` for keyed providers (allows localhost/127.0.0.1/`*.local`); `dtolnay/rust-toolchain` SHA-pinned `df2a88e9fe4098bad09cb42c3dec7187f15861fc` in all 15 steps (7 files); `.gitignore` gained `.env`, `.env.*`, `!.env.example`; `shown_at` field removed from `ActiveToast`.
- **Lockfile regenerated** for 0.20.0 minor bump (`GlobalSettings.show_driving_chain` field + semver precedent).

### Fixed
- **Duplicate command_palette module and open_dialog removed** — dead `level_resources` eliminated, missing brace in `impl CadenceApp` repaired, `create_activity_requested` flag added.

## [0.19.0] — 2026-11-28

### Added
- **Project settings persistence (RP-2)** — per-project preferences (workweek, resource capacity and cost rates, baseline auto-capture, EVM display, calendar settings) persisted in the project file's `project_settings` table and restored on open; app-wide preferences (theme, density, shortcuts, assistant configuration) stored in a local JSON settings file, with the assistant API key redacted in serde and never persisted.
- **EVM EAC/BAC/TCPI/VAC metrics** — 8 unit tests verifying existing implementation in `crates/core/tests/evm_tests.rs` (resolves P1 gap from `docs/gaps.md` CAP-029).
- **Assistant review panel RP-3** — view shell + enabling state with headless test seams (`set_assistant_config`, `set_assistant_proposal`) and AccessKit assertion test in `crates/ui-egui/tests/a11y_harness.rs` (resolves P1 gap from `docs/gaps.md` CAP-056..061 RP-3).
- **Assistant review panel RP-4** — request flow + review rendering + apply/discard in `crates/ui-egui`: text input + submit button, background provider call, spinner/waiting state, enable/disable logic. Resolves P1 gap from `docs/gaps.md` CAP-056..061 RP-4.
- **Assistant review panel RP-5** — keyboard + AccessKit harness pass in `crates/ui-egui/tests/a11y_harness.rs`: named-input check across all three states and request state reachability. Resolves P1 gap from `docs/gaps.md` CAP-056..061 RP-5.
- **Ubuntu lavapipe CI job** — rendered-evidence pipeline phase 2b with 3-retry loop for SIGSEGV flake handling per guide §M.5 (advances `docs/gaps.md` issue #163).

### Fixed
- **Lossless design-token serde** — colours now serialize as `#RRGGBBAA` (reads the older 6-digit form) and elevation shadows are included instead of skipped, so a serde roundtrip of the token set is exact; previously alpha was dropped (a semi-transparent scrim came back opaque) and shadows were lost.
- **Project drops `Eq`** — the new settings fields hold `f32` values, making `Project: Eq` unsatisfiable; the derive was removed with an explanatory comment and the workspace bumped 0.18.3 → 0.19.0 for the breaking field additions (D41).

## [0.18.3] — 2026-11-25

Backfilled 2026-12-21 from git history.

### Changed
- Workspace version bump to 0.18.3 (the only commit in this tag; a release
  bookkeeping cut following v0.18.2).

## [0.18.2] — 2026-11-25

Backfilled 2026-12-21 from git history (the GitHub release body for this tag is
empty because of the release-notes awk bug fixed in PR #273).

### Added
- **EVM extended-metric tests**: test coverage for EAC/BAC/TCPI/VAC on top of
  the v0.16.0 extended metrics.
- **Assistant review panel RP-3** seams and test.
- **lavapipe CI job** for software-GL rendering in CI.

## [0.18.1] — 2026-11-24

### Fixed
- **Windows release build** — skip token ledger script on Windows runner (bash script incompatible).
- **Token ledger consistency** — fix date mismatch between docs/tokens.md and docs/tokens.json.

## [0.18.0] — 2026-11-21

### Changed
- **egui/eframe stack upgraded from 0.35 to 0.36** — includes improved Wayland support, bug fixes, and performance improvements.
- **New update-check crate** — dedicated `cadence-update-check` crate for GitHub Releases checking functionality.
- **Phosphor fonts added** — bundled Phosphor icon font for professional iconography across the UI.
- **README screenshots captured** — phase-2b evidence pipeline generated PNG screenshots for table, Gantt, empty states, error dialogs, and narrow window layouts.

### Fixed
- Window now starts at 1200x800 to prevent Wayland scaling issues with single-letter widget display.

## [0.17.1] — 2026-11-21

### Fixed
- Window now starts at 1200x800 instead of relying on the minimum inner size, preventing Wayland scaling issues where widgets displayed only single letters or incorrect rendering sizes.

### Fixed
- Window now starts at 1200x800 instead of relying on the minimum inner size, preventing Wayland scaling issues where widgets displayed only single letters or incorrect rendering sizes.

## [0.17.0] — 2026-11-21

### Changed
- **Two-tier view switcher.** The flat 10-tab strip is replaced by three core
  tabs (Table, Gantt, Resources) plus a grouped "More views" menu (Plan &
  time: Baselines, Calendars; Progress & site: Lookahead, Diary, Production;
  Quality & assist: Audit, Assistant). When a specialist view is active, its
  name becomes the visible menu label, so the current location is always
  shown. All Ctrl+1…Ctrl+9 shortcuts are unchanged. The View menu, the tab
  strip and the More-views menu all render from one `VIEW_META` table.
- **Menu bar simplified.** The Window menu is removed: the theme toggle lives
  in the View menu, the split-Gantt toggle is a checkbox in the Table filter
  row, and the Columns chooser moved from the global chrome into the Table
  filter row (view-scoped controls belong in their views). The duplicate
  File ▸ Exit item is gone (Close remains). Menu titles drop their icons;
  menu items keep their shortcut hints.
- **Quick-access cluster.** New activity is the one primary-styled button;
  Undo/Redo sit beside it as ghost buttons with the shortcut hints in their
  tooltips instead of their labels. The version button left the toolbar; the
  version is now a subtle bottom-right status-bar label that still opens the
  release notes (suite standard §12.1).
- **Status bar rebuilt.** Left: the transient status message with a severity
  glyph (state never rides on colour alone) or "Ready". Middle: plain-language
  schedule facts (range, activity count, critical count) plus SPI/CPI when a
  baseline is active — the seven-abbreviation EVM string is gone (the full
  breakdown remains in the Baselines view). Right: save state, the Shortcuts
  button, and the version. The duplicate zoom readout and the misplaced
  trailing separator are removed.
- **Tab styling.** Unselected tabs no longer wear a critical-red hairline
  (semantic colour misuse); tabs now use the shared chrome kit — selected:
  accent-tinted fill, strong text, accent hairline; idle: transparent with
  muted text. The Lookahead/Assistant shared-icon defect is fixed (binoculars
  vs chat).
- **Chrome button kit.** `design::chrome::{primary, ghost, tab}` centralise
  chrome button styling on the design tokens (`ACCENT_ON` added for text on
  accent fills); the shell no longer hand-rolls fills and strokes.

### Fixed
- CI: the 2026-11-20 Gantt/menu commits left `main` red (formatting, a
  missing `cadence-interchange` dependency in `ui-egui`, dead bindings, a
  clone-on-Copy, an unused-import set and an orphaned method). All repaired;
  the Edit menu now routes Delete through `delete_selected_activity`.
- Import/export dialogs are wired end-to-end (File ▸ Import…/Export…), backed
  by `cadence-interchange` (json/mspdi/mpx/csv in; json/mspdi/csv out).

## [0.16.2] — 2026-11-20

Backfilled 2026-12-21 from git history.

### Added
- **Gantt visualisation and menu discoverability**: Gantt rendering
  improvements and menu affordances so features are easier to find.

## [0.16.1] — 2026-11-20

### Fixed
- Evidence pipeline: fix egui_kittest feature (eframe instead of winit) for phase 2b rendered evidence pipeline
- CI: add lavapipe (mesa-vulkan-drivers) installation for rendered evidence job

### Added
- EVM extended metrics: EAC (estimate at completion), TCPI (to-complete performance index), VAC (variance at completion) computed from existing BAC/EV/AC inputs
- MSPDI import now supports WBS codes (Task/WBS element) and named calendars
- MSPDI export includes WBS codes
- New `CalendarSet` import from MSPDI `<Project><Calendars>` with weekly pattern and holidays

### Gantt Visualizations (V5-V8)
- Improved non-working day shading visibility: opacity increased from 30% to 45%
- Added status date dotted line indicator in Gantt (separate from today line)
- Added constraint markers for MustStartOn/MustFinishOn constraints:
  - Dashed vertical lines at constrained dates
  - Diamond markers to indicate constraint position

### Menu System Overhaul (V9)
- Reorganized File menu with comprehensive file operations
- Added: New project, Import, Export
- Reorganized Edit menu
- Added: Duplicate activity (placeholder with guidance), Delete activity, Break link
- Added helper methods for new menu actions

### Changed
- Extended `EvmMetrics` with three new result fields
- Updated project-level EVM metrics aggregation in `engine.rs`
- Updated MSPDI documentation comment to include WBS and Calendars elements
- Added `status_date` color field to design palette

### Fixed
- Zero-denominator conventions for TCPI (BAC == AC) and EAC fallback (CPI undefined)
- Test assertions for standard calendar working days (6 days for 1111110, 7 days for 1111111)

## [0.16.0] — 2026-11-20

Backfilled 2026-12-21 from the GitHub release body for this tag (predates the
release-notes awk bug, so its body is intact).

### Added
- **EVM extended metrics**: EAC (estimate at completion), TCPI (to-complete
  performance index) and VAC (variance at completion) computed from the existing
  BAC/EV/AC inputs.
- **MSPDI import** now supports WBS codes (Task/WBS element) and named calendars;
  MSPDI export includes WBS codes.
- New `CalendarSet` import from MSPDI `<Project><Calendars>` with weekly pattern
  and holidays.

### Changed
- Extended `EvmMetrics` with three new result fields; updated project-level EVM
  metrics aggregation in `engine.rs`; updated the MSPDI documentation comment to
  include WBS and Calendars elements.

### Fixed
- Zero-denominator conventions for TCPI (BAC == AC) and EAC fallback (CPI
  undefined).
- Test assertions for standard-calendar working days (6 days for `1111110`,
  7 days for `1111111`).

## [0.15.0] — 2026-11-19

### Added
- Measured token ledger with two-tier attribution (guide §24; D34 + D36):
  `scripts/token-ledger.py` aggregates real per-session token usage from the
  local OpenCode records into `docs/tokens.md` (per-release table) and
  `docs/tokens.json` (the app reader's data, shape preserved), bucketed by
  release-tag date. Tier A attributes sessions by path (the checkout, its
  `cadence-*` worktrees and the store's opencode-managed worktree
  directories) — the strict floor: 6,790,816 tokens. Tier A+B adds the
  parent-chain closure — every ancestor orchestrator and descendant
  subagent of a direct session — as the headline total: 1,711,676,910
  tokens across 12 attributed sessions (the two multi-repo orchestrator
  sessions carry 1.70B of it; an orchestrator that touched several
  repositories attributes wholly to Cadence, an accepted conservative
  over-attribution — the direct column is the strict lower bound). CI
  validates that the two committed files stay mutually consistent,
  including the new Direct column and the unreleased-cycle totals — it
  never computes the numbers itself. The old D34 figure was a measured
  floor that excluded all home-directory orchestrator sessions; the
  two-tier ledger is the accurate parent-chain mapping, with both bounds
  reported honestly. Privacy constraints unchanged: numeric usage columns
  and path/timestamp/ID metadata only (the opaque `parent_id` links are
  used solely for attribution); conversation content is never read.
- Optional AI assistant, command-stack wiring: `map_proposal_to_commands`
  turns an already-validated `Proposal` into the ordinary undoable
  `cadence-commands` values — create-activity, finish-to-start relationship
  with no lag, set-duration, and set-progress (percent converted to the
  command layer's basis points at this one boundary). A proposal that fails
  validation maps to an error and never a partial command list, so an
  accepted suggestion now applies, undoes and redoes exactly like a manual
  edit. Pure, headless, fully tested against the real command stack.
- Optional AI assistant, HTTP backends: `cadence-assistant` now speaks to
  real providers behind the same `AssistantProvider` seam — OpenAI
  chat-completions (and OpenAI-compatible servers such as LM Studio or vLLM
  via a configurable server address), Anthropic Messages, a locally hosted
  Ollama (no API key needed, streaming off), and Google Gemini. A keyless
  OpenAI-compatible server needs no API key either. Requests are
  built and responses parsed by headless, socket-free pure functions;
  transport errors map to plain-language failures (refused vs. retryable)
  that never echo request material. The assistant remains off by default and
  only ever calls a provider in response to an explicit user action.
- Optional AI assistant, prompt + parser seam (review panel RP-1):
  `build_proposal_prompt` builds the minimal working prompt from the live
  project — a compact snapshot (project name, start date, per-activity
  id/name/duration/percent, relationships) hard-capped at 500 activities
  with an explicit truncation notice, the planner's request verbatim, the
  four typed change variants with their exact field names, the validation
  rules, and the one-JSON-object output contract. `parse_proposal_response`
  turns a model completion back into a reviewable `Proposal`, accepting the
  bare JSON object or the same object inside one markdown code fence and
  rejecting everything else as `MalformedOutput` with a plain-language
  detail that never echoes the body. Prose in a completion is never
  interpreted — the typed-change schema, the review gate and command
  validation are the injection defence. Pure, headless, fully tested.
- Optional AI assistant, settings storage (review panel RP-2):
  `cadence-assistant` now persists its off-by-default configuration to a
  platform settings file (`<config dir>/cadence/assistant-settings.json` —
  the XDG config directory or HOME on Linux, APPDATA on Windows,
  HOME/Library/Application Support on macOS; a hand-rolled lookup, no new
  dependency). `store_settings` drops the API key before writing — the key
  is session-only, honouring `SecretKey`'s `"<redacted>"` serialiser
  invariant, so a settings file provably cannot round-trip a key.
  `load_settings` never fails the caller: a missing, unreadable or
  unparseable file yields the default (off) configuration. The review
  panel's shell wiring (RP-3) consumes these functions.
- OpenCode workflow command definitions (guide §5.6.3) under
  `.opencode/command/`: `/grill-me` (read-only interrogation), `/to-spec`,
  `/to-tickets`, `/tdd` (red/green/refactor, every phase verified through
  `ci.sh` with a recorded red-run ID), `/implement` (single-ticket session;
  commit via ci.sh; merge via `ci.sh merge`), `/implement-spec` (worktree
  isolation; sub-agents obey the no-local-builds rule) and `/code-review`
  (read-only, four axes: architectural, tactical, clean-room, secrets).
  Each file states its purpose, invocation and binding rules, and points at
  the §5.6.5 reconciliation table so no command file can bypass the guide's
  rules (D32). Also added `docs/reference/index.md`, the §5.7.2
  documentation pre-loading index for agent teams, regenerated when the
  docs tree changes.
- Release-artefact signing: the release workflow signs `SHA256SUMS.txt` with
  minisign and attaches the signature as `SHA256SUMS.txt.minisig` before the
  release is published (a missing signing key fails the release rather than
  publishing unsigned, and the fresh signature is verified on the runner
  before upload). The signing keypair is generated on the GitHub Actions
  runner by a new hand-triggered `Signing key rotation` workflow and exists
  only as repository secrets — never on a developer machine. Mechanism,
  public key and rotation procedure in `docs/update-signing.md` (D33).


### Changed
- `AssistantConfig` gains `model` and `base_url` (both with serde defaults,
  so settings saved by 0.14.0 still load). A model is now required before the
  assistant counts as configured, a local Ollama no longer needs an API key,
  and an OpenAI-compatible server requires its own address. Workspace version
  0.14.0 → 0.15.0 (public-struct field additions; semver check).

## [0.14.0] — 2026-11-16

### Added
- Optional AI assistant, foundation slice: a new `cadence-assistant` crate
  (off by default, bring-your-own-key). It defines the provider seam
  (`AssistantProvider` with a deterministic mock for tests and a fail-closed
  no-op), typed `ProposedChange` suggestions each carrying a rationale, and
  `Proposal::validate`, which checks every proposal against the live project
  — unknown activities, progress above 100, self- and duplicate
  relationships, blank names, and zero durations (reserved for milestones,
  which the assistant must not create). The API key is wrapped in a
  `SecretKey` that never appears in `Debug` or serialised output. No network
  code ships in this slice; provider backends, command-stack wiring and the
  review panel are the next slices.
- Programme audit: four new schedule-quality checks — `AUDIT-UNNECESSARY`
  (hard date constraint on a non-critical activity), `AUDIT-LONGLAG`
  (relationship lag above the configurable threshold, default 5 working
  days), `AUDIT-REDUNDANT` (a successor reachable by more than one path from
  one predecessor) and `AUDIT-OOS` (progress recorded while a
  finish-to-start predecessor is unfinished). The audit tool now runs 18
  checks.

### Changed
- Workspace version 0.13.0 → 0.14.0: the new check ids and the
  `AuditConfig.long_lag_days` field are public-API additions that break
  exhaustive construction (semver check).
- Dependency: `rfd` 0.17.2 → 0.18.0 (file-dialog backend; all 18 required
  checks green, evidence re-rendered).

## [0.12.1] — 2026-11-07

### Changed
- Shell overhaul: the top bar is now three visually distinct zones — a
  **File / Edit / View / Window / Help** menu bar, the view-tab strip, and a
  tool cluster — and the status message lives only in the bottom status bar.
- Menu taxonomy: a new **Window** menu owns the theme toggle and the
  split-Gantt switch; the **View** menu is pure view switching (radio items
  mirroring `Ctrl+1`–`Ctrl+9`); the **File** menu gains **Close (Ctrl+W)**,
  **Exit**, and a **Recent files** list of the ten most recent projects.
- Toolbar polish: focus rings on the tabs and Undo/Redo, an accent-tinted
  primary style for Undo/Redo, a zoom slider in the status bar, and a shared
  8 px horizontal / 4 px vertical spacing grid. (Correction: the focus rings
  were not shipped in 0.12.1 — they exist only on an unmerged branch and are
  tracked for a future release; shipped in the 0.13.0 release.)
- The activity inspector groups its fields under accent **section headers**
  (Basic info, Calendar, Field planning, Progress, Relationships).
- The row context menu gains **Show in Gantt** and **Add to selection**.
- The F1 shortcuts window documents `Ctrl+W`, the multi-selection gestures and
  `Escape`; the release-notes window carries the current release's notes.

### Fixed
- `Ctrl+W` is now bound (it was advertised in the menu but did nothing).
- The release-notes dialog no longer prints the placeholder text with its
  spaces collapsed into long runs.

### Docs
- Reconciled the records with `guide.md` §12.1 and §II.20.4: the addendum is
  archived (guide is the single source of truth), the land-on-`main`-via-PR
  rule is recorded in the agent instructions, and the suite standards are
  adopted in `DECISIONS.md` D27 with the open deviations tracked in
  `ROADMAP.md`. Added the `docs/tokens.json` ledger seed.

## [0.26.0] — 2026-12-18

### Added
- **Remaining duration in Activity model (Progress workflow gate)** — `remaining_duration: Option<u32>` field added to `Activity` struct in `cadence-core`, stored in working days. Schema v13 adds `remaining_duration` column to `activities` table with migration v12→v13; JSON interchange v8 adds `remaining_duration` field; MSPDI export/import maps `<RemainingDuration>` (tenths of minutes); MPX export/import includes remaining duration; CSV export/import adds remaining duration column. All four interchange formats round-trip preserve `Some(u32)` and `None` values.
- **SetActivityRemainingDuration command** — undoable command to update remaining duration, calls `clear_schedule()` on apply and undo.
- **Activity Table inline editor for Remaining Duration** — new "Rem Dur" column (hidden by default, shown via column chooser) with inline `TextEdit::singleline` editor; displays `—` for `None`, number for `Some(u32)`; accepts empty (clears) or positive integers; Escape cancels and restores original value; edits go through command stack (undoable).

### Tests
- Model and command unit tests: construction, `clear_schedule()` preservation, apply/undo.
- Persistence migration v12→v13 and round-trip (load v12 fixture → save → reload with `None`, create with `Some(3)` → save → load).
- JSON interchange v8 round-trip for `Some` and `None`.
- MSPDI round-trip preserving remaining duration.
- MPX round-trip preserving remaining duration.
- CSV round-trip preserving remaining duration.
- UI kittest: valid integer commits through command stack; invalid input leaves activity unchanged with message; Escape cancels; column appears in column chooser.

## [0.25.0] — 2026-12-18

### Added
- **Settings persistence** — theme, density, high-contrast and assistant config survive restart (reads/writes `GlobalSettings` from config directory; `CadenceApp::with_path` no longer hard-codes defaults).
- **Inline table editing completion** — percent-complete, Start and Finish editable in Activity Table; invalid values rejected with visible error message instead of silent drop. Tab/Shift+Tab navigation between cells; Escape cancels; edits go through command stack (undoable).
- **Assistant review panel — partial apply** — per-change selection checkboxes and before/after rendering for proposed changes (RP-4 requirement). Apply-selected-only through command stack; whole-proposal refusal on any validation failure; one undo restores programme.
- **Radius variety (P3)** — 4-token semantic radius scale (sharp 0–2px, subtle 4px, soft 8px, rounded 12–16px pill) added to `RadiusSet` in `crates/ui-egui/src/design_tokens.rs`; legacy radii preserved for backward compatibility.
- **Balanced headlines (P3)** — manual line-break review applied to multi-line headings in window titles, view labels and command-palette sections across all themes.

### Tests
- AccessKit assertions for new inline editors and review panel controls.
- Headless tests: valid percent commits through command stack; invalid percent leaves activity unchanged and sets message; date parsing validation; settings round-trip through file; partially selected proposal applies only selected changes; one undo restores programme.

## [0.13.0] — 2026-11-15

### Added
- Keyboard focus indication (S2-1/S3-12): every keyboard-focused widget shows
  a visible ring — a contrast-tested `focus_ring` palette token applied to
  egui's focused/active widget stroke, asserted at ≥ 3:1 against both themes'
  panel backgrounds by the accessibility tests.
- Iconography (V1/V16): Phosphor Icons (MIT, via `egui-phosphor`) on the menu
  bar, view tabs, tool cluster and inspector section headers, each beside its
  text label so meaning is never icon-only. Font and licence in
  `ATTRIBUTION.md`.
- Calendar date picker (V12): `egui_extras::DatePickerButton` beside every
  editable date field, which stays typeable (`YYYY-MM-DD`) with the inline
  invalid-date hint. The 0.35 button works on `jiff::civil::Date`; a small
  `jiff` dependency is added and dates convert to/from `time::Date` at the field
  boundary (D28).
- WBS expand/collapse (V7): `+`/`-` toggles in the outline's first column; a
  collapsed node hides its descendants in both the table and the Gantt. UI-only
  state, no project mutation.
- Drag-to-move / resize Gantt bars (V8): a hit-tested drag issues the undoable
  `RescheduleActivity` command; bars pinned by a mandatory constraint are
  refused with a status message.
- Progress and status-date lines (V8) on the Gantt chart.
- Mandatory constraints: `Constraint::MustStartOn` / `MustFinishOn` in the model
  and engine (pinning early and late dates, so total float is zero), MSPDI
  import/export codes 8/9, the undoable `SetMandatoryConstraint` command with
  tests, and an eight-kind constraint combo in the inspector.
- Activity inspector **Location** and **WBS** fields (S2-9): a Location text
  field (committing `SetActivityLocation`, empty clears it) and a WBS picker
  (flattened tree, "None" to unassign, committing `AssignActivityWbs`) — the
  commands existed but were previously unreachable from the UI, and the
  Lookahead clash panel's "Set a location in the inspector" advice now has a
  field to point at.

### Changed
- Two-tier Gantt timescale (V6): the header is drawn from the shared
  `cadence_core::engine::timescale_bands` helper — a coarse
  (month/quarter/year) band over a fine (day/week) band — replacing the earlier
  inline tick loop.
- Reconciled with `guide.md` 2026-11-09: adopted **II.30** (Rust GUI/UX — stack
  matching, tokens, a11y-as-code, evidence) in D28 and recorded the GUI stack in
  `docs/design/gui-stack.md`.
- Token discipline (II.30.6): the remaining raw colour constructs outside the
  theme module — the accent colour, the variance colours, the hairlines and
  the alpha helper — are centralized into `crates/ui-egui/src/design.rs`, and
  CI enforces the rule with a **Token discipline (raw colours)** grep gate on
  the ubuntu Verify job (raw colour literals outside the theme module fail
  the build).
- The Diary note form's activity field is a picker ("None" plus `id — name`
  entries) instead of a raw numeric id, matching the Production view; notes can
  still be written unlinked (S2-10).
- The lookahead "new in window" comparison precomputes a set of snapshot
  activity ids, so the per-frame check is O(1) instead of an O(n×m) scan
  (S2-12).
- Deleting a calendar asks for confirmation ("Delete calendar? This can be
  undone.", Delete/Cancel, Escape cancels) like every other destructive
  action; a calendar that is still in use is refused as before (S2-18).
- The crash-report preview borrows the log instead of cloning it every frame
  (S3-4).
- The disabled **Print Gantt…** button explains why on hover: switch to the
  Gantt view to print the chart (S3-15).
- Every editable date field now shares the `date_field` helper — typeable
  field, DatePickerButton and the inline invalid-date hint; the last four
  raw inputs (inspector constraint date, actual start, actual finish,
  reschedule status date) switched over (S2-4).
- All remaining visible-label fields and every dropdown carry AccessKit
  `labelled_by` labels; `date_field` labels its own field (S2-20).
- The **Columns** chooser and the Window-menu split-Gantt toggle are disabled
  outside the Table view and explain why on hover — both only affect the
  table (S3-9).
- The Table and Gantt inspectors' empty states use the app's standard dimmed
  empty-state style with actionable copy (S3-11).
- Diary notes linked to an activity render a click-through link that selects
  the activity, switches to the Table view and scrolls to it, mirroring the
  Lookahead clash panel's jump (S3-13/S3-14).
- The Gantt shows an empty state naming how to add the first activity instead
  of a blank canvas, and the Production view distinguishes "no activities
  yet" from "nothing recorded yet".
- The percent-complete field's hover text states its range: "Percent
  complete, from 0 to 100." (S3-10).
- The stale "Ctrl+1..5" shortcut copy in `docs/parity.md` is corrected to
  `Ctrl+1`–`Ctrl+9`, matching `ACCESSIBILITY.md` (S3-6 residual; historical
  docs keep their dated text as records).
- README screenshot placeholders (broken `docs/assets/*.png` links) removed
  pending the II.30.8 evidence pipeline.
- Character coverage documented: bundled fonts cover Latin/Greek/Cyrillic;
  other scripts render replacement boxes (see `ACCESSIBILITY.md`, "Text and
  character coverage").
- The UI shell is now headless-renderable: the whole UI body moved from the
  `eframe::App::ui` trait impl into a public inherent method
  `CadenceApp::render(&mut self, ui: &mut Ui)` (the eframe impl delegates),
  removing the blocker that headless rendering needed a fabricable
  `eframe::Frame`. A smoke test (`headless_render_tests`) drives the shell with
  a bare `egui::Context` across every view mode, both themes and two passes,
  asserting it paints — no GPU, no new dependency, runs in the normal test
  suite on all four platforms. Groundwork for the guide II.30 rendered-evidence
  pipeline (kittest AccessKit assertions next, then rendered PNG artefacts).

### Fixed
- Opening a project file no longer silently discards unsaved changes
  (2026-11-07 audit F1): File ▸ Open…, Ctrl+O and the recent-files list route
  through the Save / Discard / Cancel dialog when the project is dirty, and the
  window cannot be closed behind that dialog while edits remain.
- Opening a project clears the previous project's selection and transient edit
  state (F5): a stale multi-selection can no longer pre-arm "Delete N selected"
  for rows the user never picked, and leftover diary, lag, link-form, leveling
  and reschedule-preview state no longer survives the switch.
- The per-resource assignment-units field is editable again (F2): the buffer is
  no longer overwritten from the model while the field is focused, so
  `SetAssignmentUnits` can actually fire; invalid input is reported instead of
  being silently ignored.
- Production ▸ Record reports rejected commands (F3), and Diary ▸ Add note
  distinguishes a blank activity id from a non-numeric one (F4), surfacing the
  command's own error text instead of blaming the note content.
- Dialog keyboard: global shortcuts are gated behind modals, Escape dismisses
  the front dialog, Enter confirms primary actions (F13).
- Release-notes dialog now reads token metrics from `docs/tokens.json`, corrects
  zoom-slider claim, spaces, and recent-files wording (F18).
- Update dialog no longer shows duplicate "Update now" button (F15).
- Crash dialog shows honest empty state, caps issue-URL size, and clears log
  only after dismissal (F16).
- Split-Gantt toggle shows resize hint (F21).
- Confirm deletes for resources, baselines, diary notes and production entries
  (F22): each destructive delete now routes through a confirm dialog with
  Escape/Cancel/Enter support and frozen selection ids.
- Non-working day shading on the Gantt canvas (V5): weekends and holidays are
  shaded from the assigned calendar, giving the chart its professional texture.
- Token colours on canvas and grids (V9/F12): all `Color32::YELLOW/GRAY/WHITE`
  literals replaced with `design::palette` tokens; `variance_color` fallback
  uses the grid token.
- Monospace numerics in every grid (V10/F20): dates, durations, counts, costs
  and performance indices render in Inter tabular figures across Resources,
  Baselines, Calendars, Diary and Production views.
- Status bar wraps instead of clipping (V2/F14): `horizontal_wrapped` layout
  with a zoom tooltip showing the Gantt percentage and Ctrl+wheel hint.
- Mandatory-constraint rounding (D29): `MustFinishOn` on a non-working day
  now rounds backward in both the early and the late pass (previously the
  early pass rounded forward, which could leave phantom float); mandatory
  constraints are now property-tested — `MustStartOn`/`MustFinishOn` added
  to the constraint property strategy — with a weekend-bound regression
  test.
- Progress-driven scheduling now honours `MustStartOn`/`MustFinishOn` for
  not-started activities too, with the same D10 rounding and zero float as
  the plain schedule; recorded actual dates are never moved by a pin
  (complete work keeps its actuals, in-progress work resumes from the data
  date). Adds four engine unit tests, a `progress_mode_honours_mandatory_constraints`
  property test and a deterministic weekend regression in `properties.rs`.
- The Gantt week-grid loop breaks instead of spinning forever on a calendar
  with zero working weekdays (S3-5).
- Ctrl+wheel over the Gantt zooms the timeline instead of doing nothing
  (S2-16): egui's global zoom modifier is disabled (`zoom_modifier = NONE`),
  so the chart's own handler receives the wheel. `Ctrl`+`+`/`-`/`0` no longer
  double-apply the GUI zoom as well, because Cadence's Gantt zoom handlers are
  the only zoom.
- The window title is only re-sent to the OS when it changes (previously the
  title command was sent every frame, requesting a repaint each time).
- The CodeQL workflow's init and analyze actions are bumped together to
  v4.39.3: the split Dependabot bumps (#124/#125) each broke the action's
  required pairing, so the pair is updated as one change.
- Six toolbar/tab/inspector icons (folder, eye, info, undo, redo, chart-bar)
  previously rendered as wrong letterform glyphs because the text face shadowed
  the icon font; the Phosphor face now precedes Inter in the font chain
  (S3-19).
- The production percent field reports out-of-range values ("Percent out of
  range.") instead of risking an overflow panic.
- The WBS picker reports rejected assignments instead of silently desyncing its
  buffer.

## [0.12.0] — 2026-11-07

### Added
- Table multi-selection (S2-5): ctrl/cmd-click toggles a row and shift-click
  selects the range from the anchor row; Escape drops the extra rows. A
  **Delete N selected** action in the inspector removes the whole set through
  the new atomic `DeleteActivities` command — one undo step restores the lot,
  relationships included.

## [0.11.0] — 2026-11-06

### Added
- Workbench UI polish: the status bar now shows the critical-activity count,
  the most recent baseline's earned-value metrics (`PV EV AC SV CV SPI CPI`) or
  `No baseline`, a save indicator that reads as a word (`✓ saved` /
  `● unsaved`), and the zoom level; every primary toolbar action carries a hover
  tooltip naming its shortcut; and the active sort column renders in the accent
  colour with its order in the tooltip. Metrics are recomputed on edit and
  undo/redo, not per frame, so the table and Gantt hot paths are unchanged.
- Gantt legibility: a 2 px today line with a shape marker at the top, and signed
  dependency lag labels (`+2d` / `-1d`) drawn on a small badge so they stay
  readable over the grid.
- Empty states: the Table, Baselines, Published snapshots and Diary views each
  state what the empty surface is for and the one action that fills it, in the
  product's own voice.
- Discoverability: an **F1: shortcuts** control in the status bar opens the
  keyboard reference from anywhere (`docs/design/ui-polish-audit.md`).
- Menu bar (S2-1): File/Edit/View/Help menus carry the primary actions, the
  view tabs move into a compact strip, and the status message lives only in
  the bottom bar.
- Table filter (S2-5): a filter field narrows the rows by activity name
  (case-insensitive) and a **Critical only** toggle shows just the critical
  path, with a `shown of total` counter while either is active. The filter
  never leaks into the Gantt or the Resources dictionary.
- Relationship type editing (S2-8): the inspector's relationship section now
  offers a type combo (FS/SS/FF/SF) issuing the new undoable
  `SetRelationshipType` command, alongside the existing lag editor and the
  confirmed delete.
- Diary note editing (S2-10): every note gains an **Edit** action that loads
  the text into the editor and saves through the undoable `UpdateDailyNote`
  command, so a note can be corrected after it was written.
- Row context menu (S1-1c): right-clicking a table row offers New below,
  Duplicate and Delete.
- Date fields (S2-4): every `YYYY-MM-DD` entry in the GUI goes through one
  helper that validates inline, so parse errors appear next to the field.
  (Correction, 2026-11-11 audit: partial — the helper covers 5 sites; the
  inspector constraint date, actual start, actual finish and reschedule
  status date fields are still raw text. Fixed in Unreleased.)
- Inspector completeness (S2-9): the activity inspector now carries the
  Location and WBS fields, which the model and commands already supported.
  (Correction, 2026-11-11 audit: this did not ship — the
  `SetActivityLocation`/`AssignActivityWbs` commands exist but have no UI
  usage. Fixed in Unreleased.)
- Update awareness: the window title carries the app version, and the app
  checks for a newer release daily; the README explains the download-and-run
  install for people without Rust.

### Changed
- Leveling is undoable as one step (S2-15): applying levelled dates issues a
  single composite `SetConstraints` command, so a mid-batch failure can no
  longer leave a partially levelled state behind one undo entry.
- Destructive actions confirm consistently (S2-18): deleting an activity, a
  relationship, or applying levelled dates all use the same modal pattern.
- Every label+field pair in the inspectors is linked for screen readers via
  AccessKit `labelled_by` (S2-20). (Correction, 2026-11-11 audit: partial —
  13 fields are wired; ~15 visible-label sites plus all combo boxes are
  still unlinked. Fixed in Unreleased.)
- The theme toggle lives in one place (S2-22): the toolbar keeps it, the status
  bar no longer duplicates it.
- Saving a report opens a file dialog like printing one (S2-14), and
  Ctrl+wheel over the Gantt zooms without also scrolling the canvas (S2-16).
  (Correction, 2026-11-11 audit: S2-16 is functionally open — the Ctrl+wheel
  handler is dead code under egui 0.35 and the chart does not zoom. Fixed in
  Unreleased.)

### Performance
- Resource conflicts and the day-usage histogram are computed once per edit
  and shared behind an `Arc`, instead of rescanning the assignments every
  frame (S2-11).
- The lookahead window is cached against the edit version and the chosen
  window, and the snapshot comparison is indexed by activity id, so it is
  linear rather than O(n²) per frame (S2-12). (Correction, 2026-11-11 audit:
  partial — the window cache stands, but the "new in window" comparison
  loop is still O(n×m) per frame. Fixed in Unreleased.)
- The critical-activity count is computed in `recompute`, not per frame
  (S2-13).

### Fixed
- Status bar: info and success messages now auto-clear after five seconds so
  they don't linger indefinitely; errors and warnings persist until dismissed
  or replaced (S2-3b).
- Move off the yanked `async-executor 1.14.0` pin (superseded by `1.14.1`) so
  the required dependency-advisory check stays green; the lockfile workflow now
  re-resolves this pin explicitly (`DECISIONS.md` D26).
- Error colours route through the design tokens (S3-1): schedule errors in the
  Table and Resources views, the earned-value status-date warning and the
  over-allocation counts now use the palette's critical token instead of raw
  reds.
- The nine view tabs carry tooltips (S3-7), the window asserts a minimum size
  so the toolbar cannot wrap into nonsense (S3-18), and `ACCESSIBILITY.md`
  documents the full `Ctrl+1`–`Ctrl+9` view range (S3-6).

## [0.10.0] — 2026-11-02

### Added
- Progress-driven rescheduling mode: `schedule_with_progress(project,
  data_date)` in `cadence-core`, the CLI `cadence reschedule <file>
  [--status-date YYYY-MM-DD] [--json]`, and a non-destructive preview in the
  GUI **Production** view. Completed activities stay at their recorded dates,
  work in progress resumes from the status date, and not-started work is
  scheduled from logic but never before it. The default schedule is unchanged,
  so variance and earned-value views stay honest (`DECISIONS.md` D24).
- Per-assignment resource units and a single resource cost rate: an assignment
  can consume a fraction or a multiple of one resource unit (stored sparsely in
  `Activity::assignment_units`), and a resource can carry a cost per unit per
  day (`Resource::cost_per_unit`). Over-allocation now compares committed units
  against capacity, so two half-unit assignments share a capacity-one resource;
  the report shows a planned resource-cost total. Persistence schema v10;
  `SetAssignmentUnits` and `SetResourceCostRate` commands; GUI editing in the
  **Resources** view (`DECISIONS.md` D11, D25).

## [0.8.0] — 2026-10-31

Backfilled 2026-12-21 from the GitHub release body for this tag (a "What's
Changed" PR list; summarised below).

### Added
- **Programme audit**: core schedule-quality checks, a `cadence audit` CLI with
  a machine-readable document, a GUI Audit view (Ctrl+6), a critical-path test
  and length index, and forensic comparison of two programmes and baselines.
- **Lookahead planning**: rolling-window extraction over the schedule (core)
  and a GUI view (Ctrl+7); field planning with owner, promise and delay reason
  (schema v5); published snapshots (capture, compare, persist).
- **Daily diary / huddle briefing**: domain model, commands, persistence and a
  GUI view (Ctrl+8); location clash detection (activity location, clash finder,
  schema v8) surfaced in the Lookahead view.
- **Machine-readable CLI**: `--json` schedule output with error documents and
  typed exit codes; print Gantt view; crash reporting with a preview and
  pre-filled GitHub issue; opt-in GitHub Releases update check.
- **Design system foundation**: Inter typography, token theme, Gantt polish;
  Table/Gantt performance pass and workbench shell; Activity table column
  chooser with MS Project / P6 layout behaviour.
- **Resources**: resource unit and cost support.
- **CI**: packaging plan, crate API semver gate, weekly mutation tests,
  accessibility audit (keyboard paths and AccessKit labels), personal-data scan
  gate.

## [0.9.0] — 2026-11-02

### Added
- Gantt dependency arrowheads and lag labels: dependency lines now render with
  arrowheads at the successor bar and an optional lag label (e.g. `+2d`, `-1d`),
  making link types and lags visible at a glance without hovering.
- Milestone diamonds for zero-duration activities: activities with duration zero
  render as diamond-shaped bars in the Gantt, matching the MS Project / P6
  convention for milestones.
- WBS summary bars: WBS parents show a summary bar spanning their children,
  rendered in a lighter shade so the hierarchy is visible in the Gantt.
- Two-tier timescale: the Gantt header now shows a coarse week/month scale above
  the day grid, and a today line marks the current date with a labelled marker.
- Baseline ghosts: baseline dates are overlaid as translucent bars behind the
  current schedule bars, so variance is visible without switching views.
- Authoring blockers and production view: a new **Production** view (`Ctrl+9`)
  with a dirty-guard prompt (unsaved changes warning on exit), and create/delete
  activity blockers that prevent invalid edits during a production session.
- Dirty guard: the application now warns when closing with unsaved changes and
  offers Save/Discard/Cancel.

### Changed
- Status colour semantics: status messages use more distinct colours for success/
  warning/error and the shortcuts dialog groups entries by category for easier
  scanning.
- Toolbar grouping: toolbar buttons are now grouped logically with separators
  for better visual hierarchy.

### Fixed
- Various UI polish issues found during end-to-end GUI audit.

## [0.3.0] — 2026-10-28

A programme audit tool, lookahead planning, and field planning — the first
three owner-approved expansions, plus the reference-product research that
grounded them.

### Added

- Programme audit tool (all five stages): 14 schedule-quality and health
  checks in `cadence-core::audit` (open ends with milestone exemption, leads,
  lags, relationship types, hard constraints, high/negative float, high
  duration, invalid dates, missing resources, missed tasks, baseline execution
  index, critical-path test, critical path length index); the GUI **Audit**
  view (`Ctrl+6`); `cadence audit <file> [--json] [--status-date]`; and the
  forensic comparison `cadence audit-compare <before> <after> [--json]`
  (two programmes or a baseline vs current) with a `kind: "comparison"`
  JSON document
- Lookahead planning: `cadence-core::lookahead` extracts the rolling
  short-interval window over the schedule, and the GUI **Lookahead** view
  (`Ctrl+7`) shows it with a configurable start date and 2/4/6/12-week length
- Field planning: activities carry an **owner**, a **promised** flag and a
  **delay reason** (undoable commands, inspector section, Lookahead columns)
- Capability inventories for Microsoft Project and Primavera P6
  (`docs/research/`), matching the Aphex research note

### Changed

- SQLite project files are schema version 5; every older file migrates in
  place (v1/v2/v3/v4 tested)
- The workspace version moved 0.1.1 -> 0.2.0 -> 0.3.0 across the two
  public-API-extending slices, per the semver gate
- Accessibility: keyboard-shortcuts window (`F1`), `Up`/`Down` table
  selection, keyboard Gantt zoom, pointer-free **Add relationship** form,
  scrollable inspector, `Status:`-prefixed status text, AccessKit summary for
  the Gantt canvas, and `!` markers on critical bars

### Fixed

- Update checks are opt-in and cached as designed; `cadence version` no
  longer claims updates are unwired (it reports the last cached check)


- Workspace version bumped to 0.3.0: the field-planning slice adds public
  fields to `Activity` and `LookaheadEntry`, which the semver gate treats as
  breaking for exhaustive construction; the bump matches the v0.3.x roadmap
  section
- Field planning (third lookahead slice): activities carry an **owner**, a
  **promised** flag and a **delay reason**; two undoable commands set them,
  the schema migrates to version 5 (v4 files migrate in place), Cadence JSON
  stays lossless, the inspector edits them and the Lookahead grid shows them
- Lookahead planning (first slices, Aphex-inspired): `cadence-core::lookahead`
  extracts the rolling short-interval window over the scheduled programme, and
  the GUI **Lookahead** view (`Ctrl+7`) shows it with a configurable start date
  and 2/4/6/12-week length; entries open the activity in the table. A pure
  view over the same schedule, never a second plan
- Capability inventories for the two reference products —
  `docs/research/ms-project-capabilities.md` and
  `docs/research/primavera-p6-capabilities.md` (original summaries, public
  URLs, and a shipped-vs-out-of-scope table for each) — so parity claims are
  traceable
- Workspace version bumped to 0.2.0: the audit's critical-path slice extends
  the public `cadence-core` API in breaking ways for exhaustive construction
  (new `AuditConfig` fields, new `CheckId` and `CheckCategory` variants), so
  the semver gate requires the pre-1.0 minor bump; the bump also matches the
  v0.2.0 milestone
- New `cadence-core` programme-audit module (`audit.rs`, first slice): twelve
  schedule-quality and health checks with configurable thresholds and
  per-activity/per-relationship findings — open ends, leads, lags, relationship
  types, hard constraints, high float, negative float, high duration, invalid
  dates, missing resources, missed tasks and the baseline execution index. Pure
  and deterministic; not yet wired to the CLI or GUI
- `cadence audit <file> [--json] [--status-date YYYY-MM-DD]` (second slice):
  prints the audit as plain text (stable check id, outcome in words, measured
  value, threshold, summary, findings, tally) or as a machine-readable
  `kind: "audit"` JSON document written by the in-crate JSON machinery
  (`cadence-interchange/src/audit.rs`); findings are data, so the command
  succeeds when the audit ran even when checks fail
- GUI **Audit** view (third slice): toolbar **Audit** button and `Ctrl+6`, a
  pass/fail/not-applicable tally, one block per check with findings, an
  optional status date with a **Run audit** button, and activity findings that
  jump to the activity in the table; the audit re-runs after edits and never
  per frame
- Forensic comparison (fifth slice): a pure `cadence-core::compare` module
  comparing two programmes (activities added/removed, duration, scheduled-date
  and constraint changes, relationships added/removed/changed/retyped,
  project-date shift) and a baseline against the current programme;
  `cadence audit-compare <before> <after> [--json]` prints the report as text
  or a machine-readable `kind: "comparison"` document
  (`cadence-interchange/src/compare.rs`). Matching is by id, so CSV-imported
  before-files (which renumber) show wholesale add/remove — documented
- Critical-path checks (fourth slice): `AUDIT-CPT` delays the last-finishing
  critical activity by 600 working days and expects the project finish to move
  by the same amount (`cadence-core` gained a public
  `schedule_with_minimum_starts` for the test), and `AUDIT-CPLI` computes the
  critical path length index against the most recent baseline's deadline; both
  report not-applicable when they cannot run honestly
- Research notes (now owner-approved 2026-10-27) for three future-expansion
  capabilities, with original behavioural summaries and public URLs:
  `docs/research/schedule-audit.md` (an in-app tool that audits a construction
  programme against public DCMA/GAO-style checks), `docs/research/ai-integration.md`
  (optional, off-by-default AI assistance that proposes reviewable changes) and
  `docs/research/aphex-integration.md` (short-interval/lookahead and field
  planning inspired by publicly documented Aphex behaviour)
- `docs/inspiration.md` records Aphex and the audit/AI reference products;
  `ROADMAP.md`, `docs/scope.md`, `VISION.md` and `docs/parity.md` list the
  candidates without committing to them
- Accessibility pass: a **Keyboard shortcuts** window (`F1` or the toolbar
  **Shortcuts** button), `Up`/`Down` activity selection in the Table view,
  keyboard Gantt zoom (`Ctrl+Plus`, `Ctrl+Minus`, `Ctrl+0`) with visible zoom
  buttons, a pointer-free **Add relationship** form in the inspector (the
  drag-to-link gesture remains a shortcut), a scrollable inspector, and
  `Status:`-prefixed status text
- AccessKit summary for the custom-painted Gantt canvas, a text summary and
  legend above it, and a leading `!` on critical bars; the Table view is the
  documented per-activity screen-reader alternative
- `ACCESSIBILITY.md` now records the keyboard pass, the AccessKit behaviour and
  the remaining toolkit limits; the keyboard map in `docs/usage.md` covers the
  new shortcuts
- Machine-readable schedule output: `cadence --json` and
  `cadence load <file> --json` print the schedule as a JSON document
  (`cadence-interchange/src/schedule.rs`), written by the existing in-crate
  JSON machinery; a `kind` field distinguishes a schedule from an error
  document, stdout carries only the document, diagnostics for humans go to
  stderr as `ERROR <UTC timestamp> cadence: <message>`, and usage errors now
  exit with code 2 (the usage screen also documents the exit codes)
- `docs/usage.md` documents the `--json` forms, the schedule and error
  document shapes, and the exit codes
- GUI **Print Gantt…** button: captures the Gantt view through eframe's
  viewport screenshot command and writes it as a single A4 landscape image
  page in a PDF via the existing `cadence-core::pdf` writer (no new
  dependency)
- GUI crash reporting: a **Crash report** window previews the local crash log,
  accepts optional notes, and opens a pre-filled GitHub issue in the browser;
  **Report a bug…** uses the same consent-first flow, and nothing is sent
  automatically (no token is embedded in the binary)
- Opt-in update check against the public GitHub Releases API: the new
  `cadence check-updates` command and the GUI **Updates** window compare the
  latest release tag with the running version, link to the release page, cache
  a successful answer for six hours, and fail soft offline (`cadence version`
  uses only the cached answer and never reaches the network)

## [0.1.1] — 2026-10-24

### Added

- `cadence-interchange` crate: Microsoft Project XML (MSPDI) and MPX import
  and export for activities, durations, constraints, relationships with lag,
  resources with capacities, assignments and baselines, with an in-crate XML
  reader (no new dependency)
- CLI `export-xml`, `import-xml`, `export-mpx` and `import-mpx` commands
- Resource dictionary with kinds and capacities (units per working day) and
  resource assignments on activities
- Resource usage histograms and over-allocation detection per working day
- Greedy resource leveling that preserves dependencies and constraint bounds
- Resources view in the UI: dictionary table, editing, assignment toggles,
  per-day usage against capacity, leveling preview and undoable apply
- Multiple project baselines with per-activity snapshots and variance data
- Baselines view in the UI: capture/delete baselines, a per-activity variance
  table against the selected baseline, and an earned-value panel driven by an
  editable status date
- Earned value metrics (PV, EV, AC, SV, CV, SPI, CPI) in minor units and basis
  points
- SQLite schema v3: resource capacities, resources, activity assignments,
  baselines, baseline snapshots and activity cost columns, with v1→v3 and
  v2→v3 migrations
- CSV activity table interchange: one row per activity with constraints,
  predecessor links, resource assignments, progress and actual dates; CLI
  `export-csv` / `import-csv`
- Cadence JSON interchange: a lossless, documented, versioned JSON schema for
  the whole project (WBS tree, named calendars, activities with membership,
  constraints, relationships, resources, assignments, baselines and progress),
  written and read by an in-crate JSON parser; CLI `export-json` /
  `import-json`
- Markdown project reports: schedule table, resource usage, earned-value
  metrics and baseline list; `cadence report <file> [out]`
- Keyboard map in the GUI: Ctrl+Z/Ctrl+Y undo-redo, Ctrl+1..5 view switching
  (Table, Gantt, Resources, Baselines, Calendars)
- WCAG AA contrast for theme text, verified by tests on both themes
- Performance gates: 10k committed resource days and 100-activity leveling
  time-budgeted in CI
- `docs/usage.md` user guide and the `bridge_report` example
- PDF printing: a dependency-free PDF writer (`cadence-core/src/pdf.rs`),
  `cadence print <file> <out.pdf>`, and a GUI **Print report…** button backed
  by a native save dialog (`rfd`)
- v0.1.0 release: tag, GitHub Release with binaries for Linux/Windows/macOS
  and SHA-256 checksums; crash-report and update-check stubs; ROADMAP.md,
  pull-request template, release workflow, brand and research documents,
  CONTRIBUTING.md
- Calendar management in the GUI (Calendars view) and a
  `SetCalendarDefinition` command for editing working days and holidays in
  place; per-activity calendar picker in the inspector
- Property tests for resource leveling (delays only, delays match the
  calendar, conflict-free results are reachable through constraints) and for
  all four interchange formats (arbitrary projects round-trip within each
  format's documented scope)
- GUI **Save report** button writing the Markdown report next to the working
  directory

Project health (opensource.guide review — see D18 and
[`docs/qc/project-health.md`](docs/qc/project-health.md)):

- `CODE_OF_CONDUCT.md`, `SECURITY.md` (private reporting, threat model,
  incident response), `ACCESSIBILITY.md` (target standard, limitations,
  dedicated report path), `VISION.md` (goals, non-goals, open questions),
  `GOVERNANCE.md` (roles, decision rule, commit access, metrics, boundaries)
  and `CONTRIBUTORS.md`
- `README.md` and `CONTRIBUTING.md` rewritten for a first-time reader: install
  and run, exact local test commands, review expectations, contribution paths,
  and the private channels for security and conduct reports
- Issue forms for bug, feature and accessibility reports, with a contact-links
  page; pull request template extended with an accessibility checklist for UI
  changes and a dependency-licence/secret-scanning line
- `Security` workflow: secret scanning over the full history, dependency
  licence/advisory/ban/source checks driven by `deny.toml`, dependency review
  on pull requests, CodeQL static analysis of the Rust sources and the workflow
  files, and a CycloneDX SBOM per run; the release workflow attaches an SBOM to
  each release
- Dependabot for cargo and GitHub Actions (grouped, labelled); every workflow
  action pinned to a commit SHA
- Lockfile workflow that regenerates `Cargo.lock` on a runner and uploads it
  (it runs on every pull request), because cargo is never run on the
  maintainer's machine; a freshness check fails any build whose lockfile lags
  the manifests (D19)
- `Cargo.lock` refreshed from that workflow, clearing a yanked `clipboard-win`
  pin that cargo could never have moved locally
- The four unmaintained-crate advisories from the GUI stack recorded as
  explicit, dated ignores in `deny.toml` (D20), and the fonts the GUI stack
  embeds (Ubuntu, Noto Emoji) recorded with their licences in
  `ATTRIBUTION.md` and allow-listed in the licence check
- Workspace-internal dependencies carry explicit versions, so the
  wildcard-dependency ban is satisfied by the manifest rather than relaxed
- Linux is built and tested on ARM64 (aarch64) as well as x86-64, in CI and in
  every release: the first release shipped no ARM Linux binary, and the
  maintainer's machine is aarch64
- Release hygiene (D21): the crate version is bumped in the same change as
  the tag that publishes it, and `SHA256SUMS.txt` lists plain asset names that
  `sha256sum -c` verifies directly — the first publishing of v0.1.1 had
  neither and was withdrawn and re-published
- `ATTRIBUTION.md` extended with the accepted licence classes, non-code asset
  policy, the terms of the tooling and models used to build the project, and
  the SBOM location
- Protected default branch with required status checks

### Fixed

- MSPDI round-tripped sub-percent progress as zero because `PercentComplete`
  was truncated; it is now rounded to the nearest whole percent
- Progress updating: percent complete (basis points), budget at completion,
  actual cost and recorded actual start/finish dates, editable through
  undoable commands and persisted in schema v4 (with v1, v2 and v3
  migrations); Gantt bars draw a progress overlay
- Phase-3 QC gate recorded in `docs/qc/phase-3.md`
- Cargo workspace: `cadence-core` (domain + CPM engine), `cadence-commands`
  (typed commands, undo/redo), `cadence-persistence`, `cadence-app` (CLI)
- CPM engine: forward/backward pass, FS/SS/FF/SF with lag/lead, total and
  free float, critical set, cycle detection with path diagnostics
- egui/eframe app shell with design tokens and light/dark theme switching
- CLI `gui [file]` command opening a window over the demo or a project file
- Phase-1 QC gate recorded in `docs/qc/phase-1.md`
- SQLite project files: relational schema versioned with `PRAGMA user_version`,
  transactional save/load, validation of dangling references, in-place
  migrations, and CLI `save <file>` / `load <file>` commands
- Working-day calendar (Mon–Fri + holiday exceptions)
- Multiple named calendars with per-activity selection and a documented
  cross-calendar scheduling convention
- WBS hierarchy: single-rooted tree, cycle-safe reparenting, delete guards,
  undoable create/rename/move/delete/assign commands
- Command layer with concrete create/delete/rename/duration commands and
  undo/redo
- `cadence` binary: demo project rendered as an aligned schedule table
- GitHub Actions CI (fmt, clippy `-D warnings`, full tests)
- Project documentation: brief, scope, inspiration record, traceability,
  decisions, progress, parity tracker

## [0.1.0] — 2026-10-24

Backfilled 2026-12-21 from the GitHub release body for this tag.

### Added
- CPM engine: forward/backward pass, total/free float, critical set, cycle
  detection with diagnostics; FS/SS/FF/SF relationships with signed lag.
- Working-day calendars (multi-calendar, holidays) and WBS hierarchy.
- Constraints: ASAP/ALAP/SNET/SNLT/FNET/FNLT.
- Resources: dictionary, assignments, usage histograms, over-allocation
  detection, greedy leveling.
- Baselines, variance, EVM (PV/EV/AC/SV/CV/SPI/CPI), progress updating.
- Gantt + table GUI with design tokens and light/dark themes.
- Reports: Markdown and PDF (dependency-free writer, paginated).
- Interchange: Microsoft Project XML, MPX, CSV and JSON (import + export).
- SQLite project files with versioned schema and in-place migrations.
- CI on Linux/Windows/macOS; this release ships binaries for all three.

### Known limitations
- Leveling is a greedy heuristic, not an optimiser.
- Each resource assignment consumes exactly one unit per working day.
- Recorded actual dates never feed the schedule (variance stays honest).
