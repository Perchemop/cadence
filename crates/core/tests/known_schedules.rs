//! Known-schedule worked examples for the CPM engine (gate 2, v0.31.0).
//!
//! These are the reference programmes a human scheduler can recognise and
//! verify by hand. Every expected date and float value is derived in a
//! step-by-step comment next to the assertion, so a reviewer can check the
//! arithmetic without running the code. The three programmes are:
//!
//! 1. A textbook two-chain CPM network with a start-to-start link plus lag,
//!    a finish-to-finish link plus lag, and a negative-lag lead, asserting
//!    early/late dates, total float and free float for all six activities.
//! 2. The same network plus a start-no-later-than milestone and a
//!    finish-no-earlier-than finish, showing the constraints overriding the
//!    passes and pinning the D10 rounding (lower bounds round forward, upper
//!    bounds round backward, both on the activity's own calendar).
//! 3. A calendar-exception programme: a five-day week with two holidays,
//!    durations in working days, and expected calendar dates that step over
//!    the exceptions.
//!
//! No production code is exercised beyond the public `schedule` entry point.
//! Spec: `docs/specs/v0.31.0-known-schedules.spec.md`. Each example names the
//! textbook CPM pattern it mirrors; all data is synthetic.

use cadence_core::engine::{schedule, Schedule};
use cadence_core::model::{
    Activity, ActivityId, Constraint, LinkType, Project, Relationship, RelationshipId,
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

fn add_activity(project: &mut Project, id: u64, name: &str, duration: u32) -> ActivityId {
    let activity_id = ActivityId(id);
    project
        .activities
        .push(Activity::new(activity_id, name, duration));
    activity_id
}

fn add_relationship(
    project: &mut Project,
    id: u64,
    predecessor: ActivityId,
    successor: ActivityId,
    link_type: LinkType,
    lag: i64,
) {
    project.relationships.push(Relationship::new(
        RelationshipId(id),
        predecessor,
        successor,
        link_type,
        lag,
    ));
}

/// The full CPM record expected for one activity: early dates, late
/// dates, total float, free float and the critical flag.
struct Expected {
    early_start: Date,
    early_finish: Date,
    late_start: Date,
    late_finish: Date,
    total_float: i64,
    free_float: i64,
    critical: bool,
}

/// Assert the full CPM record for one activity against `expected`.
fn assert_activity(schedule: &Schedule, id: ActivityId, expected: &Expected) {
    let activity = schedule
        .activity(id)
        .unwrap_or_else(|| panic!("activity {id:?} is scheduled"));
    let Expected {
        early_start,
        early_finish,
        late_start,
        late_finish,
        total_float,
        free_float,
        critical,
    } = *expected;
    assert_eq!(activity.early_start, early_start, "early start of {id:?}");
    assert_eq!(
        activity.early_finish, early_finish,
        "early finish of {id:?}"
    );
    assert_eq!(activity.late_start, late_start, "late start of {id:?}");
    assert_eq!(activity.late_finish, late_finish, "late finish of {id:?}");
    assert_eq!(activity.total_float, total_float, "total float of {id:?}");
    assert_eq!(activity.free_float, free_float, "free float of {id:?}");
    assert_eq!(activity.critical, critical, "critical flag of {id:?}");
}

/// The six-activity reference network shared by examples 1 and 2.
///
/// Activities (durations in working days, generic construction names):
///
/// - A "Site mobilisation", 3 days
/// - B "Temporary fencing", 2 days
/// - C "Detailed survey", 4 days
/// - D "Service locating", 2 days
/// - E "Bulk earthworks", 3 days
/// - F "Drainage headwall", 2 days
///
/// Relationships:
///
/// - A -> B, start-to-start with lag 1 (fencing starts a day after
///   mobilisation starts)
/// - A -> C, finish-to-start with lag -1 (the survey overlaps mobilisation:
///   a one-day lead, the textbook fast-tracking pattern)
/// - B -> D, finish-to-start with lag 1
/// - C -> E, finish-to-start with lag 1
/// - C -> F, finish-to-finish with lag 3 (the headwall must finish three
///   working days after the survey finishes)
/// - D -> F, finish-to-start with lag 0
fn reference_network() -> (Project, Vec<ActivityId>) {
    let mut project = Project::new("Known schedule reference network", origin());
    let a = add_activity(&mut project, 1, "Site mobilisation", 3);
    let b = add_activity(&mut project, 2, "Temporary fencing", 2);
    let c = add_activity(&mut project, 3, "Detailed survey", 4);
    let d = add_activity(&mut project, 4, "Service locating", 2);
    let e = add_activity(&mut project, 5, "Bulk earthworks", 3);
    let f = add_activity(&mut project, 6, "Drainage headwall", 2);
    add_relationship(&mut project, 1, a, b, LinkType::Ss, 1);
    add_relationship(&mut project, 2, a, c, LinkType::Fs, -1);
    add_relationship(&mut project, 3, b, d, LinkType::Fs, 1);
    add_relationship(&mut project, 4, c, e, LinkType::Fs, 1);
    add_relationship(&mut project, 5, c, f, LinkType::Ff, 3);
    add_relationship(&mut project, 6, d, f, LinkType::Fs, 0);
    (project, vec![a, b, c, d, e, f])
}

/// Example 1: the textbook two-chain CPM teaching network.
///
/// Pattern mirrored: the classic two-parallel-chains CPM fragment used in
/// scheduler training material, with a start-to-start overlap, a
/// finish-to-finish handoff and a fast-tracked lead. All data is synthetic.
///
/// Calendar: Monday to Friday, no holidays. Working-day numbering (wd):
///
/// ```text
/// wd  1=Jan 5 (Mon)   2=Jan 6 (Tue)   3=Jan 7 (Wed)   4=Jan 8 (Thu)
/// wd  5=Jan 9 (Fri)   6=Jan 12 (Mon)  7=Jan 13 (Tue)  8=Jan 14 (Wed)
/// wd  9=Jan 15 (Thu) 10=Jan 16 (Fri)
/// ```
///
/// Forward pass, one activity at a time (ES = early start, EF = early
/// finish; the FS convention adds 1 to the lag, so "EF + 2" means two
/// working days after the predecessor's finish):
///
/// - A (3d): no predecessors, starts at the origin. ES = wd1, EF = wd1+2
///   = wd3. A: Jan 5 -> Jan 7.
/// - B (2d): SS(A->B, +1): ES >= ES_A + 1 = wd2. ES = wd2, EF = wd2+1
///   = wd3. B: Jan 6 -> Jan 7.
/// - C (4d): FS(A->C, -1): ES >= EF_A + 1 - 1 = EF_A = wd3, so the survey
///   starts the same day mobilisation finishes (the lead). ES = wd3,
///   EF = wd3+3 = wd6. C: Jan 7 -> Jan 12.
/// - D (2d): FS(B->D, +1): ES >= EF_B + 2 = wd3+2 = wd5. ES = wd5,
///   EF = wd5+1 = wd6. D: Jan 9 -> Jan 12.
/// - E (3d): FS(C->E, +1): ES >= EF_C + 2 = wd6+2 = wd8. ES = wd8,
///   EF = wd8+2 = wd10. E: Jan 14 -> Jan 16.
/// - F (2d): FF(C->F, +3): EF >= EF_C + 3 = wd9, so ES >= start of a 2-day
///   activity finishing wd9 = wd8. FS(D->F, 0): ES >= EF_D + 1 = wd7.
///   ES = max(wd8, wd7) = wd8 (the FF link drives F), EF = wd9.
///   F: Jan 14 -> Jan 15.
/// - Project finish = max(EF) = wd10 = Jan 16 (E).
///
/// Backward pass (LS = late start, LF = late finish; the FS convention
/// subtracts 1 + lag, so "LS_F - 2" means two working days before):
///
/// - E (terminal): LF = project finish = wd10, LS = wd10-2 = wd8.
/// - F (terminal): LF = wd10, LS = wd9.
/// - D: FS(D->F, 0): LF <= LS_F - 1 = wd8. LF = wd8, LS = wd7.
/// - B: FS(B->D, +1): LF <= LS_D - 2 = wd5. LF = wd5, LS = wd4.
/// - C: FS(C->E, +1): LF <= LS_E - 2 = wd6. FF(C->F, +3): LF <= LF_F - 3
///   = wd7. LF = min(wd6, wd7) = wd6, LS = wd3.
/// - A: FS(A->C, -1): LF <= LS_C - 0 = wd3. SS(A->B, +1): LF <= finish of
///   a 3-day activity starting at LS_B = wd4, i.e. wd6. LF = min(wd3, wd6)
///   = wd3, LS = wd1.
///
/// Total float = working days between ES and LS. Free float = the smallest
/// slack the outgoing links leave before pushing a successor's early dates,
/// floored at zero; for a terminal activity it equals total float.
///
/// Critical path: A -> C -> E (the only zero-float chain, ordered by ES).
#[test]
fn aace_style_two_chain_cpm_with_ss_ff_and_lead() {
    let (project, ids) = reference_network();
    let [a, b, c, d, e, f] = ids[..] else {
        panic!("reference network has six activities")
    };

    let schedule = schedule(&project).expect("reference network schedules");

    assert_eq!(schedule.project_start, jan(5));
    assert_eq!(schedule.project_finish, jan(16));

    // A: wd1 -> wd3; late wd1 -> wd3; float 0.
    // Free float: FS(A->C,-1) leaves wd(EF_A=wd3, ES_C=wd3) - 0 = 0;
    // SS(A->B,+1) leaves wd(ES_A=wd1, ES_B=wd2) - 1 = 0.
    assert_activity(
        &schedule,
        a,
        &Expected {
            early_start: jan(5),
            early_finish: jan(7),
            late_start: jan(5),
            late_finish: jan(7),
            total_float: 0,
            free_float: 0,
            critical: true,
        },
    );
    // B: wd2 -> wd3; late wd4 -> wd5; total float wd(Jan6, Jan8) = 2.
    // Free float: FS(B->D,+1) leaves wd(EF_B=wd3, ES_D=wd5) - 2 = 0, so B
    // can slip two days in total but any slip pushes D's early dates.
    assert_activity(
        &schedule,
        b,
        &Expected {
            early_start: jan(6),
            early_finish: jan(7),
            late_start: jan(8),
            late_finish: jan(9),
            total_float: 2,
            free_float: 0,
            critical: false,
        },
    );
    // C: wd3 -> wd6; late wd3 -> wd6; float 0.
    // Free float: FS(C->E,+1) leaves wd(EF_C=wd6, ES_E=wd8) - 2 = 0;
    // FF(C->F,+3) leaves wd(EF_C=wd6, EF_F=wd9) - 3 = 0.
    assert_activity(
        &schedule,
        c,
        &Expected {
            early_start: jan(7),
            early_finish: jan(12),
            late_start: jan(7),
            late_finish: jan(12),
            total_float: 0,
            free_float: 0,
            critical: true,
        },
    );
    // D: wd5 -> wd6; late wd7 -> wd8; total float wd(Jan9, Jan13) = 2.
    // Free float: FS(D->F,0) leaves wd(EF_D=wd6, ES_F=wd8) - 1 = 1.
    assert_activity(
        &schedule,
        d,
        &Expected {
            early_start: jan(9),
            early_finish: jan(12),
            late_start: jan(13),
            late_finish: jan(14),
            total_float: 2,
            free_float: 1,
            critical: false,
        },
    );
    // E: wd8 -> wd10; late wd8 -> wd10; float 0; terminal so free = total.
    assert_activity(
        &schedule,
        e,
        &Expected {
            early_start: jan(14),
            early_finish: jan(16),
            late_start: jan(14),
            late_finish: jan(16),
            total_float: 0,
            free_float: 0,
            critical: true,
        },
    );
    // F: wd8 -> wd9; late wd9 -> wd10; total float wd(Jan14, Jan15) = 1;
    // terminal so free float equals total float.
    assert_activity(
        &schedule,
        f,
        &Expected {
            early_start: jan(14),
            early_finish: jan(15),
            late_start: jan(15),
            late_finish: jan(16),
            total_float: 1,
            free_float: 1,
            critical: false,
        },
    );

    assert_eq!(schedule.critical_path, vec![a, c, e]);
}

/// Example 2: constraints override the passes and pin the D10 rounding.
///
/// Pattern mirrored: the textbook "constraint distorts the network"
/// exercise, where a deadline milestone and a no-earlier-than finish target
/// are bolted onto a clean CPM network and the planner traces how float
/// moves onto activities the constraints do not touch.
///
/// The programme is the example 1 network plus:
///
/// - G "Authority approval" (0-day milestone) carrying
///   `StartNoLaterThan(Jan 10)`. Jan 10 is a Saturday: an upper bound is
///   inclusive on the activity's own calendar and rounds **backward** to the
///   previous working day, Jan 9 (decision D10). The milestone's early dates
///   stay at the origin; the constraint caps its late dates.
/// - E carrying `FinishNoEarlierThan(Jan 17)`. Jan 17 is a Saturday: a lower
///   bound rounds **forward** to the next working day, Jan 19 (wd11), and
///   the forward pass then starts the 3-day activity at wd9 = Jan 15. This
///   is the same rounding path D10 assigns to lower bounds, expressed as a
///   finish shift through `start_from_finish`.
///
/// Forward pass changes against example 1:
///
/// - A, B, C, D, F schedule exactly as in example 1 (their logic is
///   untouched by the constraints).
/// - E: logic gives ES >= wd8, but FNET(Jan 17) demands EF >= wd11, so
///   ES >= start of a 3-day activity finishing wd11 = wd9. ES = wd9
///   (Jan 15), EF = wd11 (Jan 19). The constraint overrides the forward
///   pass: E starts a working day later than its logic allows.
/// - G: no predecessors, ES = EF = wd1 (Jan 5). SNLT is a backward-pass cap
///   and does not touch the forward pass.
/// - Project finish = max(EF) = wd11 = Jan 19 (E), three working days later
///   than example 1.
///
/// Backward pass changes against example 1:
///
/// - E (terminal): LF = wd11, LS = wd9. TF = 0: the constraint-filled
///   schedule is exactly critical at E.
/// - F (terminal): LF = wd11, LS = wd10. TF = wd(Jan14, Jan16) = 2 (was 1).
/// - G (terminal): LF starts at wd11 but SNLT(Jan 10) caps it at Jan 9
///   = wd5. LS = wd5. TF = wd(Jan5, Jan9) = 4.
/// - D: LF <= LS_F - 1 = wd9, LS = wd8. TF = wd(Jan9, Jan14) = 3 (was 2).
/// - B: LF <= LS_D - 2 = wd6, LS = wd5. TF = wd(Jan6, Jan9) = 3 (was 2).
/// - C: FS to E gives LF <= LS_E - 2 = wd7 (was wd6 in example 1); the FF
///   link gives LF <= LF_F - 3 = wd8. LF = wd7, LS = wd4. TF = wd(Jan7,
///   Jan8) = 1: C, critical in example 1, now carries a day of float
///   because the FNET pushed its successor later.
/// - A: FS to C gives LF <= LS_C - 0 = wd4; SS to B gives LF <= wd7.
///   LF = wd4, LS = wd2. TF = wd(Jan5, Jan6) = 1 (was 0).
///
/// Critical path: E alone. Every other activity gained float from the
/// finish target.
#[test]
fn snlt_milestone_and_fnet_finish_override_the_passes() {
    let (mut project, ids) = reference_network();
    let [a, b, c, d, e, f] = ids[..] else {
        panic!("reference network has six activities")
    };
    // The milestone is unlinked: it is a pure deadline marker on the
    // programme, which is how planners use SNLT milestones.
    let g = add_activity(&mut project, 7, "Authority approval", 0);
    let g_position = g_index(&project, g);
    project.activities[g_position].constraint = Constraint::StartNoLaterThan(jan(10));
    let e_position = g_index(&project, e);
    project.activities[e_position].constraint = Constraint::FinishNoEarlierThan(jan(17));

    let schedule = schedule(&project).expect("constrained programme schedules");

    assert_eq!(schedule.project_start, jan(5));
    assert_eq!(schedule.project_finish, jan(19));

    // A: wd1 -> wd3; late wd2 -> wd4; total float 1 (was 0 in example 1).
    assert_activity(
        &schedule,
        a,
        &Expected {
            early_start: jan(5),
            early_finish: jan(7),
            late_start: jan(6),
            late_finish: jan(8),
            total_float: 1,
            free_float: 0,
            critical: false,
        },
    );
    // B: wd2 -> wd3; late wd5 -> wd6; total float 3 (was 2).
    assert_activity(
        &schedule,
        b,
        &Expected {
            early_start: jan(6),
            early_finish: jan(7),
            late_start: jan(9),
            late_finish: jan(12),
            total_float: 3,
            free_float: 0,
            critical: false,
        },
    );
    // C: wd3 -> wd6; late wd4 -> wd7 (LF = min(LS_E - 2 = wd7, LF_F - 3
    // = wd8) = wd7 = Jan 13); total float 1 (was 0: the FNET on E pushed
    // C's late dates one working day later).
    assert_activity(
        &schedule,
        c,
        &Expected {
            early_start: jan(7),
            early_finish: jan(12),
            late_start: jan(8),
            late_finish: jan(13),
            total_float: 1,
            free_float: 0,
            critical: false,
        },
    );
    // D: wd5 -> wd6; late wd8 -> wd9; total float 3 (was 2).
    assert_activity(
        &schedule,
        d,
        &Expected {
            early_start: jan(9),
            early_finish: jan(12),
            late_start: jan(14),
            late_finish: jan(15),
            total_float: 3,
            free_float: 1,
            critical: false,
        },
    );
    // E: the FNET(Jan 17) rounds forward to wd11, so E starts Jan 15 and
    // finishes Jan 19; late dates coincide; float 0. The scheduled dates
    // (ASAP reporting) show the override directly.
    let e_result = schedule.activity(e).expect("E is scheduled");
    assert_eq!(e_result.scheduled_start, jan(15));
    assert_eq!(e_result.scheduled_finish, jan(19));
    assert_activity(
        &schedule,
        e,
        &Expected {
            early_start: jan(15),
            early_finish: jan(19),
            late_start: jan(15),
            late_finish: jan(19),
            total_float: 0,
            free_float: 0,
            critical: true,
        },
    );
    // F: wd8 -> wd9; late wd10 -> wd11; total float 2 (was 1).
    assert_activity(
        &schedule,
        f,
        &Expected {
            early_start: jan(14),
            early_finish: jan(15),
            late_start: jan(16),
            late_finish: jan(19),
            total_float: 2,
            free_float: 2,
            critical: false,
        },
    );
    // G: the milestone sits at the origin; SNLT(Jan 10) rounds backward to
    // Jan 9 and caps the late dates, leaving 4 days of float. The scheduled
    // dates stay at the early dates (ASAP): the SNLT never moves work.
    let g_result = schedule.activity(g).expect("G is scheduled");
    assert_eq!(g_result.scheduled_start, jan(5));
    assert_eq!(g_result.scheduled_finish, jan(5));
    assert_activity(
        &schedule,
        g,
        &Expected {
            early_start: jan(5),
            early_finish: jan(5),
            late_start: jan(9),
            late_finish: jan(9),
            total_float: 4,
            free_float: 4,
            critical: false,
        },
    );

    assert_eq!(schedule.critical_path, vec![e]);
}

/// Index of an activity id inside the project, for setting constraints.
fn g_index(project: &Project, id: ActivityId) -> usize {
    project
        .activities
        .iter()
        .position(|activity| activity.id == id)
        .expect("activity exists in the project")
}

/// Example 3: calendar exceptions push work across two holidays.
///
/// Pattern mirrored: the calendar-exception exercise from scheduler
/// training material, where a clean three-activity chain is placed on a
/// five-day week with two holidays and the planner converts every working
/// day to a calendar date by hand. The calendar fixtures reuse the January
/// 2026 Monday-start pattern of `holidays_are_respected_by_the_engine` in
/// `crates/core/src/engine.rs`, with a second holiday added.
///
/// Calendar: Monday to Friday with Jan 7 (Wednesday) and Jan 8 (Thursday)
/// as holidays. Working-day numbering (wd) after the exceptions:
///
/// ```text
/// wd  1=Jan 5 (Mon)   2=Jan 6 (Tue)   [Jan 7 holiday]  [Jan 8 holiday]
/// wd  3=Jan 9 (Fri)   4=Jan 12 (Mon)  5=Jan 13 (Tue)   6=Jan 14 (Wed)
/// wd  7=Jan 15 (Thu)  8=Jan 16 (Fri)  9=Jan 19 (Mon)
/// ```
///
/// Programme (durations are working days; the chain is the textbook
/// establish / excavate / pour sequence):
///
/// - A "Site establishment", 2 days
/// - B "Excavate footings", 3 days
/// - C "Pour footings", 2 days
/// - A -> B and B -> C, finish-to-start with lag 0: each successor starts
///   the next working day after its predecessor finishes.
///
/// Forward pass:
///
/// - A: ES = wd1 (Jan 5), EF = wd1+1 = wd2 (Jan 6). The holiday block sits
///   immediately after A finishes.
/// - B: FS(A->B, 0): ES >= EF_A + 1 = wd3 = Jan 9. The engine skips both
///   holidays in one step. EF = wd3+2 = wd5 = Jan 13. B spans the weekend
///   and both holidays in calendar terms: Jan 9 -> Jan 13.
/// - C: FS(B->C, 0): ES >= EF_B + 1 = wd6 = Jan 14. EF = wd6+1 = wd7
///   = Jan 15.
/// - Project finish = wd7 = Jan 15. Without the two holidays the same
///   programme would finish Jan 13: the exceptions cost two working days.
///
/// Backward pass (every chain is tight, so late dates equal early dates):
///
/// - C (terminal): LF = wd7, LS = wd6.
/// - B: LF <= LS_C - 1 = wd5, LS = wd3.
/// - A: LF <= LS_B - 1 = wd2, LS = wd1.
///
/// Total float and free float are zero everywhere; the critical path is the
/// whole chain A -> B -> C.
#[test]
fn calendar_exceptions_push_work_across_two_holidays() {
    let mut project = Project::new("Calendar exception programme", origin());
    project.calendar = project.calendar.with_holidays([jan(7), jan(8)]);

    // Fixture sanity: both holidays are non-working, the surrounding days
    // are working, exactly as the engine test fixture asserts.
    assert!(!project.calendar.is_working_day(jan(7)));
    assert!(!project.calendar.is_working_day(jan(8)));
    assert!(project.calendar.is_working_day(jan(6)));
    assert!(project.calendar.is_working_day(jan(9)));

    let a = add_activity(&mut project, 1, "Site establishment", 2);
    let b = add_activity(&mut project, 2, "Excavate footings", 3);
    let c = add_activity(&mut project, 3, "Pour footings", 2);
    add_relationship(&mut project, 1, a, b, LinkType::Fs, 0);
    add_relationship(&mut project, 2, b, c, LinkType::Fs, 0);

    let schedule = schedule(&project).expect("calendar programme schedules");

    assert_eq!(schedule.project_start, jan(5));
    assert_eq!(schedule.project_finish, jan(15));

    // A: wd1 -> wd2 (Jan 5 -> Jan 6); the holidays start the next day.
    assert_activity(
        &schedule,
        a,
        &Expected {
            early_start: jan(5),
            early_finish: jan(6),
            late_start: jan(5),
            late_finish: jan(6),
            total_float: 0,
            free_float: 0,
            critical: true,
        },
    );
    // B: starts Jan 9, the first working day after the holiday block, and
    // runs 3 working days: Jan 9, Jan 12, Jan 13.
    assert_activity(
        &schedule,
        b,
        &Expected {
            early_start: jan(9),
            early_finish: jan(13),
            late_start: jan(9),
            late_finish: jan(13),
            total_float: 0,
            free_float: 0,
            critical: true,
        },
    );
    // C: Jan 14 -> Jan 15, two clean working days after B.
    assert_activity(
        &schedule,
        c,
        &Expected {
            early_start: jan(14),
            early_finish: jan(15),
            late_start: jan(14),
            late_finish: jan(15),
            total_float: 0,
            free_float: 0,
            critical: true,
        },
    );

    assert_eq!(schedule.critical_path, vec![a, b, c]);
}
