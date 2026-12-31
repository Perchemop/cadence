//! Headless kittest assertions for the import data-loss disclosure (v0.36.0,
//! gate 5 close-out).
//!
//! A GUI import of a lossy format (CSV, MSPDI, MPX) must raise a modal
//! disclosing what the chosen format could not preserve, and acknowledging
//! it must record the import without rolling it back. A lossless import (the
//! native JSON round-trip) must raise nothing. The disclosure is driven
//! through the same `import_from_path` the Import dialog uses, via the
//! public `import_for_tests` seam, and asserted against the app state and
//! the AccessKit tree egui emits.

use cadence_core::model::{Activity, ActivityId, Project};
use cadence_ui_egui::{design, theme::ThemeVariant, CadenceApp};
use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use time::{Date, Month};

/// Build a minimal project with a few activities for testing.
fn build_project() -> Project {
    let mut project = Project::new(
        "Import disclosure test",
        Date::from_calendar_date(2026, Month::January, 5).expect("date"),
    );
    let a1 = ActivityId::new(1);
    let a2 = ActivityId::new(2);
    let a3 = ActivityId::new(3);
    project.activities.push(Activity::new(a1, "Survey", 2));
    project.activities.push(Activity::new(a2, "Build", 3));
    project.activities.push(Activity::new(a3, "Finish", 1));
    project
}

/// Create the app with update checks disabled for offline testing. Shared in
/// an Rc<RefCell> so the kittest closure can render it while tests still read
/// state between steps (the closure owns its clone for the harness's life).
fn build_app() -> std::rc::Rc<std::cell::RefCell<CadenceApp>> {
    let mut app = CadenceApp::with_path(build_project(), None);
    app.set_update_checks_enabled(false);
    std::rc::Rc::new(std::cell::RefCell::new(app))
}

/// Build a kittest harness with the app rendered. The harness owns its own
/// Rc clone, so it is 'static and `app` stays readable between steps. Same
/// bootstrap pattern as inline_table_editing.rs: egui_kittest 0.38 lays out
/// one bootstrap frame on build and panics on a missing glyph, so Cadence's
/// fonts + theme are installed before that first pass.
fn build_harness(
    app: &std::rc::Rc<std::cell::RefCell<CadenceApp>>,
    variant: ThemeVariant,
) -> egui_kittest::Harness<'static> {
    let render_app = std::rc::Rc::clone(app);
    let mut harness = egui_kittest::Harness::builder()
        // egui paints a fire emoji in its debug duplicate-id warning; the
        // harness would panic on the missing glyph instead of surfacing the
        // warning text, so allow tofu for these headless tests.
        .allow_missing_glyphs()
        .with_size(egui::Vec2::new(1200.0, 800.0))
        .with_max_steps(16)
        .with_context_setup(move |ctx| {
            design::install_fonts(ctx);
            design::apply(ctx, variant);
        })
        .build_ui(move |ui| render_app.borrow_mut().render(ui));
    design::install_fonts(&harness.ctx);
    design::apply(&harness.ctx, variant);
    harness.step();
    harness
}

/// True when a button whose accessible label contains `needle` is visible.
/// The a11y sweep's named-input rule: every operable control must carry a
/// non-empty accessible name.
///
/// Uses the non-panicking `query_all_*` variant: kittest 0.5.0's `get_all_*`
/// queries panic ("No nodes found matching the query") when nothing matches,
/// which breaks absence checks — the whole point of this helper in the
/// lossless-JSON test, where the button is *correctly* absent.
fn has_button_labelled(harness: &egui_kittest::Harness<'_>, needle: &str) -> bool {
    harness
        .query_all_by_label_contains(needle)
        .any(|node| node.accesskit_node().role() == Role::Button)
}

/// Write `text` to a uniquely named temp file with `ext` and return the
/// path. Tests remove the file when done; a leaked file in the system temp
/// directory is harmless.
fn temp_file(ext: &str, text: &str) -> std::path::PathBuf {
    let name = std::thread::current()
        .name()
        .unwrap_or("test")
        .replace("::", "-");
    let path = std::env::temp_dir().join(format!(
        "cadence-import-disclosure-{}-{name}.{ext}",
        std::process::id()
    ));
    std::fs::write(&path, text).expect("write temp import fixture");
    path
}

#[test]
fn csv_import_raises_loss_modal_and_acknowledge_clears_it() {
    let app = build_app();
    let mut harness = build_harness(&app, ThemeVariant::Light);

    // A CSV import always discards WBS codes, named calendars, resource cost
    // rates, assignment units and baselines, so it must raise the disclosure.
    let csv = "ID,Name,Duration\n1,Survey,2\n2,Build,3\n3,Finish,1\n";
    let path = temp_file("csv", csv);

    app.borrow_mut().import_for_tests(&path);
    harness.step();
    harness.step();

    // The disclosure is raised and the lossy import is loaded.
    assert!(
        app.borrow().has_pending_import_loss(),
        "a CSV import must raise the import data-loss disclosure"
    );
    assert_eq!(
        app.borrow().project().activities.len(),
        3,
        "the imported project must be loaded before the disclosure is acknowledged"
    );

    // The disclosure is exposed to AccessKit with a labelled button (the
    // named-input rule) and confirms from the keyboard.
    assert!(
        has_button_labelled(&harness, "Acknowledge"),
        "the import data-loss disclosure must expose a labelled Acknowledge button"
    );

    // Acknowledging from the keyboard (Enter confirms while no text edit is
    // focused) clears the disclosure and records the import; the import is
    // never rolled back.
    harness.key_press(egui::Key::Enter);
    harness.step();
    harness.step();

    assert!(
        !app.borrow().has_pending_import_loss(),
        "acknowledging must clear the import data-loss disclosure"
    );
    assert_eq!(
        app.borrow().project().activities.len(),
        3,
        "acknowledging a loss disclosure must not roll the import back"
    );
    let status = app.borrow().status_message().unwrap_or_default().to_owned();
    assert!(
        status.starts_with("Imported ") && status.contains("(with data loss)"),
        "status after acknowledging a lossy import should read \
         'Imported <path> (with data loss)', got {status:?}"
    );

    let _ = std::fs::remove_file(&path);
}

#[test]
fn json_import_is_lossless_and_raises_no_modal() {
    let app = build_app();
    let mut harness = build_harness(&app, ThemeVariant::Light);

    // The native JSON round-trip preserves every category, so it must stay
    // silent: no disclosure, no acknowledge step.
    let json = cadence_interchange::json::export(&build_project());
    let path = temp_file("json", &json);

    app.borrow_mut().import_for_tests(&path);
    harness.step();
    harness.step();

    assert!(
        !app.borrow().has_pending_import_loss(),
        "a lossless JSON import must not raise the import data-loss disclosure"
    );
    assert_eq!(
        app.borrow().project().activities.len(),
        3,
        "the lossless import must still load the project"
    );
    assert!(
        !has_button_labelled(&harness, "Acknowledge"),
        "a lossless import must not show the disclosure button"
    );
    let status = app.borrow().status_message().unwrap_or_default().to_owned();
    assert!(
        status.starts_with("Imported ") && !status.contains("with data loss"),
        "status after a lossless import should not mention data loss, got {status:?}"
    );

    let _ = std::fs::remove_file(&path);
}
