//! Performance gate for report generation at programme scale (gate 7,
//! v0.34.0).
//!
//! The engine's own timing gates live in `crates/core/src/engine.rs` and
//! the persistence gates in `crates/persistence/tests/performance.rs`;
//! this file measures the report legs: the Markdown project report and the
//! PDF project report over the same 10,000-activity fixture. Budgets catch
//! an algorithmic regression, not runner speed, per the rule stated in
//! `docs/performance-budget.md`. Each test prints its measured elapsed time
//! so the first-run ledger in that document stays measured, not estimated.
//! Spec: `docs/specs/v0.34.0-performance-budget.spec.md`.

use std::time::Instant;

use cadence_core::model::{Activity, ActivityId, LinkType, Project, Relationship, RelationshipId};
use cadence_core::report::{project_report, project_report_pdf};
use time::{Date, Month};

fn jan(day: u8) -> Date {
    Date::from_calendar_date(2026, Month::January, day).expect("valid test date")
}

/// The 10,000-activity FS-chain fixture, identical in shape to the engine
/// gate `ten_thousand_activities_schedule_quickly`.
fn large_project() -> Project {
    let mut project = Project::new("Performance reports", jan(5));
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
fn markdown_report_ten_thousand_activities_stays_fast() {
    let project = large_project();
    let status_date = jan(20);

    let started = Instant::now();
    let report = project_report(&project, status_date);
    let elapsed = started.elapsed();
    eprintln!(
        "markdown_report_ten_thousand_activities: {} ms",
        elapsed.as_millis()
    );

    assert!(!report.is_empty(), "report is empty");
    assert!(
        elapsed.as_millis() < 5_000,
        "Markdown report over 10,000 activities took {} ms",
        elapsed.as_millis()
    );
}

#[test]
fn pdf_report_ten_thousand_activities_stays_fast() {
    let project = large_project();
    let status_date = jan(20);

    let started = Instant::now();
    let pdf = project_report_pdf(&project, status_date);
    let elapsed = started.elapsed();
    eprintln!(
        "pdf_report_ten_thousand_activities: {} ms",
        elapsed.as_millis()
    );

    assert!(!pdf.is_empty(), "PDF is empty");
    // The PDF writer is the slowest leg of the report path, so its budget
    // is the widest of the five gates.
    assert!(
        elapsed.as_millis() < 15_000,
        "PDF report over 10,000 activities took {} ms",
        elapsed.as_millis()
    );
}
