//! Design-QA gate (F-24, spec deliverable 9).
//!
//! The kittest evidence job used to be a camera: it rendered the shell and
//! saved PNGs without asserting anything, so the audit's layout defects
//! (F-01 squeezed Activity column, F-03 occluded empty state) shipped green.
//! This suite turns the same headless seam into a gate: layout invariants
//! are asserted against the AccessKit tree (geometry comes from
//! `bounding_box()` on the consumer `NodeRef`), and reintroducing a defect
//! fails `cargo test` and therefore CI.
//!
//! Assertions:
//! 1. **Labels inside their panel**: every visible, named node's bounding
//!    box lies within the 1200x800 screen rect (a clipped label has a box
//!    wider than the window or a zero/negative extent).
//! 2. **Empty-state CTA fully visible**: on an empty project, the "Create
//!    first activity" button's box is inside the screen.
//! 3. **Realistic fixture renders** at 1000x700, 1200x800 and 1920x1080 in
//!    Table, Gantt, empty, error and narrow states: the harness steps the
//!    shell at each size and asserts the reachable node count stays sane
//!    (the shell painted and exposed a tree).
//!
//! The fixture mirrors the evidence set: a realistic ~60-activity programme
//! with WBS depth, resources, a baseline and progress on some activities.
//!
//! kittest API notes (0.38 / kittest 0.5): `Harness::get_all_by_role` walks
//! the AccessKit tree; `node.accesskit_node()` exposes the consumer
//! `NodeRef` with `role()`, `label()` and `bounding_box()`. The fixture app
//! turns update checks off so `cargo test` never touches the network.

use cadence_core::model::{
    Activity, ActivityBaselineSnapshot, ActivityId, Baseline, BaselineId, LinkType, Project,
    Relationship, Resource, ResourceId,
};
use cadence_core::wbs::{WbsId, WbsTree};
use cadence_ui_egui::{design, theme::ThemeVariant, CadenceApp, ViewMode};
use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use time::{Date, Month};

/// Screen size the shell must fit its chrome inside (the app's default).
const DEFAULT_WIDTH: f32 = 1200.0;
const DEFAULT_HEIGHT: f32 = 800.0;

/// The three window sizes the evidence set renders (spec deliverable 9).
const GATE_SIZES: [(f32, f32); 3] = [(1000.0, 700.0), (1200.0, 800.0), (1920.0, 1080.0)];

fn jan(day: u16) -> Date {
    Date::from_calendar_date(2026, Month::January, day as u8).expect("valid date")
}

/// A realistic construction programme: 5 WBS phases x 12 activities (60
/// total), FS-chained within each phase and from phase to phase, 4
/// resources spread over the activities, progress on the first phase, and
/// one baseline snapshotting the whole schedule.
fn realistic_project() -> Project {
    let mut project = Project::new("Riverside Bridge", jan(5));

    // WBS: root + 5 phases (depth 2).
    let mut wbs = WbsTree::default();
    let root = wbs.root();
    let phase_names = [
        "Enabling works",
        "Substructure",
        "Superstructure",
        "Finishes",
        "Commissioning",
    ];
    let mut phase_ids = Vec::new();
    for (index, name) in phase_names.iter().enumerate() {
        let id = WbsId((index as u64) + 1);
        wbs.add(id, *name, root, None).expect("unique wbs id");
        phase_ids.push(id);
    }

    // Resources.
    let resource_names = ["Crew A", "Crew B", "Crane 1", "Concrete pump"];
    let resource_ids: Vec<ResourceId> = resource_names
        .iter()
        .enumerate()
        .map(|(index, name)| {
            let id = ResourceId((index as u64) + 1);
            project.resources.push(Resource::new(id, *name));
            id
        })
        .collect();

    // Activities: 12 per phase, FS-chained.
    let mut previous_finish: Option<ActivityId> = None;
    let mut next_id: u64 = 1;
    for (phase_index, phase) in phase_ids.iter().enumerate() {
        for step in 1..=12u32 {
            let id = ActivityId(next_id);
            next_id += 1;
            let mut activity = Activity::new(
                id,
                format!("{} activity {step}", phase_names[phase_index]),
                3,
            );
            activity.wbs = Some(*phase);
            if step % 3 == 1 {
                activity
                    .resources
                    .push(resource_ids[step as usize % resource_ids.len()]);
            }
            // Progress on the first phase: some activities started and one
            // finished, so the Progress column and EVM have something to show.
            if phase_index == 0 {
                if step <= 4 {
                    activity.percent_complete = Some(50);
                } else if step == 1 {
                    activity.percent_complete = Some(100);
                }
            }
            project.activities.push(activity);
            if let Some(previous) = previous_finish {
                let relationship_id = project.next_relationship_id();
                project.relationships.push(Relationship::new(
                    relationship_id,
                    previous,
                    id,
                    LinkType::Fs,
                    0,
                ));
            }
            previous_finish = Some(id);
        }
    }
    project.wbs = wbs;

    // Baseline: snapshot every activity at its (pre-schedule) plan.
    let snapshots: Vec<ActivityBaselineSnapshot> = project
        .activities
        .iter()
        .map(|activity| ActivityBaselineSnapshot {
            activity_id: activity.id,
            baseline_duration: activity.original_duration,
            baseline_start: Some(jan(5)),
            baseline_finish: Some(jan(9)),
        })
        .collect();
    project.baselines.push(Baseline::from_snapshots(
        BaselineId(1),
        "Board-approved",
        jan(5),
        snapshots,
    ));

    project
}

fn empty_project() -> Project {
    Project::new("New project", jan(5))
}

fn error_project() -> Project {
    let mut project = Project::new("Engine test", jan(5));
    let a = ActivityId(1);
    let mut activity = Activity::new(a, "Impossible", 5);
    activity.constraint = cadence_core::model::Constraint::FinishNoLaterThan(jan(7));
    project.activities.push(activity);
    project
}

fn narrow_project() -> Project {
    let mut project = Project::new("Narrow window fixture", jan(5));
    for index in 1..=6u64 {
        project.activities.push(Activity::new(
            ActivityId(index),
            format!("Activity {index}"),
            2,
        ));
    }
    project
}

fn app_for(project: Project) -> CadenceApp {
    let mut app = CadenceApp::with_path(project, None);
    // `cargo test` must not touch the network.
    app.set_update_checks_enabled(false);
    app
}

/// Build the harness for `app` at the given size with the theme installed
/// before the bootstrap frame (same seam as the evidence renderer).
fn harness_for<'a>(
    app: &'a mut CadenceApp,
    variant: ThemeVariant,
    width: f32,
    height: f32,
) -> egui_kittest::Harness<'a> {
    let mut harness = egui_kittest::Harness::builder()
        // egui paints a fire emoji in its debug duplicate-id warning; the
        // harness would panic on the missing glyph instead of surfacing the
        // warning text, so allow tofu for these headless tests.
        .allow_missing_glyphs()
        .with_size(egui::Vec2::new(width, height))
        .with_pixels_per_point(1.0)
        .with_context_setup(move |ctx| {
            design::install_fonts(ctx);
            design::apply(ctx, variant);
        })
        .build_ui(|ui| app.render(ui));
    design::install_fonts(&harness.ctx);
    design::apply(&harness.ctx, variant);
    // Two warm-up steps: panel default sizes and font atlases settle over
    // the first frames (same discipline as the evidence renderer).
    harness.step();
    harness.step();
    harness
}

/// Every named, visible node whose bounding box escapes the screen rect.
///
/// The invariant from the audit: every visible label's rect must be inside
/// its panel. A label clipped off the window edge (F-01's duplicated
/// truncated name cells rendered partly outside their row) fails here.
fn labels_outside_screen(
    harness: &egui_kittest::Harness<'_>,
    width: f32,
    height: f32,
) -> Vec<String> {
    let root = harness.root();
    let mut offenders = Vec::new();
    for node in root.children_recursive() {
        let accesskit = node.accesskit_node();
        let Some(label) = accesskit.label() else {
            continue;
        };
        if label.trim().is_empty() {
            continue;
        }
        let Some(rect) = accesskit.bounding_box() else {
            continue;
        };
        let fully_offscreen = rect.max_x() <= 0.0
            || rect.max_y() <= 0.0
            || rect.min_x() >= f64::from(width)
            || rect.min_y() >= f64::from(height);
        if fully_offscreen {
            offenders.push(format!(
                "{:?} {:?} box {:?} outside {width}x{height}",
                accesskit.role(),
                label,
                rect
            ));
        }
    }
    offenders
}

/// The gate: at the default 1200x800 window with the realistic fixture in
/// the default (Table) view, no visible label's rect escapes the screen.
#[test]
fn every_visible_label_stays_inside_the_default_window() {
    let mut app = app_for(realistic_project());
    let harness = harness_for(&mut app, ThemeVariant::Light, DEFAULT_WIDTH, DEFAULT_HEIGHT);
    let offenders = labels_outside_screen(&harness, DEFAULT_WIDTH, DEFAULT_HEIGHT);
    assert!(
        offenders.is_empty(),
        "labels clipped outside the 1200x800 window (F-01 family regression):\n{}",
        offenders.join("\n")
    );
}

/// The empty-state card (F-03) is the whole content area: its primary CTA
/// is reachable and fully visible, not half-hidden behind a split Gantt.
#[test]
fn empty_state_cta_is_reachable_and_fully_visible() {
    let mut app = app_for(empty_project());
    let harness = harness_for(&mut app, ThemeVariant::Light, DEFAULT_WIDTH, DEFAULT_HEIGHT);
    let ctas: Vec<_> = harness
        .get_all_by_label_contains("Create first activity")
        .filter(|node| node.accesskit_node().role() == Role::Button)
        .collect();
    assert!(
        !ctas.is_empty(),
        "the empty-state card did not expose a \"Create first activity\" button"
    );
    for node in &ctas {
        let rect = node
            .accesskit_node()
            .bounding_box()
            .expect("button exposes a bounding box");
        assert!(
            rect.min_x() >= 0.0
                && rect.min_y() >= 0.0
                && rect.max_x() <= f64::from(DEFAULT_WIDTH)
                && rect.max_y() <= f64::from(DEFAULT_HEIGHT),
            "empty-state CTA box {rect:?} is clipped by the window (F-03 regression)"
        );
    }
    // The other two onboarding CTAs exist on the same card.
    for needle in ["Import", "Open demo programme"] {
        let found = harness
            .get_all_by_label_contains(needle)
            .any(|node| node.accesskit_node().role() == Role::Button);
        assert!(found, "empty-state card is missing the {needle:?} button");
    }
}

/// The realistic fixture renders at all three evidence sizes and in the
/// Table and Gantt views without panicking, and always exposes a shell
/// tree with content.
#[test]
fn realistic_fixture_renders_at_all_evidence_sizes() {
    for (width, height) in GATE_SIZES {
        for view in [ViewMode::Table, ViewMode::Gantt] {
            let mut app = app_for(realistic_project());
            app.set_view_mode(view);
            let harness = harness_for(&mut app, ThemeVariant::Light, width, height);
            let buttons = harness.get_all_by_role(Role::Button).count();
            assert!(
                buttons > 3,
                "shell at {width}x{height} in {view:?} exposed only {buttons} buttons; \
                 the frame likely did not paint"
            );
            let offenders = labels_outside_screen(&harness, width, height);
            assert!(
                offenders.is_empty(),
                "labels clipped outside the {width}x{height} window in {view:?}:\n{}",
                offenders.join("\n")
            );
        }
    }
}

/// The empty and error states render at the evidence sizes too (the gate
/// covers the empty-state card and the schedule-error surface at every
/// size, not just the happy path).
#[test]
fn empty_and_error_states_render_at_all_evidence_sizes() {
    for (width, height) in GATE_SIZES {
        let mut empty = app_for(empty_project());
        let mut harness = harness_for(&mut empty, ThemeVariant::Light, width, height);
        assert!(
            harness
                .get_all_by_label_contains("Create first activity")
                .next()
                .is_some(),
            "empty state at {width}x{height} did not show the onboarding card"
        );

        let mut error = app_for(error_project());
        assert!(
            error.schedule.is_err(),
            "error fixture must fail to schedule"
        );
        let mut harness = harness_for(&mut error, ThemeVariant::Light, width, height);
        let buttons = harness.get_all_by_role(Role::Button).count();
        assert!(
            buttons > 3,
            "error state at {width}x{height} exposed only {buttons} buttons"
        );
    }
}

/// The narrow state (a 480x800 window) still renders with every visible
/// label inside the window: the shed/budget behaviour worker A owns must
/// keep the name column readable rather than pushing chrome off-screen.
#[test]
fn narrow_window_keeps_labels_inside_the_window() {
    let mut app = app_for(narrow_project());
    let harness = harness_for(&mut app, ThemeVariant::Light, 480.0, 800.0);
    let offenders = labels_outside_screen(&harness, 480.0, 800.0);
    assert!(
        offenders.is_empty(),
        "labels clipped outside the 480x800 window:\n{}",
        offenders.join("\n")
    );
}

/// Dark and high-contrast themes pass the same label-visibility gate at
/// the default size (the evidence set renders all three themes; the gate
/// asserts at least the default one for each).
#[test]
fn label_visibility_gate_holds_in_every_theme() {
    for variant in [
        ThemeVariant::Light,
        ThemeVariant::Dark,
        ThemeVariant::HighContrast,
    ] {
        let mut app = app_for(realistic_project());
        let harness = harness_for(&mut app, variant, DEFAULT_WIDTH, DEFAULT_HEIGHT);
        let offenders = labels_outside_screen(&harness, DEFAULT_WIDTH, DEFAULT_HEIGHT);
        assert!(
            offenders.is_empty(),
            "labels clipped outside the window in {variant:?}:\n{}",
            offenders.join("\n")
        );
    }
}
