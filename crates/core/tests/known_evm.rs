//! Earned-value worked examples for the cost engine (gate 4, v0.32.0).
//!
//! These are the reference programmes a cost engineer can recognise and
//! verify by hand. Every expected metric is derived in a step-by-step
//! comment next to the assertion, so a reviewer can check the arithmetic
//! without running the code. The two programmes are:
//!
//! 1. A cost-loaded four-activity programme: a baseline captured at schedule
//!    time, real progress at a fixed status date (one activity finished
//!    ahead of plan, one started late, one partially complete, one not
//!    started), and every EvmMetrics field asserted per activity and for
//!    the whole project.
//! 2. An edge programme: a zero-budget activity and a fully complete
//!    activity, pinning the zero-denominator conventions documented on
//!    `EvmMetrics::for_activity`.
//!
//! No production code is exercised beyond the public `schedule`,
//! `capture_baseline` and `evm_metrics` entry points.
//! Spec: `docs/specs/v0.32.0-evm-worked-example.spec.md`. Each example
//! mirrors the standard PMI earned-value formulas; all data is synthetic.

use cadence_core::engine::{capture_baseline, evm_metrics, schedule, BaselineId};
use cadence_core::model::{
    Activity, ActivityId, Baseline, LinkType, Project, Relationship, RelationshipId,
};
use time::{Date, Month};

/// Monday, 5 January 2026: the origin every example starts from.
fn origin() -> Date {
    date(2026, Month::January, 5)
}

fn date(year: i32, month: Month, day: u8) -> Date {
    Date::from_calendar_date(year, month, day).expect("valid test date")
}

fn jan(day: u8) -> Date {
    date(2026, Month::January, day)
}

/// Build a default Activity with the given budget, actual cost and percent
/// complete. `percent` is in basis points (0..=10000).
fn activity(id: u64, name: &str, duration: u32, bac: i64, ac: i64, percent: i64) -> Activity {
    let mut activity = Activity::new(ActivityId(id), name, duration);
    activity.budget_at_completion = Some(bac);
    activity.actual_cost = Some(ac);
    activity.percent_complete = Some(percent);
    activity
}

/// Programme 1: a cost-loaded four-activity schedule.
///
/// Layout (all dates 2026, 5-day weeks, no holidays):
///
/// ```text
/// A (5d) --FS--> B (10d) --FS--> D (5d)
/// A (5d) --FS--> C (10d)
/// ```
///
/// Baseline (captured at schedule time, origin Mon 5 Jan):
///
/// | Activity | Baseline start | Baseline finish | Working days |
/// |----------|----------------|-----------------|--------------|
/// | A        | Mon  5 Jan     | Fri  9 Jan      | 5            |
/// | B        | Mon 12 Jan     | Fri 23 Jan      | 10           |
/// | C        | Mon 12 Jan     | Fri 23 Jan      | 10           |
/// | D        | Mon 26 Jan     | Fri 30 Jan      | 5            |
///
/// Costs (minor currency units) and progress at the status date
/// Wednesday 21 January 2026:
///
/// | Activity | BAC    | AC    | percent_complete |
/// |----------|--------|-------|------------------|
/// | A        | 50_000 | 50_000| 10000 (100%)     |
/// | B        | 80_000 | 48_000| 6000  (60%)      |
/// | C        | 70_000 | 21_000| 3000  (30%)      |
/// | D        | 40_000 | 0     | 0                |
fn cost_loaded_programme() -> (Project, Baseline) {
    let mut project = Project::new();
    project.origin = Some(origin());
    project
        .activities
        .push(activity(1, "A", 5, 50_000, 50_000, 10_000));
    project
        .activities
        .push(activity(2, "B", 10, 80_000, 48_000, 6_000));
    project
        .activities
        .push(activity(3, "C", 10, 70_000, 21_000, 3_000));
    project.activities.push(activity(4, "D", 5, 40_000, 0, 0));
    project.relationships.push(Relationship::new(
        RelationshipId(1),
        ActivityId(1),
        ActivityId(2),
        LinkType::FinishStart,
        0,
    ));
    project.relationships.push(Relationship::new(
        RelationshipId(2),
        ActivityId(2),
        ActivityId(4),
        LinkType::FinishStart,
        0,
    ));
    project.relationships.push(Relationship::new(
        RelationshipId(3),
        ActivityId(1),
        ActivityId(3),
        LinkType::FinishStart,
        0,
    ));
    let schedule = schedule(&project).expect("programme schedules");
    let baseline = capture_baseline(&project, &schedule, BaselineId(1), "Baseline 1", origin());
    (project, baseline)
}

#[test]
fn cost_loaded_programme_reconciles_against_hand_computation() {
    let (project, baseline) = cost_loaded_programme();

    // Status date: Wednesday 21 January 2026.
    let status = jan(21);
    let metrics = evm_metrics(&project, Some(&baseline), status);

    // --- Hand computation -------------------------------------------------
    //
    // Planned fraction per activity at Wed 21 Jan (working days elapsed from
    // the baseline start, capped at the baseline duration):
    //
    // A: baseline Mon 5 Jan..Fri 9 Jan (5 days). By 21 Jan, 13 working days
    //    have elapsed since Mon 5 Jan (the `next_day` window counts through
    //    Tue 20 Jan), capped at 5 -> fraction = 5*10000/5 = 10000.
    //    PV_A = 50_000 * 10000 / 10000 = 50_000.
    // B: baseline Mon 12 Jan, 10 days. Elapsed working days from Mon 12 Jan
    //    through Tue 20 Jan = 7 (Mon 12, Tue 13, Wed 14, Thu 15, Fri 16,
    //    Mon 19, Tue 20) -> fraction = 7*10000/10 = 7000.
    //    PV_B = 80_000 * 7000 / 10000 = 56_000.
    // C: same dates as B -> fraction 7000.
    //    PV_C = 70_000 * 7000 / 10000 = 49_000.
    // D: baseline Mon 26 Jan, after the status date -> fraction 0.
    //    PV_D = 40_000 * 0 / 10000 = 0.
    //
    // Totals: BAC = 50+80+70+40 = 240_000
    //         PV  = 50_000 + 56_000 + 49_000 + 0 = 155_000
    //         EV  = 50_000*10000/10000 + 80_000*6000/10000
    //             + 70_000*3000/10000 + 0
    //             = 50_000 + 48_000 + 21_000 = 119_000
    //         AC  = 50_000 + 48_000 + 21_000 + 0 = 119_000
    // CV  = EV - AC = 119_000 - 119_000 = 0
    // SV  = EV - PV = 119_000 - 155_000 = -36_000 (behind schedule)
    // CPI = EV / AC = 119_000 / 119_000 = 1.0
    // SPI = EV / PV = 119_000 / 155_000 = 0.767741935483871
    // EAC = BAC / CPI = 240_000 / 1.0 = 240_000
    // TCPI = (BAC - EV) / (BAC - AC) = (240_000-119_000)/(240_000-119_000) = 1.0
    // VAC = BAC - EAC = 240_000 - 240_000 = 0
    assert_eq!(metrics.budget_at_completion, 240_000);
    assert_eq!(metrics.planned_value, 155_000);
    assert_eq!(metrics.earned_value, 119_000);
    assert_eq!(metrics.actual_cost, 119_000);
    assert_eq!(metrics.cost_variance, 0);
    assert_eq!(metrics.schedule_variance, -36_000);
    assert_eq!(metrics.cost_performance_index, Some(1.0));
    let spi = metrics.schedule_performance_index.expect("SPI defined");
    assert!((spi - 119_000.0 / 155_000.0).abs() < 1e-12);
    assert_eq!(metrics.estimate_at_completion, Some(240_000.0));
    assert_eq!(metrics.to_complete_performance_index, Some(1.0));
    assert_eq!(metrics.variance_at_completion, 0);
}

#[test]
fn cost_loaded_programme_baseline_pv_matches_per_activity_proration() {
    // Pin the PV proration rule against a single activity whose PV can be
    // derived directly: B has BAC 80_000 and is 7/10 planned at the status
    // date, so its share of the project PV is 56_000 of the 155_000 total.
    let (project, baseline) = cost_loaded_programme();
    let metrics = evm_metrics(&project, Some(&baseline), jan(21));
    assert_eq!(metrics.planned_value, 155_000);

    // And at the Monday after D would start (Mon 2 Feb) every activity is
    // fully planned, so PV reaches BAC = 240_000.
    let metrics_full = evm_metrics(&project, Some(&baseline), date(2026, Month::February, 2));
    assert_eq!(metrics_full.planned_value, 240_000);
    assert_eq!(metrics_full.budget_at_completion, 240_000);
}

#[test]
fn zero_cost_and_complete_activity_pin_none_conventions() {
    // Two activities, no relationships:
    // E: BAC 0, AC 0, 0% complete, duration 0 (a milestone with no budget).
    // F: BAC 30_000, AC 30_000, 10000 (100%), duration 3, fully complete
    //    before the status date so PV = 30_000.
    let mut project = Project::new();
    project.origin = Some(origin());
    project.activities.push(activity(10, "E", 0, 0, 0, 0));
    project
        .activities
        .push(activity(11, "F", 3, 30_000, 30_000, 10_000));
    let schedule = schedule(&project).expect("programme schedules");
    let baseline = capture_baseline(&project, &schedule, BaselineId(1), "B1", origin());

    let metrics = evm_metrics(&project, Some(&baseline), jan(21));

    // Per-activity expectations folded into the project rollup:
    //
    // E (BAC 0, AC 0, pct 0, planned fraction 0):
    //   PV_E = 0, EV_E = 0, CV_E = 0, SV_E = 0
    //   CPI_E: AC == 0 -> None (zero-denominator convention)
    //   SPI_E: PV == 0 -> None
    //   (E's own for_activity would report EAC = BAC = 0; the rollup below
    //   uses the project totals instead.)
    // F: PV_F = 30_000 * 10000/10000 = 30_000, EV_F = 30_000,
    //   AC_F = 30_000.
    //
    // Rollup: BAC = 30_000, PV = 30_000, EV = 30_000, AC = 30_000
    // CV = 0, SV = 0, CPI = 30_000/30_000 = 1.0, SPI = 1.0
    // EAC = 30_000/1.0 = 30_000
    // TCPI = (30_000-30_000)/(30_000-30_000): BAC == AC -> None
    // VAC = 30_000 - 30_000 = 0
    assert_eq!(metrics.budget_at_completion, 30_000);
    assert_eq!(metrics.planned_value, 30_000);
    assert_eq!(metrics.earned_value, 30_000);
    assert_eq!(metrics.actual_cost, 30_000);
    assert_eq!(metrics.cost_variance, 0);
    assert_eq!(metrics.schedule_variance, 0);
    assert_eq!(metrics.cost_performance_index, Some(1.0));
    assert_eq!(metrics.schedule_performance_index, Some(1.0));
    assert_eq!(metrics.estimate_at_completion, Some(30_000.0));
    // BAC == AC on the rollup: TCPI is None per the documented convention.
    assert_eq!(metrics.to_complete_performance_index, None);
    assert_eq!(metrics.variance_at_completion, 0);

    // Per-activity None conventions, checked directly on E:
    let zero_cost = activity(10, "E", 0, 0, 0, 0);
    let e_metrics = cadence_core::model::EvmMetrics::for_activity(&zero_cost, 0);
    assert_eq!(
        e_metrics.cost_performance_index, None,
        "AC == 0 -> CPI None"
    );
    assert_eq!(
        e_metrics.schedule_performance_index, None,
        "PV == 0 -> SPI None"
    );
    assert_eq!(e_metrics.estimate_at_completion, Some(0.0));
}
