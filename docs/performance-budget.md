# Performance budget (gate 7)

Stated budgets for the operations that decide whether "large programmes
remain responsive on modest hardware" is true. The gate definition lives in
[`future-expansion.md`](future-expansion.md); this page is the measurement
record behind it. Spec:
[`specs/v0.34.0-performance-budget.spec.md`](specs/v0.34.0-performance-budget.spec.md).

## Budget rule

Every budget catches an **algorithmic regression, not runner speed**. The
four CI platforms (ubuntu-latest, ubuntu-24.04-arm, macos-latest,
windows-latest) time the same code very differently — the first multi-OS
run measured the resource analysis at 852 ms on macOS against a 750 ms
budget while Linux ran the same code far quicker — so each budget sits well
above the slowest platform's measured time. A budget that fails means the
code changed its complexity class, not that a runner was slow.

Fixtures are synthetic and identical in shape across gates: a
10,000-activity, 9,999-relationship finish-to-start chain starting
Monday 5 January 2026 on a five-day-week calendar, unless stated.

## The budgets

| Operation | Fixture | Budget | Enforced by |
|---|---|---:|---|
| Schedule | 10,000 activities, 9,999 FS relationships | 1,000 ms | `ten_thousand_activities_schedule_quickly`, `crates/core/src/engine.rs` |
| Resource analysis | 10,000 activities, one crew, 10,000 committed days | 2,000 ms | `resource_analysis_scales_to_ten_thousand_committed_days`, `crates/core/src/engine.rs` |
| Leveling | 100 parallel activities, 4 one-unit crews | 3,000 ms | `leveling_one_hundred_parallel_activities_stays_fast`, `crates/core/src/engine.rs` |
| Save | 10,000-activity fixture | 5,000 ms | `save_ten_thousand_activities_stays_fast`, `crates/persistence/tests/performance.rs` |
| Save + load round trip | 10,000-activity fixture | 10,000 ms | `load_round_trip_ten_thousand_activities_stays_fast`, `crates/persistence/tests/performance.rs` |
| Markdown report | 10,000-activity fixture, status date 20 January 2026 | 5,000 ms | `markdown_report_ten_thousand_activities_stays_fast`, `crates/core/tests/performance.rs` |
| PDF report | 10,000-activity fixture, status date 20 January 2026 | 15,000 ms | `pdf_report_ten_thousand_activities_stays_fast`, `crates/core/tests/performance.rs` |

Budget headroom rationale:

- **Schedule / resource analysis / leveling:** unchanged since they were
  introduced; the resource-analysis budget carries the widest margin
  because macOS was the slowest observed platform.
- **Save / round trip:** SQLite insert cost dominates and scales with row
  count; the round trip adds migration validation on load, hence twice the
  save budget.
- **Reports:** the PDF writer is the slowest leg of the report path
  (layout plus embedding), hence the widest budget of all seven.

## First-run measurements

Recorded from CI runs that introduced each gate (measured-only rule, same
convention as [`tokens.md`](tokens.md)):

| Gate | Run | Measured |
|---|---|---:|
| Save | [51930385514](https://github.com/Perchemop/cadence/actions/runs/51930385514) (perf-measure job, ubuntu-latest, 2026-12-26) | 1,340 ms |
| Save + load round trip | 51930385514 (perf-measure job, ubuntu-latest, 2026-12-26) | 1,402 ms |
| Markdown report | 51930385514 (perf-measure job, ubuntu-latest, 2026-12-26) | 540 ms |
| PDF report | 51930385514 (perf-measure job, ubuntu-latest, 2026-12-26) | 538 ms |

The four figures above were measured with the `perf-measure` CI job
(workflow_dispatch only), which runs the persistence and report gates with
`--nocapture` so the printed millisecond values land in the job log. All four
come in well under their budgets (save 1,340 / 5,000 ms, round trip 1,402 /
10,000 ms, markdown 540 / 5,000 ms, PDF 538 / 15,000 ms), confirming the
budgets leave room for slower platforms without masking a regression.

The three engine gates have run green on every push since the performance
work landed; their first recorded multi-platform measurement is the
macOS 852 ms resource-analysis figure quoted above.

## Non-goals

- No per-hardware promises: "modest hardware" is covered by the
  algorithmic-scaling reading of the gate; real-machine proofs stay with
  the packaging gate.
- No GUI frame-time measurement: the table and Gantt are virtualised and
  cached by design; measuring egui frame time in CI would test the
  runner's GPU, not Cadence.
- No benchmarking harness: CI wall-clock gates already catch the
  regression class this gate cares about.
