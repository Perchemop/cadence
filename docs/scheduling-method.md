# How Cadence schedules: the CPM engine

This document states the scheduling rules Cadence actually implements, in
`crates/core/src/engine.rs`. It is written for planners and reviewers who need
to know exactly what the engine does before they trust a programme.

**Pinning rule.** Every rule below names the engine test that pins it. If the
rule changes, the test must change with it. Tests live in the `#[cfg(test)]`
module at the end of `crates/core/src/engine.rs` unless noted otherwise.

The rules are also exercised end to end by the known-schedule worked examples
in `crates/core/tests/known_schedules.rs` (v0.31.0, gate 2): three
hand-checked reference programmes — a two-chain CPM network with an SS+lag,
an FF link and a lead; a constraint programme with an SNLT milestone and an
FNET finish; and a calendar-exception programme with two holidays. Every
expected date and float value there carries a step-by-step hand-computation
comment, and the examples are named below wherever they pin a rule.

## What the engine is

The engine is a pure function, `schedule(project) -> Result<Schedule,
SchedError>`. It never mutates its input, and it derives every date from
logic, calendars and constraints. Scheduled results are cached back onto the
project for display (pinned by `schedule_writes_cached_values_back_to_the_project`)
and survive a JSON round trip (`schedule_round_trips_through_json`).

A call validates the network first, then runs one forward pass (earliest
dates), one backward pass (latest dates), and derives float and the critical
set. There is no iteration and no convergence loop: the same input always
produces the same schedule (`progress_rescheduling_is_deterministic`).

Graph errors are rejected, not silently repaired:

- Duplicate activity and relationship identifiers are rejected
  (`duplicate_activity_ids_are_rejected`).
- A relationship naming an activity that does not exist is rejected
  (`unknown_activity_is_rejected`).
- A cycle is reported with its full path (`cycle_is_reported_with_the_path`),
  including a self loop (`self_loop_is_reported_as_a_cycle`). The engine never
  blocks or hangs on a cyclic graph.
- An activity pointing at a missing WBS node is rejected
  (`unknown_wbs_reference_is_rejected`).
- An activity selecting a named calendar that does not exist is rejected
  (`unknown_calendar_selection_is_rejected`).

An empty project schedules trivially to its start date
(`empty_project_schedules_to_its_start`).

## Units and conventions

- All durations and float values are whole **working days** on the activity's
  calendar. Zero means a milestone (`milestones_have_zero_duration`).
- Durations are inclusive: an activity of duration 1 starting on Monday
  finishes on Monday, and a zero-lag finish-to-start link therefore starts the
  successor on the **next** working day (`fs_link_with_lag_is_the_canonical_slice`).
- The project start date is normalised forward to the next working day when it
  falls on a weekend (`project_start_on_weekend_moves_to_next_working_day`).
- Project holidays shift work out (`holidays_are_respected_by_the_engine`).
- The worked examples assert these conventions against hand-checked calendar
  dates: inclusive durations, the next-working-day FS start and the critical
  set in `aace_style_two_chain_cpm_with_ss_ff_and_lead`; holiday shifts with
  calendar dates in `calendar_exceptions_push_work_across_two_holidays`.

## Forward pass

The forward pass computes the earliest start (`ES`) and earliest finish
(`EF`) of every activity in topological order. Each relationship imposes a
lower bound on the successor. With `lag` in working days (negative lag is a
lead):

| Type | Meaning | Forward constraint |
|------|---------|--------------------|
| FS   | Finish-to-start | `ES_succ >= EF_pred + 1 + lag` |
| SS   | Start-to-start  | `ES_succ >= ES_pred + lag` |
| FF   | Finish-to-finish | `EF_succ >= EF_pred + lag` |
| SF   | Start-to-finish | `EF_succ >= ES_pred + lag` |

The `+ 1` in FS is the conventional CPM reading of "the successor begins the
working day after the predecessor finishes". Each bound is pinned by a test:

- FS with lag: `fs_link_with_lag_is_the_canonical_slice`
- SS: `ss_link_uses_predecessor_start`
- FF: `ff_link_uses_predecessor_finish`
- SF: `sf_link_uses_predecessor_start`
- Negative lag as a lead: `negative_lag_becomes_a_lead`

The worked example `aace_style_two_chain_cpm_with_ss_ff_and_lead` combines
SS+lag, FS+lead and FF+lag in one six-activity network and asserts the
hand-computed early and late dates of every activity, so the link arithmetic
rules are pinned together against calendar dates.

When the lower bounds would be violated by an explicit constraint (below), the
constraint wins where it is a pin, and the forward result is the maximum of
network and constraint dates.

## Calendars

- Every activity runs on the project default calendar or on a named calendar
  of its own. A six-day workweek behaves as its calendar says, including
  across links (`successor_uses_its_own_calendar_for_start_and_finish`).
- When a relationship crosses calendars, the **successor's** calendar governs
  the forward pass (when the successor may start or finish) and the
  **predecessor's** calendar governs the backward pass (how late it may
  finish). This keeps every activity's dates on its own working days
  (`successor_uses_its_own_calendar_for_start_and_finish`; decision D6).
- A holiday on a named calendar does not affect the default calendar
  (`holiday_on_named_calendar_does_not_affect_default_calendar`).
- An activity calendar may start before the default calendar's origin
  (`activity_calendar_can_start_before_default_calendar_origin`).
- Calendar arithmetic saturates rather than panicking at extreme dates
  (`resource_analysis_survives_the_maximum_date`).
- The calendar-exception worked example
  `calendar_exceptions_push_work_across_two_holidays`
  (`crates/core/tests/known_schedules.rs`) walks a two-holiday week day by
  day and asserts the expected calendar dates.

## Backward pass, total float, free float

The backward pass computes the latest start (`LS`) and latest finish (`LF`)
by walking the same network from the project finish, using the predecessor's
calendar for cross-calendar links.

- **Total float** = `LS - ES` in working days
  (`total_and_free_float_are_computed`).
- **Free float** is the smallest slack the activity's outgoing links leave
  before pushing any successor's early dates, floored at zero. For a terminal
  activity (no successors) free float equals total float
  (`total_and_free_float_are_computed`).
- The link-aware slack uses the same link arithmetic as the forward pass
  (FS subtracts the extra `+ 1`), so free float never promises a delay the
  network would not allow (`total_and_free_float_are_computed`).
- The worked example `aace_style_two_chain_cpm_with_ss_ff_and_lead` asserts
  hand-computed total and free float for all six activities of a network that
  mixes SS+lag, FF and a lead, including the distinct total-versus-free-float
  case on the SS-fed chain (`crates/core/tests/known_schedules.rs`).

## Critical path and the driving chain

- An activity is **critical** when its total float is zero or negative
  (`total_and_free_float_are_computed`).
- The reported **critical path** is the critical activities ordered by early
  start, ties broken by activity id (`total_and_free_float_are_computed`
  asserts the ordered path).
- The programme audit separately proves the critical path *drives the finish*
  by nudging the last-finishing critical activity and checking the finish
  moves by the full amount
  (`the_critical_path_test_passes_on_a_driving_chain` in
  `crates/core/src/audit.rs`).

**Driving chain is a different set.** The Gantt's "Show driving chain (longest
path)" toggle (GUI-007, persisted in `GlobalSettings::show_driving_chain`)
walks backwards from the terminal activities through the predecessors whose
early dates equal the successor's early dates for that link type (FS: `ES_succ
== EF_pred`, SS: `ES_succ == ES_pred`, FF: `EF_succ == EF_pred`, SF: `EF_succ
== ES_pred`). It highlights the chain that determines the project duration,
which is not always identical to the zero-float set once constraints or ALAP
dates enter. Driving-chain bars use the accent colour; critical bars stay red
(implementation in `crates/ui-egui/src/lib.rs`, `driving_chain` construction
near the Gantt renderer).

## Constraints

Every activity carries one constraint. Codes below are the stable codes used
by project files and interchange formats (`Constraint::code()` in
`crates/core/src/model.rs`).

| Code | Constraint | Effect |
|------|------------|--------|
| asap | As soon as possible (default) | Early dates; no date bound |
| alap | As late as possible | Scheduled at its late dates, pulled back only where a successor's scheduled date would be violated |
| snet | Start no earlier than | Raises the forward-pass start |
| fnet | Finish no earlier than | Raises the forward-pass dates |
| snlt | Start no later than | Caps the backward-pass start |
| fnlt | Finish no later than | Caps the backward-pass dates |
| mso  | Must start on | Pins start in both passes |
| mfo  | Must finish on | Pins finish in both passes |

Date bounds are inclusive and live on the activity's own calendar: a lower
bound moves forward to the next working day, an upper bound moves backward to
the previous working day (`constraint_dates_use_the_activity_calendar`).

- SNET delays the activity: `start_no_earlier_than_delays_the_activity`.
- FNET raises the forward dates: `finish_no_earlier_than_raises_the_forward_dates`.
- FNLT caps the late dates: `finish_no_later_than_caps_late_dates`.
- SNLT limits float: `start_no_later_than_limits_float`.
- An upper bound the earliest feasible schedule already misses is a hard error
  (`SchedError::ConstraintViolated`), never silent negative float:
  `an_unsatisfiable_upper_bound_is_reported`.

**Mandatory pins (MSO, MFO) are start-typed and finish-typed respectively, and
they keep that rounding in both passes.** The forward and backward passes
therefore pin the identical working day and the activity carries zero total
float, even when the constraint date falls on a non-working day (decision D10,
D29):

- MSO on a weekend rounds forward in both passes:
  `must_start_on_a_weekend_rounds_forward_in_both_passes`.
- MFO on a weekend rounds backward in both passes:
  `must_finish_on_a_weekend_rounds_back_in_both_passes`.

The worked example `snlt_milestone_and_fnet_finish_override_the_passes`
(`crates/core/tests/known_schedules.rs`) pins the D10 rounding on both bound
kinds at once: an SNLT milestone whose Saturday bound rounds backward to the
previous working day, and an FNET finish whose Saturday bound rounds forward
to the next working day, with hand-computed early and late dates showing the
constraints overriding the forward pass and reshaping float.

**ALAP never delays anything else.** Precedence wins over the ALAP
preference:

- ALAP uses late dates without delaying the project:
  `alap_uses_late_dates_without_delaying_the_project`.
- An ALAP predecessor does not delay an ASAP successor:
  `alap_predecessor_does_not_delay_an_asap_successor`.
- An ALAP successor moves to its late date: `alap_successor_moves_to_its_late_date`.

## Progress-driven scheduling

`schedule_with_progress(project, data_date)` re-schedules a project that has
recorded actuals and percent complete. The plain `schedule()` ignores recorded
progress (`the_plain_schedule_still_ignores_recorded_progress`).

- A complete activity is pinned to its recorded dates and drives its
  successor: `a_complete_activity_is_pinned_and_drives_its_successor`
  (`a_complete_milestone_is_pinned_to_its_recorded_date` for milestones).
- An in-progress activity re-schedules its outstanding work from the data
  date: `an_in_progress_activity_reschedules_its_outstanding_work_from_the_data_date`.
- Outstanding work is measured by remaining duration, which rounds up and
  never drops to zero while unfinished:
  `remaining_duration_rounds_up_and_never_drops_to_zero_while_unfinished`.
- A not-started activity is never scheduled before the data date:
  `a_not_started_activity_is_never_scheduled_before_the_data_date`.
- A successor of an in-progress activity follows the outstanding finish:
  `a_successor_of_an_in_progress_activity_follows_the_outstanding_finish`.
- Float is measured on outstanding work: complete activities report zero
  float; in-progress float covers the remaining duration
  (`a_project_without_progress_matches_the_plain_schedule_at_the_start_date`
  pins the no-progress baseline).
- Progress state is derived from the recorded facts, never stored
  (`progress_state_is_derived_from_the_recorded_facts`).
- Mandatory pins apply to not-started work only; recorded actual dates are
  never moved by a constraint:
  `must_finish_on_a_weekend_rounds_back_in_progress_mode`,
  `must_start_on_a_weekend_rounds_forward_in_progress_mode`,
  `a_mandatory_pin_overrides_network_logic_in_progress_mode`,
  `a_mandatory_pin_never_moves_recorded_actuals`.
- Cycles are still rejected in progress mode:
  `progress_rescheduling_still_rejects_a_cycle`; an empty project
  reschedules to its origin (`an_empty_project_reschedules_to_its_origin`).

The audit's critical-path check uses `schedule_with_minimum_starts`, whose
minimum starts behave like a SNET that is never violated: they raise the
forward pass and leave the backward pass on the real schedule (documented on
`schedule_with_minimum_starts` in `crates/core/src/engine.rs`).

## Earned value

Earned-value analysis is a separate analysis from the schedule:
`evm_metrics(project, baseline, status_date)` reads recorded actuals against a
captured baseline at the status date and returns PV/EV/AC plus the derived
indices. The schedule itself forecasts nothing (see the non-goals below).

The reconciled worked example lives in `crates/core/tests/known_evm.rs`
(v0.32.0, gate 4): a cost-loaded four-activity programme with a captured
baseline and real progress at a mid-programme status date, reconciling
BAC/PV/EV/AC/CV/SV/CPI/SPI/EAC/TCPI/VAC for the whole programme against hand-computed numbers. Three tests pin the rules:

- `cost_loaded_programme_reconciles_against_hand_computation` — every metric
  reconciles against hand computation. PV is prorated against the baseline
  calendar in working days, EV = BAC x percent_complete, EAC = BAC / CPI
  (with a BAC fallback), TCPI = (BAC - EV) / (BAC - AC), VAC = BAC - EAC.
- `cost_loaded_programme_baseline_pv_matches_per_activity_proration` —
  per-activity planned value is prorated against the baseline calendar: each
  activity accrues only its share of working days elapsed since its own
  baseline start, and PV reaches the full BAC once the baseline has fully
  elapsed.
- `zero_cost_and_complete_activity_pin_none_conventions` — the
  zero-denominator conventions: CPI is None when AC = 0 and SPI is None when
  PV = 0; EAC falls back to BAC rather than dividing by an undefined CPI.

Every asserted metric carries a step-by-step hand-computation comment beside
its assertion, mirroring the known-schedule pattern. Spec:
[`docs/specs/v0.32.0-evm-worked-example.spec.md`](specs/v0.32.0-evm-worked-example.spec.md).

## Resource capacity

Resource capacity is a reporting concern, not a scheduling constraint: the
schedule is built without resources (see the non-goals below), and the
assigned units are then reconciled against each resource's per-day capacity.
Units are basis points of one whole unit per working day (`10_000` is one
unit, see `FULL_UNITS`); a resource's `capacity` states the units it can
supply on one working day. A day is over-allocated when the summed assigned
units exceed the capacity, which the audit reports as `AUDIT-OVERLOAD`
(`CheckId::ResourceOverload`, Resources category); the tolerance above
capacity is configurable in `AuditConfig`
(`overload_tolerance_units_bp`, default 0). Exactly-at-capacity days are not
over-allocations. The time-phased curve of per-day units and cost per
resource lands in the Markdown report, and the daily cost bill derives from
the D25 rate table (`rate_on` per day, per-assignment overrides honoured).

The reconciled worked example lives in `crates/core/tests/known_resources.rs`
(v0.35.0, gate 4): a two-resource four-activity FS chain (Crew capacity 1,
Crane capacity 2) where activity B on Monday 12 January carries 2.00 units
of Crew against the capacity of 1.00 - the seeded overload, with the finding
asserting measured units 2.00 against capacity 1.00 - while every other day
sits at or under capacity, including five exactly-at-capacity days that must
pass with no finding. The daily units reconcile against the assignment model
(Crew 170_000, Crane 210_000 basis-point units) and the daily cost bill
reconciles against the D25 arithmetic (Crew 8_500, Crane 18_900, total
27_400 minor units). Every asserted number carries a step-by-step
hand-computation comment beside its assertion. Spec:
[`docs/specs/v0.35.0-resource-curves.spec.md`](specs/v0.35.0-resource-curves.spec.md).

## What the engine does not do (non-goals)

- **No resource leveling in the schedule.** `schedule()` never delays an
  activity because a resource is over-allocated. Leveling is a separate,
  opt-in analysis, `level_resources()`, with its own pinned behaviour
  (`leveling_delays_the_later_activity_that_over_allocates_a_resource`,
  `leveling_keeps_dependencies_intact`,
  `leveling_a_feasible_schedule_changes_nothing`) and its own performance
  guard (`leveling_one_hundred_parallel_activities_stays_fast`). Resource
  load is reported, not resolved, by `resource_histogram` and
  `resource_conflicts`
  (`resource_histogram_counts_assigned_days`,
  `resource_conflicts_report_every_over_allocated_day`).
- **No stochastic durations.** There is no Monte Carlo, no simulation and no
  probability distribution anywhere in the engine: one duration per activity,
  one deterministic answer (`progress_rescheduling_is_deterministic`).
- **No earned-value projections in the schedule.** `evm_metrics()` computes
  PV/EV/AC and the derived indices from a baseline as a separate analysis;
  the schedule itself forecasts nothing
  (`evm_metrics_prorate_planned_value_by_the_baseline_schedule`,
  `evm_metrics_reach_full_planned_value_when_the_baseline_is_complete`,
  `evm_metrics_without_a_baseline_have_no_planned_value`).
- **No iterative scheduling loops.** One forward pass and one backward pass
  per call; large networks stay fast by construction
  (`ten_thousand_activities_schedule_quickly`).
- **Baselines are immutable.** Captured baselines are snapshots that progress
  updates cannot mutate
  (`baseline_snapshots_are_immutable_after_progress_updates`,
  `baseline_capture_records_the_scheduled_dates`,
  `baseline_capture_skips_activities_that_cannot_be_scheduled`).

## Where to read more

- File formats and what each interchange format preserves:
  [`docs/file-format.md`](file-format.md).
- Day-to-day commands: [`docs/usage.md`](usage.md).
- Engine design decisions: `DECISIONS.md` (D6 calendars, D9 derived fields,
  D10 and D29 constraint pins).
