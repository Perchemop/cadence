# Next Slice After v0.30.0 — Known-Schedule Worked Examples for the CPM Engine (Gate 2)

**Status:** DRAFT for the next slice (placed 2026-12-19 by nautilus during the
gate 10 CI hold, at the coordinator's request). Version number is confirmed
when the slice is cut, after v0.30.0 ships; rename this file to
`v0.31.0-known-schedules.spec.md` (or whatever the train number is) at slice
start. Grounded in the engine API as of the v0.30.0 line
(`crates/core/src/engine.rs`, entry points `schedule`,
`schedule_with_minimum_starts`, `schedule_with_progress`).

## Problem

Gate 2 (scheduling correctness) asks for reconciliation against *known published
schedules* with hand-checked dates, not only internal consistency. The engine
today has 20+ unit and property tests (`fs_link_with_lag_is_the_canonical_slice`,
`ss_link_uses_predecessor_start`, `ff_link_uses_predecessor_finish`,
`sf_link_uses_predecessor_start`, `negative_lag_becomes_a_lead`,
`total_and_free_float_are_computed`, `holidays_are_respected_by_the_engine`,
`cycle_is_reported_with_the_path`, ...) but none of them is a small programme a
human scheduler can recognise and verify by hand. `docs/next-steps.md` gate 2:
"A worked example with expected dates (including a lead, a constraint and a
calendar exception) would close it."

## Deliverables

### D1 — Worked-example test suite `crates/core/tests/known_schedules.rs`

Three hand-checked reference programmes, each asserted date-by-date:

1. **AACE-style 6-activity demo** (FS network with one SS+lag and one FF link,
   one negative-lag lead). Expected early start/finish, late start/finish,
   total float and free float for every activity, computed by hand and stated
   in a table next to the assertions. Critical path named.
2. **Constraint programme**: same base network plus an SNLT milestone and an
   FNET finish; expected dates show the constraint overriding the forward pass
   and float changing on non-constrained activities. Pins the D10/D29 rounding
   documented in `docs/scheduling-method.md`.
3. **Calendar-exception programme**: 5-day week with two holidays; durations in
   working days, expected calendar dates account for the exceptions. Reuses the
   `holidays_are_respected_by_the_engine` calendar fixtures.

Every expected value must be derived in a comment in the test file (hand pass,
step by step), so a reviewer can verify the arithmetic without running code.
Each example names the published-style source pattern it mirrors (textbook CPM
network, no proprietary data).

### D2 — Cross-check against `docs/scheduling-method.md`

The examples must agree with every rule stated in the scheduling-method
document. Where an example pins a rule, the doc gains a pointer to the example
test (same pattern as the engine-test pinning used in v0.30.0).

### D3 — Gate bookkeeping

- `docs/next-steps.md` gate 2 row: closed with the v0.31.0 notes.
- `docs/gaps.md` scheduling-correctness row: resolved with completion notes.
- `ROADMAP.md` current-slice section updated.

## Acceptance

- `cargo test -p cadence-core --test known_schedules` passes in CI.
- Every asserted date is traceable to a hand-computation comment.
- No production code changes; test + docs slice only.
- Pre-release gates (vibecheck, ponytail) pass.

## Non-goals

- No new scheduling behaviour, no engine fixes discovered mid-slice (file a
  follow-up issue instead if an example exposes a bug).
- No Monte Carlo, no resource leveling, no EVM (gates 4/7 own those).
- No new interchange fields.

## Decisions (coordinator, 2026-12-19)

1. Version number: not assumed. The v0.30.0 train (gate 10) lands first; this
   slice is cut after it and named at slice start (owner sometimes reslices).
2. Constraints: the constraint programme uses **both SNLT and FNET**. They
   exercise different rounding paths (milestone ES clamping vs finish shift)
   and the D10/D29 rounding claims in `docs/scheduling-method.md` cover both;
   one class alone would leave the doc claim unpinned.
