# Decisions

The decisions a contributor could otherwise undo by accident. The full
historical decision log is in git history (formerly `DECISIONS.md`); entries
below keep their original numbers because code comments reference them.

## Clean-room

Cadence is an original implementation. Feature inspiration comes only from
public documentation, public standards and observable behaviour of existing
scheduling products. No proprietary code, resources, icons, layouts, strings
or internal algorithms are consulted. See [`clean-room.md`](clean-room.md).

## Offline first

Cadence works fully offline: no account, no telemetry, no network call in the
scheduling, persistence, reporting or interchange paths. Update checks and
crash-report submission are opt-in and user-gated. The optional AI assistant
is off by default and talks only to a provider the user configures.

## Licence (D2)

Dual licence MIT OR Apache-2.0, the Rust-ecosystem convention; the Apache-2.0
half carries the express patent grant.

## File format (D9)

The project file is a relational SQLite database with the schema version in
`PRAGMA user_version`. Opening a file with a newer version is an explicit
error, never a best-effort read. Older versions run ordered in-place
migrations. Saving is a single transaction. Cached schedule fields are not
persisted; the schedule is derived data and is recomputed on load. Interchange
formats (MSPDI, MPX, CSV, JSON) document what they preserve and lose in
[`file-format.md`](file-format.md).

## CPM conventions

- **D6 — Calendar crossing.** When linked activities use different calendars,
  the forward-pass constraint of a successor is computed on the successor's
  calendar; the backward-pass constraint on the predecessor's calendar.
- **D7 — WBS deletion.** Deleting a WBS node with children is rejected with
  an explicit error rather than cascading, so no accidental mass mutation is
  possible.
- **D10 — Constraint semantics.** Constraint dates are inclusive bounds on
  the activity's own calendar: lower bounds round forward to the next working
  day, upper bounds round backward to the previous working day. If the
  earliest feasible schedule already misses an upper bound, scheduling fails
  with `SchedError::ConstraintViolated`; impossible hard constraints never
  silently emit negative float. ALAP is a reporting preference, not a logic
  change, and precedence always wins over it.
- **D15 — Recorded progress is a fact, not a constraint.** Percent complete,
  actual cost and actual dates record what happened. They do not feed the
  forward or backward pass in the plain schedule; progress-driven
  rescheduling is a separate, explicit engine mode.
- **D29 — Mandatory-constraint rounding.** `MustStartOn` is a start-typed pin:
  both passes round the bound forward to the next working day.
  `MustFinishOn` is a finish-typed pin: both passes round backward. Both
  passes pin the identical working day, so the activity carries zero total
  float even when the mandatory date falls on a non-working day.

## Other referenced decisions

One-line summaries for numbers referenced from code and docs. Full text is in
git history.

- **D11** — Resources have capacity in units per working day; assignments
  consume units over the activity duration.
- **D12** — Resource levelling is a greedy, iterative re-scheduler, not an
  optimiser.
- **D13** — Money is `i64` minor units; percentages are basis points.
- **D14** — Interchange formats implement documented subsets; readers and
  writers live in-tree. See [`file-format.md`](file-format.md).
- **D16** — Reports are Markdown; PDF printing is supported.
- **D19** — `Cargo.lock` is regenerated in CI and its freshness is checked.
- **D20** — Dependency licence, advisory, ban and source checks are policy,
  enforced by `deny.toml` in CI.
- **D22** — Update checks are opt-in, fail soft offline, and use one small
  HTTP dependency.
- **D25** — Per-assignment units in basis points with a time-phased cost-rate
  table per resource.
- **D27** — Shared suite conventions for update checking and release notes.
- **D33** — Release artefacts carry a minisign-signed `SHA256SUMS.txt`; the
  signing key lives only in repository secrets. See
  [`update-signing.md`](update-signing.md).
- **D37** — Assistant settings and proposal review seams.
- **D40** — Font stack: patched Phosphor face, role-ordered family, one
  family per Inter weight. The patch is `scripts/patch-phosphor.py`.
- **D47** — The 28/12/2026 design audit's P0 layout-budget slice is adopted
  ahead of further feature work. See
  [`design/audit-2026-12-28.md`](design/audit-2026-12-28.md) and
  [`specs/v0.37.0-layout-budget.spec.md`](specs/v0.37.0-layout-budget.spec.md).
