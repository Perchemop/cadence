//! Performance gates for persistence at programme scale (gate 7, v0.34.0).
//!
//! The engine's own timing gates live in `crates/core/src/engine.rs`; this
//! file measures the two persistence legs the gate covers: saving a large
//! programme and loading it back. The fixture mirrors the engine gate's
//! shape (10,000 activities, 9,999 finish-to-start relationships) so the
//! budgets are comparable across the whole critical path.
//!
//! Budgets catch an algorithmic regression, not runner speed: they sit well
//! above the slowest of the four CI platforms, per the rule stated in
//! `docs/performance-budget.md`. Each test prints its measured elapsed time
//! so the ledger of first-run numbers in that document stays measured, not
//! estimated. Spec: `docs/specs/v0.34.0-performance-budget.spec.md`.

use std::time::Instant;

use cadence_core::model::{Activity, ActivityId, LinkType, Project, Relationship, RelationshipId};
use time::{Date, Month};

fn jan(day: u8) -> Date {
    Date::from_calendar_date(2026, Month::January, day).expect("valid test date")
}

/// The 10,000-activity FS-chain fixture, identical in shape to the engine
/// gate `ten_thousand_activities_schedule_quickly`.
fn large_project() -> Project {
    let mut project = Project::new("Performance persistence", jan(5));
    for index in 0..10_000 {
        project
            .activities
            .push(Activity::new(ActivityId(index + 1), format!("A{index}"), 1));
    }
    for index in 0..9_999 {
        project.relationships.push(Relationship::new(
            RelationshipId(index + 1),
            ActivityId(index + 1),
            ActivityId(index + 2),
            LinkType::Fs,
            0,
        ));
    }
    project
}

#[test]
fn save_ten_thousand_activities_stays_fast() {
    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("large.cadence");
    let project = large_project();

    // The fixture is built before the clock starts: the gate measures the
    // save, not fixture construction.
    let started = Instant::now();
    cadence_persistence::save_project(&project, &path).expect("saves large project");
    let elapsed = started.elapsed();
    eprintln!("save_ten_thousand_activities: {} ms", elapsed.as_millis());

    assert!(
        elapsed.as_millis() < 5_000,
        "saving 10,000 activities took {} ms",
        elapsed.as_millis()
    );
}

#[test]
fn load_round_trip_ten_thousand_activities_stays_fast() {
    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("large.cadence");
    let project = large_project();

    let started = Instant::now();
    cadence_persistence::save_project(&project, &path).expect("saves large project");
    let loaded = cadence_persistence::load_project(&path).expect("loads large project");
    let elapsed = started.elapsed();
    eprintln!(
        "load_round_trip_ten_thousand_activities: {} ms",
        elapsed.as_millis()
    );

    assert_eq!(loaded.activities.len(), 10_000);
    assert_eq!(loaded.relationships.len(), 9_999);
    // The round trip covers save plus load plus migration checks; the SQLite
    // write cost dominates, hence the wider budget than the save-only gate.
    assert!(
        elapsed.as_millis() < 10_000,
        "save + load round trip of 10,000 activities took {} ms",
        elapsed.as_millis()
    );
}
