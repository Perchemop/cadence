# Next Steps: Completion-Gate Sequencing

**Status:** current as of 2026-12-26 (post-v0.33.0, gate 7 in progress). This replaces the earlier
audit-driven plan, which sequenced by feature breadth and put AI document
understanding and EPS portfolio management first.

## Frame

The owner decided on 2026-12-16 (D44) to finish Cadence as a **standalone
offline construction scheduling application first**. Rubric integration,
enterprise connectors and AI automation wait until the completion gates are
met.

Cadence is finished when a planner can build, baseline, update, analyse,
exchange and report a defensible construction programme **without another
application**. The gates are in
[`docs/future-expansion.md`](future-expansion.md).

**Sequencing rule:** a slice that closes a gate outranks a slice that adds a
capability nobody has used yet. Every slice must leave Cadence useful with no
network, no account and no AI provider.

## Gate-by-gate worklist

### 1. Progress workflow — **closed (v0.25.0 / v0.26.0)**

- Actual starts, actual finishes, percent complete: present in the model.
- **Shipped v0.26.0:** `remaining_duration` is a distinct model field (the
  thing that makes "3 of 5 days done" expressible).
- **Shipped v0.25.0:** inline editing covers percent-complete, Start and
  Finish as well as Name and Duration; invalid values are rejected, not
  silently dropped.
- **Shipped v0.25.0:** settings (density, theme, high contrast, assistant
  config) persist across a restart.

### 2. Scheduling correctness — **closed (v0.31.0)**

- CPM forward/backward pass, float, critical set, cycle detection, constraints,
  lags and leads have unit and property tests.
- **Shipped v0.31.0:** the gate 2 known-schedule worked examples
  (`crates/core/tests/known_schedules.rs`) — three hand-checked reference
  programmes (a two-chain CPM network with SS+lag, FF and a lead; an SNLT
  milestone plus an FNET finish pinning the D10 rounding; a two-holiday
  calendar-exception programme), every expected date and float value derived
  in a step-by-step comment. `docs/scheduling-method.md` names the example
  that pins each rule. Spec:
  [`docs/specs/v0.31.0-known-schedules.spec.md`](specs/v0.31.0-known-schedules.spec.md).

### 3. Baseline integrity — **closed**

- Baselines are stored as snapshots and the GUI overlays them.
- **Test exists:** `baseline_snapshots_are_immutable_after_progress_updates` in `crates/core/src/engine.rs:3491` asserts that progress updates cannot mutate stored baselines.

### 4. Resources and earned value — **closed (v0.32.0 EVM, v0.35.0 resources)**

- EVM metrics (PV, EV, AC, SV, CV, SPI, CPI, EAC, BAC, TCPI, VAC) exist with
  unit tests.
- **Shipped v0.32.0:** the EVM worked example reconciling a cost-loaded
  programme against hand-computed numbers
  (`crates/core/tests/known_evm.rs`) — a four-activity FS chain with a
  captured baseline and real progress at a mid-programme status date, every
  metric (BAC/PV/EV/AC/CV/SV/CPI/SPI/EAC/TCPI/VAC) derived in a
  step-by-step comment, plus the zero-denominator `None` conventions.
  `docs/scheduling-method.md` names the example that pins each formula. Spec:
  [`docs/specs/v0.32.0-evm-worked-example.spec.md`](specs/v0.32.0-evm-worked-example.spec.md).
- **Shipped v0.35.0:** the resource half — capacity over-allocation audit
  check `AUDIT-OVERLOAD` (`CheckId::ResourceOverload`, Resources category,
  tolerance configurable in `AuditConfig`), the time-phased resource curve
  in the Markdown report, and the reconciled worked example
  `crates/core/tests/known_resources.rs` — a two-resource four-activity FS
  chain with one seeded overload day (measured units and capacity asserted
  on the finding) and an exactly-at-capacity day that must pass, plus units
  and cost reconciliations, every value derived in a step-by-step comment.
  Spec:
  [`docs/specs/v0.35.0-resource-curves.spec.md`](specs/v0.35.0-resource-curves.spec.md).
  With the EVM half (v0.32.0), gate 4 is fully closed.

### 5. Interchange trust — **partial, documented loss**

- MSPDI round-trips named calendars, per-activity calendar selection and WBS
  string codes. Lossless JSON preserves WBS and named calendars.
- **Gap:** MPX and CSV import leave WBS and named calendars empty. The loss is
  documented but not "reported clearly" at the point of use. A round-trip
  report that names the fields lost would close the gate.

### 6. Project integrity — **closed (v0.29.0)**

- Schema migrations are in place (currently v13) with migration tests.
- **Shipped v0.29.0:** validation on load, atomic backup on save, recovery
  CLI, and corrupt-file tests; a corrupt SQLite file produces a clear message,
  not a panic.

### 7. Performance — **budgets stated (v0.34.0), measurement gates extended**

- The hot paths are already careful (cached sorted activity list keyed on
  `edit_version`, borrowed schedule in table and Gantt, virtualised rows).
- **Stated v0.34.0:** `docs/performance-budget.md` records every budget
  with its fixture, rationale and enforcing test. Seven CI-enforced gates:
  three engine gates (schedule 10,000 activities < 1 s, resource analysis
  10,000 committed days < 2 s, leveling 100 parallel activities < 3 s),
  plus save < 5 s, save+load round trip < 10 s, Markdown report < 5 s and
  PDF report < 15 s over the same 10,000-activity fixture
  (`crates/persistence/tests/performance.rs`,
  `crates/core/tests/performance.rs`). Budgets catch algorithmic
  regressions, not runner speed. Spec:
  [`docs/specs/v0.34.0-performance-budget.spec.md`](specs/v0.34.0-performance-budget.spec.md).
- **Remaining:** first-run measurements for the four new gates are
  recorded in the budget doc from the CI run that introduces them.

### 8. Accessibility — **code-level pass done, hands-on pending**

- AccessKit integration, WCAG AA contrast tests for all three themes, keyboard
  shortcuts, focus rings.
- **Gap:** manual screen-reader passes (NVDA, Narrator, VoiceOver) are not
  done, and the per-bar Gantt nodes are not exposed to assistive technology.

### 9. Packaging — **mostly met**

- Four platform artefacts with SHA-256, minisign signatures and a CycloneDX
  SBOM per release.
- **Gap:** Windows and macOS artefacts have not been proven on real machines
  (the Linux ARM64 artefact has).

### 10. Documentation — **closed (v0.30.0)**

- README, CONTRIBUTING, SECURITY, ACCESSIBILITY and `docs/usage.md` exist.
- **Shipped v0.30.0:** the scheduling-method document
  ([`docs/scheduling-method.md`](scheduling-method.md), every rule pinned to
  the engine test that enforces it) and the single file-format reference
  ([`docs/file-format.md`](file-format.md), schema v1..v13 with a CI drift
  check, per-format preserved and lossy fields, round-trip guarantees).

### 11. Quality — **continuous**

- Formatting, clippy with warnings denied, unit and integration tests, release
  checks, secret scanning and personal-data scanning. Kept green per release.

### 12. Real use — **not started**

- Needs one complete construction programme built, baselined, updated and
  reported end to end, with the issues found fed back into the product. This
  is a human activity with the owner, not an engineering task.

### 13. Standalone value — **met by design**

- No telemetry, no account, no network in the core paths. Every slice must
  preserve this.

## Current slice

**v0.35.0 — gate 4 resource curves and over-allocation.** Closes the
resources half of gate 4 (resources and earned value); with the EVM half
(v0.32.0) the gate is fully closed. Spec:
[`docs/specs/v0.35.0-resource-curves.spec.md`](specs/v0.35.0-resource-curves.spec.md).

**v0.32.0 — gate 4 EVM worked example.** Closes the EVM half of gate 4
(resources and earned value). Spec:
[`docs/specs/v0.32.0-evm-worked-example.spec.md`](specs/v0.32.0-evm-worked-example.spec.md).

**v0.31.0 — gate 2 known-schedule worked examples.** Closes gate 2
(scheduling correctness). Spec:
[`docs/specs/v0.31.0-known-schedules.spec.md`](specs/v0.31.0-known-schedules.spec.md).

**v0.26.0 — remaining duration in the model.** Closes gate 1
(progress workflow: remaining duration field). Spec:
[`docs/specs/v0.26.0-remaining-duration.spec.md`](specs/v0.26.0-remaining-duration.spec.md).

**v0.25.0 — persistence and inline-edit completion.** Closes gate 1
(progress workflow) and part of gate 8 (settings that stick). Spec:
[`docs/specs/v0.25.0-persistence-inline-edit.spec.md`](specs/v0.25.0-persistence-inline-edit.spec.md).

## Deferred

Until the gates are met: AI document ingestion and grounded cited Q&A
(CAP-060), AI status updates (CAP-061), broader proposal kinds, Rubric
integration, enterprise connectors, location/zone/element mapping and
everything downstream of it. Full list:
[`docs/future-expansion.md`](future-expansion.md).

## Order after the current slice

Suggested by gate value, not by owner expansion priority:

1. Interchange loss report at the point of use (gate 5) — **done v0.36.0** (LossReport on all import functions since v0.29.0; the GUI import now discloses the same loss report in a modal before the user proceeds, matching the CLI stderr summary).
2. Backup, recovery and corrupt-file handling (gate 6) — **done v0.29.0**.
3. Scheduling method document and file-format reference (gate 10) — **done v0.30.0**.
4. Known-schedule worked examples for the CPM engine (gate 2) — **done v0.31.0** (`crates/core/tests/known_schedules.rs`).
5. Performance budget with a measurement (gate 7) — **done v0.34.0** (`docs/performance-budget.md`; four new timing gates in `crates/persistence/tests/performance.rs` and `crates/core/tests/performance.rs`).
6. Resource and EVM worked examples, then resource curves (gate 4) — **done** (EVM half v0.32.0, `crates/core/tests/known_evm.rs`; resource curves v0.35.0, `crates/core/tests/known_resources.rs`).
7. Real programme end to end (gate 12), with the manual screen-reader passes
   and the real-machine packaging proofs folded in.
