# Next Steps: Completion-Gate Sequencing

**Status:** current as of 2026-12-16 (D44). This replaces the earlier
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
[`docs/future-expansion.md`](docs/future-expansion.md).

**Sequencing rule:** a slice that closes a gate outranks a slice that adds a
capability nobody has used yet. Every slice must leave Cadence useful with no
network, no account and no AI provider.

## Gate-by-gate worklist

### 1. Progress workflow — **in progress (v0.25.0)**

- Actual starts, actual finishes, percent complete: present in the model.
- **Remaining duration: missing from the model** (`grep remaining_duration
  crates/core/src/model.rs` returns nothing). This is a distinct field from
  duration and it is what makes "3 of 5 days done" expressible.
- Inline editing covers only Name and Duration; percent-complete, Start and
  Finish have no editor, and an invalid value is silently dropped.
- Settings (density, theme, high contrast, assistant config) never persist
  across a restart, so the planner re-configures the app every time.

### 2. Scheduling correctness — **evidence partial**

- CPM forward/backward pass, float, critical set, cycle detection, constraints,
  lags and leads have unit and property tests.
- **Gap:** the tests do not run against *known published schedules* with
  hand-checked dates. The gate asks for reconciliation against a reference
  programme, not only internal consistency. A worked example with expected
  dates (including a lead, a constraint and a calendar exception) would close
  it.

### 3. Baseline integrity — **evidence partial**

- Baselines are stored as snapshots and the GUI overlays them.
- **Gap:** no test asserts that a progress update or a forecast change cannot
  mutate a stored baseline. The property needs an explicit test, because
  "never rewrite baseline history" is the property a claims scenario and a
  variation scenario both depend on.

### 4. Resources and earned value — **evidence partial**

- EVM metrics (PV, EV, AC, SV, CV, SPI, CPI, EAC, BAC, TCPI, VAC) exist with
  unit tests.
- **Gap:** no *worked example* reconciling a cost-loaded programme against
  hand-computed numbers. Resource curves (time-phased usage by resource) are
  also missing; only a flat usage table ships.

### 5. Interchange trust — **partial, documented loss**

- MSPDI round-trips named calendars, per-activity calendar selection and WBS
  string codes. Lossless JSON preserves WBS and named calendars.
- **Gap:** MPX and CSV import leave WBS and named calendars empty. The loss is
  documented but not "reported clearly" at the point of use. A round-trip
  report that names the fields lost would close the gate.

### 6. Project integrity — **partial**

- Schema migrations are in place (currently v12) with migration tests.
- **Gap:** no backup, recovery or corrupt-file-handling test. A corrupt SQLite
  file must produce a clear message, not a panic.

### 7. Performance — **no budget**

- The hot paths are already careful (cached sorted activity list keyed on
  `edit_version`, borrowed schedule in table and Gantt, virtualised rows).
- **Gap:** there is no stated budget and no test. "Large programmes remain
  responsive on modest hardware" needs a number (activities, relationships)
  and a measurement.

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

### 10. Documentation — **incomplete**

- README, CONTRIBUTING, SECURITY, ACCESSIBILITY and `docs/usage.md` exist.
- **Gap:** no *scheduling method* document (how Cadence schedules, its
  conventions, its rounding rules) and no single file-format reference
  naming the preserved and lossy fields per format. Both are prerequisites for
  a user trusting an exchanged programme.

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

**v0.26.0 — remaining duration in the model.** Closes gate 1
(progress workflow: remaining duration field). Spec:
[`docs/specs/v0.26.0-remaining-duration.spec.md`](docs/specs/v0.26.0-remaining-duration.spec.md).

**v0.25.0 — persistence and inline-edit completion.** Closes gate 1
(progress workflow) and part of gate 8 (settings that stick). Spec:
[`docs/specs/v0.25.0-persistence-inline-edit.spec.md`](docs/specs/v0.25.0-persistence-inline-edit.spec.md).

## Deferred

Until the gates are met: AI document ingestion and grounded cited Q&A
(CAP-060), AI status updates (CAP-061), broader proposal kinds, Rubric
integration, enterprise connectors, location/zone/element mapping and
everything downstream of it. Full list:
[`docs/future-expansion.md`](docs/future-expansion.md).

## Order after the current slice

Suggested by gate value, not by owner expansion priority:

1. Baseline immutability test (gate 3) — a test that closes a claim-scenario
   precondition before C4 exists.
2. Interchange loss report at the point of use (gate 5).
3. Backup, recovery and corrupt-file handling (gate 6).
4. Scheduling method document and file-format reference (gate 10).
5. Known-schedule worked examples for the CPM engine (gate 2).
6. Performance budget with a measurement (gate 7).
7. Resource and EVM worked examples, then resource curves (gate 4).
8. Real programme end to end (gate 12), with the manual screen-reader passes
   and the real-machine packaging proofs folded in.
