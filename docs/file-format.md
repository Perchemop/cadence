# Cadence file formats: native project file and interchange reference

This is the single reference for what Cadence stores and what each interchange
format preserves. Scheduling semantics live in
[`docs/scheduling-method.md`](scheduling-method.md); day-to-day commands live
in [`docs/usage.md`](usage.md).

## The native project file (SQLite)

A Cadence project is one SQLite database. The schema version is stored in the
SQLite `user_version` pragma and is stamped on creation by this build
(`SCHEMA_VERSION` in `crates/persistence/src/lib.rs`).

<!-- schema-version-anchor -->
**Current schema version: 13.**

A file whose `user_version` is **newer** than the running build's
`SCHEMA_VERSION` is rejected rather than silently downgraded
(`newer_schema_versions_are_rejected`). An older file is migrated forward; a
file that is not valid SQLite, lacks Cadence tables or fails referential
integrity checks is rejected before migration (v0.29.0 load validation).
Every save creates an atomic `.bak` backup of the previous file.

### Schema version table

The table below tracks the schema history, one line per version. The anchor
comment above the current-version line is the drift-check marker: CI asserts
the version number in it matches `SCHEMA_VERSION` in
`crates/persistence/src/lib.rs` (test `doc_schema_version_matches_code` in
`crates/persistence/tests/doc_drift.rs`).

| Version | Added | Purpose |
|---------|-------|---------|
| v1 | Initial schema | Core tables only: `project` (name, start date, workweek), `project_holidays`, `calendars` and `calendar_holidays` (named calendars), `wbs_nodes` (outline tree, preorder), `activities` (name, duration, WBS and calendar membership, position), `relationships` (link type FS/SS/FF/SF, lag) |
| v2 | Activity constraints | `constraint_kind` and `constraint_date` columns on `activities` (existing rows keep ASAP) |
| v3 | Costs, resources, baselines | `budget_at_completion` and `actual_cost` on activities; `resources` dictionary (name, kind, capacity) with `activity_resources` assignments; `baselines` and `baseline_snapshots` |
| v4 | Recorded actuals | `actual_start` and `actual_finish` columns on `activities` |
| v5 | Field planning | `owner`, `promised` and `delay_reason` columns on `activities`; `lookahead_snapshots` and `lookahead_snapshot_entries` |
| v6 | Lookahead notes | `daily_notes` table (dated diary entries linked to activities or lookahead windows) |
| v7 | Work location | `location` column on `activities` |
| v8 | (no schema change) | Covered by the v6/v7 migration batch; version marker only |
| v9 | Production entries | `production_entries` table (dated percent-complete records per activity) |
| v10 | Assignment units and cost | `cost_per_unit` on `resources`; `units` (basis points) on `activity_resources` |
| v11 | Time-phased rates | `resource_rate_periods` table; `cost_override` per assignment |
| v12 | MSPDI WBS codes | `external_code` column on `wbs_nodes` |
| v13 | Remaining duration | `remaining_duration` column on `activities` (progress tracking) |

### Migration list

`apply_schema_migration` in `crates/persistence/src/lib.rs` migrates any
supported older file to the current version, in one transaction per step so an
interrupted save cannot leave a half-migrated file:

- v0: create the full current schema and stamp `user_version` in the same
  transaction.
- v1 -> v10: one batch adding constraint columns (v2), costs/resources/
  baselines (v3), actuals (v4), field planning and lookahead (v5), daily
  notes (v6), location (v7), production entries (v9) and assignment
  units/cost (v10).
- v2 -> v10, v3 -> v10, ..., v9 -> v10: each version steps through the same
  additions it is missing, straight to v10.
- v10 -> v13: apply `V11_MIGRATION` (rate periods and cost overrides), then
  `external_code` (v12), then `remaining_duration` (v13).
- v11 -> v12 -> v13, v12 -> v13: the individual tail steps above.
- A file already at the current version is left untouched; any other version
  is an `UnsupportedVersion` error.

### Table inventory (current schema)

| Table | Purpose |
|-------|---------|
| `project` | Single row: project name, start date, default workweek |
| `project_settings` | Per-project settings: workweek, resource capacity/cost, auto-baseline, EVM display, named calendars JSON |
| `project_holidays` | Project-level holiday dates |
| `calendars` | Named calendars (name, workweek, order) |
| `calendar_holidays` | Holiday dates per named calendar |
| `wbs_nodes` | WBS outline tree (parent, preorder, external code) |
| `activities` | Activities: name, duration, remaining duration, WBS and calendar membership, constraint, costs, progress, actuals, owner/promised/delay reason, location, order |
| `relationships` | Links: predecessor, successor, link type (FS/SS/FF/SF), lag, order |
| `resources` | Resource dictionary: name, kind, capacity, cost per unit |
| `activity_resources` | Assignments: units (basis points), cost override |
| `resource_rate_periods` | Time-phased cost rates per resource |
| `baselines` | Named baselines with creation time |
| `baseline_snapshots` | Per-activity baseline dates and duration |
| `lookahead_snapshots` | Published near-term plan windows |
| `lookahead_snapshot_entries` | Frozen activity rows inside a lookahead snapshot |
| `daily_notes` | Dated diary entries, optionally linked to an activity or lookahead window |
| `production_entries` | Dated percent-complete records per activity |

## Interchange formats

All four import formats return `(Project, LossReport)`. `LossReport` (defined
in `crates/interchange/src/lib.rs`) carries one boolean per loss category
(WBS codes, named calendars, resource cost rates, per-assignment units,
baselines) plus free-text notes. `has_losses()` reports whether anything was
lost and `summarize()` renders the one-line summary the CLI prints to stderr
on every import (Gate 5, v0.27.0/v0.28.0). Losses are reported at the point
of use, never silently dropped: a GUI import of a lossy format shows the
same summary in an "Import completed with data loss" modal before the user
proceeds (v0.36.0), so the GUI discloses exactly what the CLI discloses on
stderr.

Loss categories by format (from the `LossReport` construction in each
importer):

| Category | MPX | MSPDI | JSON | CSV |
|----------|-----|-------|------|-----|
| WBS codes | lost | preserved | preserved | lost |
| Named calendars | lost | preserved | preserved | lost |
| Resource cost rates | lost | lost | preserved | lost |
| Per-assignment units | preserved | preserved | preserved | lost |
| Baselines | lost | preserved | preserved | lost |

### JSON (lossless)

JSON is Cadence's own open interchange schema and the only complete one: it
carries exactly what Cadence models, including the WBS tree, named calendars
and activity membership, baselines, lookahead snapshots and daily notes,
without lossy unit conversions (module docs in `crates/interchange/src/json.rs`).

- Preserved: everything Cadence models. The only deliberate omission is the
  derived schedule (early/late dates, float, criticality), which the engine
  recomputes from logic, calendars and constraints (decision D9).
- Lossy: nothing.
- Schema evolution: the `cadence` member is the document schema version
  (currently 8, which added `remaining_duration`). Versions 1-7 still load
  with defaults for members they could not express; an older build refuses a
  newer document instead of silently dropping data; unknown members are
  ignored so the schema can grow.
- Round trip: export -> import reproduces the project exactly (minus derived
  schedule, which is recomputed identically).

### MSPDI (Microsoft Project XML)

MSPDI is the XML dialect written by Microsoft Project
(`crates/interchange/src/mspdi.rs`).

- Preserved: activities, durations (including remaining duration mapped
  from/to `<RemainingDuration>` in tenths of minutes), constraints (MSO maps
  to constraint type 8, MFO to 9), relationships with lag, the resource
  dictionary, assignments with units, baselines, named calendars via standard
  `WeekDays` and single non-recurring date-level `Exceptions`, per-activity
  calendar selection via `CalendarUID`, and WBS string codes and outline
  hierarchy via `Task/WBS`, `Task/OutlineNumber`, `Task/OutlineLevel` (stored
  as `external_code`, restored on import).
- Lossy: resource cost rates (the dialect has no cost-rate concept Cadence
  maps; reported via `LossReport::resource_cost_rates`). Recurring calendar
  exceptions are ignored. Fields the dialect has that Cadence does not model
  (custom fields, levelling results) are ignored on import and omitted on
  export rather than silently invented.
- Round trip: the activity list, durations, constraints, relationships with
  lag, resources, assignments with units, baselines, named calendars (with
  the exception limits above) and WBS hierarchy survive import -> export ->
  import.

### MPX (Microsoft Project Exchange)

MPX is the older record-based Microsoft Project Exchange format
(`crates/interchange/src/mpx.rs`).

- Preserved: activities, durations (including remaining duration),
  constraints (codes ASAP/ALAP/SNET/SNLT/FNET/FNLT/MSO/MFO), relationships
  with lag and per-assignment units, and the resource dictionary.
- Lossy: WBS codes, named calendars, resource cost rates, and baselines (the
  format has no concept for them; reported via `LossReport`). MPX and CSV
  leave WBS and named calendars empty on import.
- Round trip: activity data including links and assignment units survives
  import -> export -> import; WBS and named calendars do not exist in the
  format, so a project that had them imports without them and the loss
  report says so.

### CSV (spreadsheet)

CSV is one row per activity (`crates/interchange/src/csv.rs`). Columns, in
order: `ID, Name, Duration, Constraint, Constraint date, Predecessors,
Resources, Percent complete, Actual start, Actual finish, Budget at
completion, Actual cost, Scheduled start, Scheduled finish, Remaining
duration`.

- Preserved: activity identifiers (in `ID` and `Predecessors`), names,
  durations, constraints (`ASAP`/`ALAP`/`SNET`/`SNLT`/`FNET`/`FNLT`/`MSO`/
  `MFO` codes; a dated code requires `Constraint date`), links in the form
  `ID[FS|SS|FF|SF][+-lag]` (for example `1FS+1;2SS-1`; a bare `ID` is FS with
  no lag), percent complete, actual dates, cost fields, remaining duration.
  `Scheduled start`/`Scheduled finish` are written only so a round trip can
  recover the project start date; the reader uses them for that alone.
- Lossy: WBS codes, named calendars, resource cost rates, per-assignment
  units, baselines (all reported via `LossReport`). Resource *identifiers*
  are not preserved: the format carries names, so a round trip matches
  assignments by name and renumbers the dictionary in first-seen order.
  Unknown resource names import as Labour resources with capacity 1 because
  CSV has no kind or capacity columns.
- Round trip: the activity table survives import -> export -> import with
  resource names matched by name and renumbered identifiers; WBS, named
  calendars and baselines do not survive (absent from the format).

## Round-trip guarantees

| Guarantee | JSON | MSPDI | MPX | CSV |
|-----------|------|-------|-----|-----|
| Activities, names, IDs | exact | exact | exact | exact |
| Durations and milestones | exact | exact | exact | exact |
| Remaining duration | exact | exact | exact | exact |
| Constraints (all 8 codes) | exact | exact | exact | exact |
| Links with type and lag | exact | exact | exact | exact |
| Activity actual dates and percent complete | exact | exact | exact | exact |
| Activity cost fields (BAC, actual cost) | exact | exact | exact | exact |
| Resource dictionary | exact | exact | exact | by name, renumbered |
| Per-assignment units | exact | exact | exact | lost |
| Named calendars and per-activity selection | exact | exact within format limits | absent | absent |
| WBS tree and codes | exact | exact | absent | absent |
| Baselines | exact | exact | absent | absent |
| Lookahead snapshots, daily notes, production entries | exact | absent | absent | absent |
| Derived schedule (dates, float, criticality) | recomputed | recomputed | recomputed | recomputed |

Derived schedule values are never stored in an interchange document; the
engine recomputes them (decision D9), so they always agree after a round trip.

## Drift check

CI asserts that the schema version stated in this document matches
`SCHEMA_VERSION` in `crates/persistence/src/lib.rs`. The check is the
integration test `doc_schema_version_matches_code` in
`crates/persistence/tests/doc_drift.rs`: it reads this file, finds the
version number after the `<!-- schema-version-anchor -->` marker, and fails
when the document drifts from the code.
