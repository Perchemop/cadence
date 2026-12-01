# Spec — Time-phased resource cost rate tables and per-assignment cost overrides

Roadmap item (v0.3.x, deferred from D25): "Time-phased resource cost rate
tables and per-assignment cost overrides (the current model has one rate per
resource)."

## Task title

Time-phased resource cost rates + per-assignment cost overrides

## Goal (client language)

Today every resource carries one flat cost rate that never changes. Real
programmes escalate rates: a crew costs more next fiscal year, equipment
hire steps up after a contract anniversary. This slice lets you give any
resource a list of dated rates — "from 1 April this costs 115.00, from
1 January next year 120.00" — and lets a single activity pay a different
rate for one assignment without touching the resource every one else uses.
Planned cost then follows the calendar: each working day is charged at the
rate in effect that day.

## Current model (verified in the tree)

- `Resource.cost_per_unit: i64` — one flat rate per whole unit per working
  day, minor currency units (`crates/core/src/model.rs`).
- `Activity.assignment_units: HashMap<ResourceId, u32>` — sparse override in
  basis points (D25); absent key = one whole unit.
- `Activity::resource_cost(&[Resource])` — `units × rate × duration / 10_000`,
  saturating; no access to dates or calendars.
- Report "Planned resource cost" sums that per activity (`report.rs`).
- JSON interchange carries `cost_per_unit` + `assignment_units` both ways
  (format v4+); MSPDI/MPX/CSV deliberately do not carry rates (documented).
- Schema v10: `resources.cost_per_unit`, `activity_resources.units`.
- Commands `SetResourceCostRate`, `SetAssignmentUnits` follow the standard
  apply→returns-undo pattern.

## Design

1. **Rate periods on a resource.** `RatePeriod { effective_from: Date,
   cost_per_unit: i64 }`; `Resource.rate_periods: Vec<RatePeriod>` kept
   sorted by `effective_from`. Validation rejects negative rates and
   duplicate effective dates. The flat `cost_per_unit` stays and remains the
   **base rate**: an empty table behaves exactly like today.
2. **Effective rate on a day.** `Resource::rate_on(day)` returns the rate of
   the last entry whose `effective_from <= day`; before the first entry (or
   with an empty table) it returns `cost_per_unit`. So a table only takes
   over from its first date — work earlier than that still bills at the base
   rate, which is the safe default for a file that predates the table.
3. **Per-assignment override.** `Activity.assignment_cost_overrides:
   HashMap<ResourceId, i64>` (sparse; absent key = the resource's rate
   applies). An override is a flat rate that replaces the resource's rate —
   base *and* table — for that one assignment only. Removing the assignment
   removes the override, matching the `assignment_units` lifecycle.
4. **Time-phased cost.** New `Activity::resource_cost_phased(&[Resource],
   &Calendar, working_days: &[Date]) -> i64` walks the activity's working
   days and charges `units × effective_rate(day) / 10_000` per day, where
   `effective_rate(day) = override.or_else(|| resource.rate_on(day))`.
   The existing flat `resource_cost` is unchanged for resources with an
   empty table (existing tests stay green untouched) and is documented as
   the table-blind computation.
5. **Report.** The "Planned resource cost" line uses the time-phased
   computation when the activity is scheduled and its calendar is known,
   and falls back to the flat computation for unscheduled activities. A
   project where every table is empty produces byte-identical reports to
   today.
6. **Commands.** `SetResourceRatePeriods` (replaces a resource's whole
   table, undoable), `SetAssignmentCostOverride` and
   `ClearAssignmentCostOverride` (both undoable, both rejected for
   unassigned resources, negative rates rejected). All follow the
   apply→returns-undo-command pattern.
7. **Persistence schema v11.** New table `resource_rate_periods (resource_id
   REFERENCES resources ON DELETE CASCADE, effective_from TEXT,
   cost_per_unit INTEGER, position INTEGER)`; new nullable column
   `activity_resources.cost_override`. Migration v10→v11 creates both and
   leaves existing data untouched (empty tables, no overrides).
8. **JSON interchange format v5.** Resources gain a `rate_periods` array
   (dates as `YYYY-MM-DD`, rates as money strings, same conventions as the
   existing fields); activities gain a sparse `cost_overrides` object keyed
   by resource id. Version 4 and older documents still load; v5 documents
   load in this and later builds. MSPDI/MPX/CSV keep the D25 limitation and
   now document that rate tables and overrides do not survive those paths.

## Acceptance criteria

- [ ] Rate-table validation: unsorted input is sorted, a negative rate and a
      duplicate `effective_from` are rejected with plain-language errors.
- [ ] `rate_on` semantics: before the first entry the base
      `cost_per_unit` applies; on and after each entry the entry in effect
      applies; an empty table is indistinguishable from today.
- [ ] Time-phased cost: an activity whose working days span a rate
      escalation charges the old rate before the escalation date and the new
      rate on and after it; the total equals the hand-computed split.
- [ ] Per-assignment override: one activity paying an override leaves every
      other activity on the same resource at the resource rate; deleting the
      assignment (or the resource) removes the override, and undo restores it.
- [ ] Flat fallback: for a project with no rate tables and no overrides all
      existing tests and report output are unchanged.
- [ ] All three new commands are reversible (undo/redo) and rejected for
      missing resources/activities with plain-language errors.
- [ ] Persistence: a v10 project file loads and migrates to v11 with its
      data intact; save→load roundtrip preserves rate tables and overrides
      exactly.
- [ ] JSON: a v5 document roundtrips rate tables and overrides losslessly;
      a v4 document (and a v1 document) still loads.
- [ ] Report: the planned-cost line reflects an escalation mid-activity;
      the line is absent exactly when it is absent today.
- [ ] GUI: the Resources view gains a rate-table editor (list of date + rate
      rows, add/remove, Esc dismisses, every control AccessKit-named, ≥24pt
      targets); the table inspector gains a per-assignment override field.
- [ ] Headless tests cover every criterion above; no GUI crate in core tests.

## Out of scope

- Cost-per-use (fixed charge per use) — still deferred per D25.
- Carrying rate tables through MSPDI/MPX/CSV — documented limitation.
- EVM actuals — `actual_cost` stays user-entered and untouched.
- Rate escalation *within* a day; rates change at day granularity.

## Primary OS try-steps for client

1. Download the CI artefact for the slice and run it.
2. Open a demo project, select a resource, add a rate period "from next
   month, 115.00" — the planned cost in the report changes for work that
   falls after that date.
3. Give one activity an override rate — only that activity's planned cost
   changes; other activities on the same resource are unaffected.
4. Undo both edits; the plan returns to the flat rate.

## Risks / clean-room notes

- Behaviour is modelled on public, documented CPM/EVM practice (MS Project
  cost rate tables, GAO cost-escalation guidance) — original implementation,
  no vendor material.
- The riskiest change is `resource_cost`'s callers: the report and the JSON
  interchange both touch it. The flat function is kept byte-compatible and
  the time-phased path is additive, so a mistake cannot silently change
  existing projects (empty tables, no overrides ⇒ identical numbers).
- Schema v11 migration is additive-only; v10 files load unchanged.

## ROADMAP link

`ROADMAP.md` → v0.3.x — deeper scheduling → "Time-phased resource cost rate
tables and per-assignment cost overrides (deferred from D25)".
