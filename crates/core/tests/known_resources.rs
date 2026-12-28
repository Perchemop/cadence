//! Resource-curve worked examples for the scheduling engine (gate 4,
//! v0.35.0).
//!
//! These are the reference programmes a planner can recognise and verify by
//! hand. Every expected number is derived in a step-by-step comment next to
//! the assertion, so a reviewer can check the arithmetic without running the
//! code. The programme is a four-activity finish-to-start chain on two
//! resources where one day deliberately over-loads a resource (the
//! `AUDIT-OVERLOAD` finding, with the measured units and capacity asserted)
//! and the remaining days sit at or under capacity, including
//! exactly-at-capacity days that must pass with no finding. The resource
//! curve is reconciled twice: daily units against the assignment model, and
//! the daily cost bill against the D25 rate-table arithmetic.
//!
//! No production code is exercised beyond the public `schedule`,
//! `resource_histogram`, `resource_conflicts`, `audit` and
//! `resource_curve_report` entry points.
//! Spec: `docs/specs/v0.35.0-resource-curves.spec.md`. All data is synthetic.

use cadence_core::audit::{AuditConfig, CheckCategory, CheckId, CheckOutcome, Finding};
use cadence_core::engine::{resource_conflicts, resource_histogram, schedule};
use cadence_core::model::{
    Activity, ActivityId, LinkType, Project, Relationship, RelationshipId, Resource, ResourceId,
    FULL_UNITS,
};
use cadence_core::report::resource_curve_report;
use time::{Date, Month};

const CREW: ResourceId = ResourceId(1);
const CRANE: ResourceId = ResourceId(2);

/// Monday, 5 January 2026: the origin the chain starts from.
fn origin() -> Date {
    date(2026, Month::January, 5)
}

fn date(year: i32, month: Month, day: u8) -> Date {
    Date::from_calendar_date(year, month, day).expect("valid test date")
}

fn jan(day: u8) -> Date {
    date(2026, Month::January, day)
}

/// Build an activity assigned to both resources, with explicit per-resource
/// units in basis points (`10_000` is one whole unit).
fn assigned(id: u64, name: &str, duration: u32, crew_units: u32, crane_units: u32) -> Activity {
    let mut activity = Activity::new(ActivityId(id), name, duration);
    activity.resources = vec![CREW, CRANE];
    activity.set_units_for(CREW, crew_units);
    activity.set_units_for(CRANE, crane_units);
    activity
}

/// The worked programme: a four-activity FS chain on two resources.
///
/// Resources: Crew, capacity 1 unit per working day (10_000 basis points),
/// billed at 500 minor units per unit-day; Crane, capacity 2 units per
/// working day (20_000 basis points), billed at 900 minor units per unit-day.
///
/// Layout (all dates 2026, 5-day weeks, no holidays), a strict FS chain:
///
/// ```text
/// A (5d) --FS--> B (1d) --FS--> C (5d) --FS--> D (5d)
/// ```
///
/// | Activity | Scheduled start | Scheduled finish | Working days | Crew units | Crane units |
/// |----------|-----------------|------------------|--------------|------------|-------------|
/// | A        | Mon  5 Jan      | Fri  9 Jan       | 5            | 10_000     | 10_000      |
/// | B        | Mon 12 Jan      | Mon 12 Jan       | 1            | `crew_units_for_b` | 10_000 |
/// | C        | Tue 13 Jan      | Mon 19 Jan       | 5            | 10_000     | 10_000      |
/// | D        | Tue 20 Jan      | Mon 26 Jan       | 5            | 10_000     | 20_000      |
///
/// `crew_units_for_b` is the design knob: 20_000 (2.00 units) seeds exactly
/// one overload day against Crew's capacity 1; 10_000 makes every day sit at
/// or under capacity so the audit must pass.
fn curve_programme(crew_units_for_b: u32) -> Project {
    let mut project = Project::new("Resource curve programme", origin());
    project
        .resources
        .push(Resource::with_rate(CREW, "Crew", 1, 500));
    project
        .resources
        .push(Resource::with_rate(CRANE, "Crane", 2, 900));
    project
        .activities
        .push(assigned(1, "A", 5, FULL_UNITS, FULL_UNITS));
    project
        .activities
        .push(assigned(2, "B", 1, crew_units_for_b, FULL_UNITS));
    project
        .activities
        .push(assigned(3, "C", 5, FULL_UNITS, FULL_UNITS));
    project
        .activities
        .push(assigned(4, "D", 5, FULL_UNITS, 2 * FULL_UNITS));
    project.relationships.push(Relationship::new(
        RelationshipId(1),
        ActivityId(1),
        ActivityId(2),
        LinkType::Fs,
        0,
    ));
    project.relationships.push(Relationship::new(
        RelationshipId(2),
        ActivityId(2),
        ActivityId(3),
        LinkType::Fs,
        0,
    ));
    project.relationships.push(Relationship::new(
        RelationshipId(3),
        ActivityId(3),
        ActivityId(4),
        LinkType::Fs,
        0,
    ));
    project
}

/// Summed assignment units of one resource on one day of the histogram.
fn units_on(
    entries: &std::collections::BTreeMap<Date, Vec<cadence_core::engine::ResourceAssignment>>,
    day: Date,
    resource: ResourceId,
) -> u32 {
    entries
        .get(&day)
        .expect("day has assignments")
        .iter()
        .filter(|assignment| assignment.resource_id == resource)
        .map(|assignment| assignment.units)
        .sum()
}

#[test]
fn resource_curve_reconciles_against_hand_computation() {
    let project = curve_programme(2 * FULL_UNITS);
    let computed = schedule(&project).expect("programme schedules");

    // --- Hand computation: scheduled dates of the strict FS chain ---------
    //
    // A (5d): Mon 5 Jan..Fri 9 Jan. B (1d): Mon 12 Jan. C (5d): Tue 13 Jan
    // (the day after B) through Mon 19 Jan (Tue 13, Wed 14, Thu 15, Fri 16,
    // Mon 19). D (5d): Tue 20 Jan through Mon 26 Jan (Tue 20, Wed 21, Thu 22,
    // Fri 23, Mon 26).
    let result = |id: u64| {
        computed
            .activities
            .iter()
            .find(|result| result.id == ActivityId(id))
            .expect("activity scheduled")
    };
    assert_eq!(
        (result(1).scheduled_start, result(1).scheduled_finish),
        (jan(5), jan(9))
    );
    assert_eq!(
        (result(2).scheduled_start, result(2).scheduled_finish),
        (jan(12), jan(12))
    );
    assert_eq!(
        (result(3).scheduled_start, result(3).scheduled_finish),
        (jan(13), jan(19))
    );
    assert_eq!(
        (result(4).scheduled_start, result(4).scheduled_finish),
        (jan(20), jan(26))
    );

    // --- Hand computation: the daily resource curve ------------------------
    //
    // Crew units per working day (capacity 10_000 bp = 1.00 unit):
    //   Jan 5, 6, 7, 8, 9      (A): 10_000 -> exactly at capacity
    //   Jan 12                 (B): 20_000 -> 10_000 bp over capacity
    //   Jan 13, 14, 15, 16, 19 (C): 10_000 -> exactly at capacity
    //   Jan 20, 21, 22, 23, 26 (D): 10_000 -> exactly at capacity
    //
    // Crane units per working day (capacity 20_000 bp = 2.00 units):
    //   Jan 5-9, 12, 13-16, 19 (A, B, C): 10_000 -> under capacity
    //   Jan 20-23, 26          (D): 20_000 -> exactly at capacity
    //
    // 16 distinct working days carry usage: 5 (A) + 1 (B) + 5 (C) + 5 (D).
    let histogram = resource_histogram(&project, &computed);
    assert_eq!(histogram.days_with_usage(), 16);
    assert_eq!(units_on(&histogram.entries, jan(5), CREW), 10_000);
    assert_eq!(units_on(&histogram.entries, jan(12), CREW), 20_000);
    assert_eq!(units_on(&histogram.entries, jan(19), CREW), 10_000);
    assert_eq!(units_on(&histogram.entries, jan(26), CREW), 10_000);
    assert_eq!(units_on(&histogram.entries, jan(12), CRANE), 10_000);
    assert_eq!(units_on(&histogram.entries, jan(20), CRANE), 20_000);

    // --- Hand computation: the units reconciliation ------------------------
    //
    // Sum of daily units per resource must equal the assignment model's
    // totals (units x working days per activity):
    //   Crew:  A 10_000 x 5 = 50_000, B 20_000 x 1 = 20_000,
    //          C 10_000 x 5 = 50_000, D 10_000 x 5 = 50_000
    //          -> 50_000 + 20_000 + 50_000 + 50_000 = 170_000
    //   Crane: A 10_000 x 5 = 50_000, B 10_000 x 1 = 10_000,
    //          C 10_000 x 5 = 50_000, D 20_000 x 5 = 100_000
    //          -> 50_000 + 10_000 + 50_000 + 100_000 = 210_000
    let mut crew_units = 0u64;
    let mut crane_units = 0u64;
    for assignments in histogram.entries.values() {
        crew_units += u64::from(
            assignments
                .iter()
                .filter(|assignment| assignment.resource_id == CREW)
                .map(|assignment| assignment.units)
                .sum::<u32>(),
        );
        crane_units += u64::from(
            assignments
                .iter()
                .filter(|assignment| assignment.resource_id == CRANE)
                .map(|assignment| assignment.units)
                .sum::<u32>(),
        );
    }
    assert_eq!(crew_units, 170_000);
    assert_eq!(crane_units, 210_000);

    // --- Hand computation: the cost bill from the D25 rate table ----------
    //
    // Daily cost per assignment is units x rate_on(day) / 10_000, with the
    // flat rates Crew 500 and Crane 900 minor units per unit-day:
    //   Crew:  A 10_000 x 500 / 10_000 = 500/day over 5d = 2_500
    //          B 20_000 x 500 / 10_000 = 1_000 over 1d = 1_000
    //          C 500/day over 5d = 2_500
    //          D 500/day over 5d = 2_500
    //          -> 2_500 + 1_000 + 2_500 + 2_500 = 8_500
    //   Crane: A 10_000 x 900 / 10_000 = 900/day over 5d = 4_500
    //          B 900 over 1d = 900
    //          C 900/day over 5d = 4_500
    //          D 20_000 x 900 / 10_000 = 1_800/day over 5d = 9_000
    //          -> 4_500 + 900 + 4_500 + 9_000 = 18_900
    //
    // Grand total: 8_500 + 18_900 = 27_400 minor units.
    let mut crew_cost = 0i64;
    let mut crane_cost = 0i64;
    for (&day, assignments) in &histogram.entries {
        let crew_rate = project.resource(CREW).expect("Crew loaded").rate_on(day);
        let crane_rate = project.resource(CRANE).expect("Crane loaded").rate_on(day);
        for assignment in assignments {
            let cost = i64::from(assignment.units)
                * match assignment.resource_id {
                    CREW => crew_rate,
                    _ => crane_rate,
                }
                / i64::from(FULL_UNITS);
            if assignment.resource_id == CREW {
                crew_cost += cost;
            } else {
                crane_cost += cost;
            }
        }
    }
    assert_eq!(crew_cost, 8_500);
    assert_eq!(crane_cost, 18_900);

    // The curve's cost bill reconciles with the model's own time-phased cost
    // (the EVM-half D25 arithmetic): each activity charged at the day's
    // effective rate over its own working days - the days the histogram shows
    // that activity consuming resources. The full 16-day window must not be
    // handed to every activity: that bills activity B (1 working day) for all
    // 16 and inflates the total to 112_000.
    //   A: Crew 2_500 + Crane 4_500 = 7_000
    //   B: Crew 1_000 + Crane   900 = 1_900
    //   C: Crew 2_500 + Crane 4_500 = 7_000
    //   D: Crew 2_500 + Crane 9_000 = 11_500
    //   -> 7_000 + 1_900 + 7_000 + 11_500 = 27_400
    let phased: i64 = project
        .activities
        .iter()
        .map(|activity| {
            let days: Vec<Date> = histogram
                .entries
                .iter()
                .filter(|(_, assignments)| {
                    assignments
                        .iter()
                        .any(|assignment| assignment.activity_id == activity.id)
                })
                .map(|(day, _)| *day)
                .collect();
            activity.resource_cost_phased(&project.resources, &days)
        })
        .sum();
    assert_eq!(phased, crew_cost + crane_cost);
    assert_eq!(phased, 27_400);
}

#[test]
fn overload_check_fires_on_the_seeded_overload_day() {
    let project = curve_programme(2 * FULL_UNITS);
    let computed = schedule(&project).expect("programme schedules");
    let report = cadence_core::audit::audit(&project, &computed, None, &AuditConfig::default());

    // --- Hand computation --------------------------------------------------
    //
    // The only (day, resource) pair above capacity is (Mon 12 Jan, Crew):
    // required 20_000 bp (B alone, 2.00 units) against capacity 10_000 bp
    // (1.00 unit). Every other day is at or under capacity. So exactly one
    // resource-day conflict producing exactly one activity finding (B).
    //
    // The over-run is 20_000 - 10_000 = 10_000 bp = one whole unit, so the
    // default tolerance of 0 must fire, while a tolerance of one whole unit
    // must absorb the same day.
    assert_eq!(CheckId::ResourceOverload.code(), "AUDIT-OVERLOAD");
    let check = report
        .check(CheckId::ResourceOverload)
        .expect("capacity check present");
    assert_eq!(check.category, CheckCategory::Resources);
    assert_eq!(check.outcome, CheckOutcome::Fail);
    assert_eq!(
        check.measured.as_deref(),
        Some("1 resource-days over capacity on 1 resource-day conflicts")
    );
    assert_eq!(
        check.threshold.as_deref(),
        Some("no resource assigned more than capacity plus 0.00 units on any day")
    );
    assert_eq!(check.findings.len(), 1);
    match &check.findings[0] {
        Finding::Activity { id, name, detail } => {
            assert_eq!(*id, ActivityId(2));
            assert_eq!(name, "B");
            assert_eq!(
                detail,
                "needs 2.00 of 1.00 units of Crew on 2026-01-12, above capacity; \
                 reduce the assignment, re-level the schedule, or raise the \
                 capacity deliberately"
            );
        }
        Finding::Relationship { .. } => panic!("expected an activity finding"),
    }

    // A tolerance of exactly one whole unit (10_000 bp) absorbs the seeded
    // over-run: the measured 10_000 bp excess no longer exceeds the limit.
    let absorbed = AuditConfig {
        overload_tolerance_units_bp: FULL_UNITS,
        ..AuditConfig::default()
    };
    let relaxed = cadence_core::audit::audit(&project, &computed, None, &absorbed);
    let check = relaxed
        .check(CheckId::ResourceOverload)
        .expect("capacity check present");
    assert_eq!(check.outcome, CheckOutcome::Pass);
    assert_eq!(check.findings.len(), 0);
}

#[test]
fn exactly_at_capacity_days_pass_without_findings() {
    // Same chain with B loaded at 1.00 unit of Crew: every day sits at or
    // under capacity.
    //
    // Crew: 10_000 bp required on all 16 working days against capacity
    // 10_000 bp -> at capacity, never above. Crane: 10_000 bp on Jan 5-16
    // and 19 (11 days, under 20_000), 20_000 bp on Jan 20-23 and 26 (5 days,
    // exactly at capacity).
    //
    // At-capacity is not over-allocation: required <= capacity holds
    // everywhere, so no conflict and no finding may exist.
    let project = curve_programme(FULL_UNITS);
    let computed = schedule(&project).expect("programme schedules");
    assert!(
        resource_conflicts(&project, &computed).is_empty(),
        "at-capacity days are not conflicts"
    );

    let report = cadence_core::audit::audit(&project, &computed, None, &AuditConfig::default());
    let check = report
        .check(CheckId::ResourceOverload)
        .expect("capacity check present");
    assert_eq!(check.outcome, CheckOutcome::Pass);
    assert_eq!(
        check.measured.as_deref(),
        Some("0 resource-days over capacity on 0 resource-day conflicts")
    );
    assert!(check.findings.is_empty());
}

#[test]
fn resource_curve_report_reconciles_units_and_cost() {
    // Deliverable 2: the curve report function reconciles the daily curve
    // against the assignment model on both axes, and carries the overload
    // day with its per-activity split. (Spec deliverable 4, the Markdown
    // report section, ships in P1's #293 as the private resource_curve_section
    // renderer over this same report; this test pins the public function it
    // renders from.)
    //
    // Hand computation (derived in the reconciliation test above):
    //   assigned units: Crew 170_000 + Crane 210_000 = 380_000 bp
    //   curve units:    identical 380_000 bp (same 16 working days)
    //   cost bill:      Crew 8_500 + Crane 18_900 = 27_400 minor units
    let project = curve_programme(2 * FULL_UNITS);
    let computed = schedule(&project).expect("programme schedules");
    let curve = resource_curve_report(&project, &computed);

    // The units reconciliation: the daily curve accounts for all 380_000 bp.
    assert!(curve.units_reconciled(), "{}", curve.reconciliation_note());
    assert_eq!(curve.assigned_units_bp, 380_000);
    assert_eq!(curve.curve_units_bp, 380_000);
    assert_eq!(curve.total_cost, 27_400);

    // Crew (first in the project's resource list): 16 usage days totalling
    // 170_000 bp at 8_500 minor units, capacity 1 whole unit per day.
    let crew = &curve.curves[0];
    assert_eq!(crew.resource_id, CREW);
    assert_eq!(crew.resource_name, "Crew");
    assert_eq!(crew.capacity, 1);
    assert_eq!(crew.days.len(), 16);
    assert_eq!(crew.total_units_bp, 170_000);
    assert_eq!(crew.total_cost, 8_500);

    // The overload day carries the seeded 2.00 units as a single activity
    // split; the day's bill is 20_000 x 500 / 10_000 = 1_000 minor units.
    let overload = crew
        .days
        .iter()
        .find(|day| day.date == jan(12))
        .expect("Jan 12 has Crew usage");
    assert_eq!(overload.units_bp, 20_000);
    assert_eq!(overload.per_activity, vec![(ActivityId(2), 20_000)]);
    assert_eq!(overload.cost, 1_000);

    // Crane (second): 16 usage days totalling 210_000 bp at 18_900 minor
    // units, capacity 2; D's first day sits exactly at capacity with a bill
    // of 20_000 x 900 / 10_000 = 1_800 minor units.
    let crane = &curve.curves[1];
    assert_eq!(crane.resource_id, CRANE);
    assert_eq!(crane.capacity, 2);
    assert_eq!(crane.total_units_bp, 210_000);
    assert_eq!(crane.total_cost, 18_900);
    let d_day = crane
        .days
        .iter()
        .find(|day| day.date == jan(20))
        .expect("Jan 20 has Crane usage");
    assert_eq!(d_day.units_bp, 20_000);
    assert_eq!(d_day.cost, 1_800);
}
