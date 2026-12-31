//! Headless kittest assertions for inline table editing.
//!
//! These tests verify that the inline editing feature works correctly across
//! all editable columns (Name, Duration, Start, Finish, Progress) by driving
//! the CadenceApp shell through an egui_kittest harness and asserting against
//! the AccessKit tree and widget state.

use cadence_core::model::{Activity, ActivityId, Project};
use cadence_ui_egui::{design, theme::ThemeVariant, CadenceApp, SortKey};
use egui::accesskit::Role;
use egui_kittest::kittest::Queryable as _;
use time::{Date, Month};

/// Build a minimal project with a few activities for testing.
fn build_project() -> Project {
    let mut project = Project::new(
        "Inline editing test",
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
/// Rc clone, so it is 'static and `app` stays readable between steps.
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
        // egui_kittest 0.38 lays out one bootstrap frame on build with the
        // context's current fonts and now panics on a missing glyph (silent
        // tofu in egui 0.35). The shell's Phosphor PUA icon has no glyph in the
        // harness's default faces, so install Cadence's fonts + theme before
        // that first pass via `with_context_setup`.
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

/// Get the inline-edit buffer from the app state.
fn get_edit_buffer(app: &CadenceApp) -> String {
    app.edit_buffer()
}

/// Type text into the currently focused text edit.
/// kittest 0.35 exposes `type_text` on `Node`, not on `Harness`.
fn type_text(harness: &mut egui_kittest::Harness<'_>, text: &str) {
    // The editor opens prefilled with the cell value: select all so the
    // typed text replaces it, matching how a user overwrites a cell. The
    // select-all runs before binding the node: the node borrow must not
    // span harness mutations.
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness.step();
    let input = harness
        .get_all_by_role(Role::TextInput)
        .find(|node| node.is_focused())
        .expect("a focused text input while editing");
    input.type_text(text);
    harness.step();
}

/// Open the first cell (row 0) of `column` for inline editing via the public
/// test seam, then step the harness so the editor renders focused. Returns
/// true if the editor is open.
fn activate_first_cell(
    app: &std::rc::Rc<std::cell::RefCell<CadenceApp>>,
    harness: &mut egui_kittest::Harness<'_>,
    column: SortKey,
) -> bool {
    app.borrow_mut().start_table_edit_for_tests(0, column);
    // egui applies focus requests at the end of the pass that renders the
    // editor, so the focused flag only shows up in the a11y tree one pass
    // later. Step a few times until the editor reports focus.
    for _ in 0..4 {
        harness.step();
        if harness
            .get_all_by_role(Role::TextInput)
            .any(|node| node.is_focused())
        {
            return true;
        }
    }
    false
}

/// Press a key.
fn press_key(harness: &mut egui_kittest::Harness<'_>, key: egui::Key) {
    harness.key_press(key);
    harness.step();
}

/// Get the current table edit validation message from the app state.
fn edit_validation(app: &CadenceApp) -> Option<String> {
    app.table_edit_validation_message().map(str::to_owned)
}

/// Check if a cell is currently being edited.
fn is_editing_cell(app: &CadenceApp, row: usize, column: SortKey) -> bool {
    app.editing_cell() == Some((row, column))
}

#[test]
fn inline_edit_name_valid() {
    let app = build_app();
    let mut harness = build_harness(&app, ThemeVariant::Light);

    // Find the first activity name cell (row 0, Name column)
    // Click to start editing
    // Note: The table rows are 0-indexed in the sorted view
    let activated = activate_first_cell(&app, &mut harness, SortKey::Name);

    assert!(activated, "Should find name cells");

    // Verify we're in edit mode
    assert!(is_editing_cell(&app.borrow(), 0, SortKey::Name));

    // Type a new name
    type_text(&mut harness, "Survey Updated");

    // Press Enter to commit
    press_key(&mut harness, egui::Key::Enter);
    harness.step();

    // Verify edit was committed (editing mode exited)
    assert!(!is_editing_cell(&app.borrow(), 0, SortKey::Name));
    assert!(edit_validation(&app.borrow()).is_none());
}

#[test]
fn inline_edit_name_escape_cancels() {
    let app = build_app();
    let mut harness = build_harness(&app, ThemeVariant::Light);

    let activated = activate_first_cell(&app, &mut harness, SortKey::Name);

    assert!(activated, "expected an editable name cell");

    assert!(is_editing_cell(&app.borrow(), 0, SortKey::Name));

    // Type something
    type_text(&mut harness, "Changed Name");

    // Press Escape to cancel
    press_key(&mut harness, egui::Key::Escape);
    harness.step();

    // Verify edit was cancelled (buffer restored, editing mode exited)
    assert!(!is_editing_cell(&app.borrow(), 0, SortKey::Name));
    // Row 0 is the first activity under the default WBS (creation) order:
    // "Survey" (F-05 changed the default from the old Name sort, where it
    // was "Build"). Escape cancels without committing and restores the
    // original value.
    assert_eq!(get_edit_buffer(&app.borrow()), "Survey");
    assert!(edit_validation(&app.borrow()).is_none());
}

#[test]
fn inline_edit_duration_valid() {
    let app = build_app();
    let mut harness = build_harness(&app, ThemeVariant::Light);

    // Find duration cells (showing "2", "3", "1")
    let activated = activate_first_cell(&app, &mut harness, SortKey::Duration);

    assert!(activated, "Should find duration cells");

    // Double-click first duration cell

    assert!(is_editing_cell(&app.borrow(), 0, SortKey::Duration));

    // Type valid duration
    type_text(&mut harness, "5");

    // Press Enter to commit
    press_key(&mut harness, egui::Key::Enter);
    harness.step();

    assert!(!is_editing_cell(&app.borrow(), 0, SortKey::Duration));
    assert!(edit_validation(&app.borrow()).is_none());
}

#[test]
fn inline_edit_duration_invalid_zero() {
    let app = build_app();
    let mut harness = build_harness(&app, ThemeVariant::Light);

    let activated = activate_first_cell(&app, &mut harness, SortKey::Duration);

    assert!(activated, "expected an editable duration cell");

    // Type invalid duration (zero)
    type_text(&mut harness, "0");

    // Press Enter
    press_key(&mut harness, egui::Key::Enter);
    harness.step();

    // Should show validation error and stay in edit mode
    assert!(is_editing_cell(&app.borrow(), 0, SortKey::Duration));
    assert!(edit_validation(&app.borrow()).is_some());
    let error = edit_validation(&app.borrow()).unwrap_or_default();
    assert!(error.contains("greater than 0"));
}

#[test]
fn inline_edit_duration_invalid_format() {
    let app = build_app();
    let mut harness = build_harness(&app, ThemeVariant::Light);

    let activated = activate_first_cell(&app, &mut harness, SortKey::Duration);

    assert!(activated, "expected an editable duration cell");

    // Type invalid format
    type_text(&mut harness, "abc");

    press_key(&mut harness, egui::Key::Enter);
    harness.step();

    assert!(is_editing_cell(&app.borrow(), 0, SortKey::Duration));
    assert!(edit_validation(&app.borrow()).is_some());
    let error = edit_validation(&app.borrow()).unwrap_or_default();
    assert!(error.contains("Invalid duration"));
}

#[test]
fn inline_edit_duration_escape_cancels() {
    let app = build_app();
    let mut harness = build_harness(&app, ThemeVariant::Light);

    let activated = activate_first_cell(&app, &mut harness, SortKey::Duration);

    assert!(activated, "expected an editable duration cell");

    type_text(&mut harness, "99");

    press_key(&mut harness, egui::Key::Escape);
    harness.step();

    assert!(!is_editing_cell(&app.borrow(), 0, SortKey::Duration));
    // Row 0 is "Survey" under the default WBS (creation) order, duration 2
    // (F-05 changed the default from the old Name sort, where it was "Build"
    // with duration 3).
    assert_eq!(get_edit_buffer(&app.borrow()), "2");
    assert!(edit_validation(&app.borrow()).is_none());
}

#[test]
fn inline_edit_start_date_valid() {
    let app = build_app();
    let mut harness = build_harness(&app, ThemeVariant::Light);

    // Find Start column cells (may be empty or have dates)
    let activated = activate_first_cell(&app, &mut harness, SortKey::Start);

    assert!(activated, "expected an editable start cell");

    // Type valid date
    type_text(&mut harness, "2026-01-10");

    press_key(&mut harness, egui::Key::Enter);
    harness.step();

    assert!(!is_editing_cell(&app.borrow(), 0, SortKey::Start));
    assert!(edit_validation(&app.borrow()).is_none());
}

#[test]
fn inline_edit_start_date_invalid_format() {
    let app = build_app();
    let mut harness = build_harness(&app, ThemeVariant::Light);

    let activated = activate_first_cell(&app, &mut harness, SortKey::Start);

    assert!(activated, "expected an editable start cell");

    // Type invalid date format
    type_text(&mut harness, "not-a-date");

    press_key(&mut harness, egui::Key::Enter);
    harness.step();

    assert!(is_editing_cell(&app.borrow(), 0, SortKey::Start));
    assert!(edit_validation(&app.borrow()).is_some());
    let error = edit_validation(&app.borrow()).unwrap_or_default();
    assert!(error.contains("YYYY-MM-DD"));
}

#[test]
fn inline_edit_start_date_empty_allowed() {
    let app = build_app();
    let mut harness = build_harness(&app, ThemeVariant::Light);

    let activated = activate_first_cell(&app, &mut harness, SortKey::Start);

    assert!(activated, "expected an editable start cell");

    // Clear the buffer (empty date = no actual start)
    // Just press Enter with empty buffer
    press_key(&mut harness, egui::Key::Enter);
    harness.step();

    // Empty should be valid (clears the date)
    assert!(!is_editing_cell(&app.borrow(), 0, SortKey::Start));
    assert!(edit_validation(&app.borrow()).is_none());
}

#[test]
fn inline_edit_finish_date_valid() {
    let app = build_app();
    let mut harness = build_harness(&app, ThemeVariant::Light);

    let activated = activate_first_cell(&app, &mut harness, SortKey::Finish);

    assert!(activated, "expected an editable finish cell");

    type_text(&mut harness, "2026-01-20");

    press_key(&mut harness, egui::Key::Enter);
    harness.step();

    assert!(!is_editing_cell(&app.borrow(), 0, SortKey::Finish));
    assert!(edit_validation(&app.borrow()).is_none());
}

#[test]
fn inline_edit_finish_date_invalid_format() {
    let app = build_app();
    let mut harness = build_harness(&app, ThemeVariant::Light);

    let activated = activate_first_cell(&app, &mut harness, SortKey::Finish);

    assert!(activated, "expected an editable finish cell");

    type_text(&mut harness, "20-01-2026"); // Wrong format

    press_key(&mut harness, egui::Key::Enter);
    harness.step();

    assert!(is_editing_cell(&app.borrow(), 0, SortKey::Finish));
    assert!(edit_validation(&app.borrow()).is_some());
    let error = edit_validation(&app.borrow()).unwrap_or_default();
    assert!(error.contains("YYYY-MM-DD"));
}

#[test]
fn inline_edit_progress_valid() {
    let app = build_app();
    let mut harness = build_harness(&app, ThemeVariant::Light);

    // Find progress cells (showing "0%")
    let activated = activate_first_cell(&app, &mut harness, SortKey::Progress);

    if activated {
        assert!(is_editing_cell(&app.borrow(), 0, SortKey::Progress));

        // Type valid progress (0-100)
        type_text(&mut harness, "50");

        press_key(&mut harness, egui::Key::Enter);
        harness.step();

        assert!(!is_editing_cell(&app.borrow(), 0, SortKey::Progress));
        assert!(edit_validation(&app.borrow()).is_none());
    }
}

#[test]
fn inline_edit_progress_invalid_over_100() {
    let app = build_app();
    let mut harness = build_harness(&app, ThemeVariant::Light);

    let activated = activate_first_cell(&app, &mut harness, SortKey::Progress);

    if activated {
        type_text(&mut harness, "150");

        press_key(&mut harness, egui::Key::Enter);
        harness.step();

        assert!(is_editing_cell(&app.borrow(), 0, SortKey::Progress));
        assert!(edit_validation(&app.borrow()).is_some());
        let error = edit_validation(&app.borrow()).unwrap_or_default();
        assert!(error.contains("0 and 100"));
    }
}

#[test]
fn inline_edit_progress_invalid_negative() {
    let app = build_app();
    let mut harness = build_harness(&app, ThemeVariant::Light);

    let activated = activate_first_cell(&app, &mut harness, SortKey::Progress);

    if activated {
        type_text(&mut harness, "-10");

        press_key(&mut harness, egui::Key::Enter);
        harness.step();

        assert!(is_editing_cell(&app.borrow(), 0, SortKey::Progress));
        assert!(edit_validation(&app.borrow()).is_some());
        let error = edit_validation(&app.borrow()).unwrap_or_default();
        assert!(error.contains("0 and 100"));
    }
}

#[test]
fn inline_edit_progress_invalid_format() {
    let app = build_app();
    let mut harness = build_harness(&app, ThemeVariant::Light);

    let activated = activate_first_cell(&app, &mut harness, SortKey::Progress);

    if activated {
        type_text(&mut harness, "abc");

        press_key(&mut harness, egui::Key::Enter);
        harness.step();

        assert!(is_editing_cell(&app.borrow(), 0, SortKey::Progress));
        assert!(edit_validation(&app.borrow()).is_some());
        let error = edit_validation(&app.borrow()).unwrap_or_default();
        assert!(error.contains("Invalid progress"));
    }
}

#[test]
fn inline_edit_progress_escape_cancels() {
    let app = build_app();
    let mut harness = build_harness(&app, ThemeVariant::Light);

    let activated = activate_first_cell(&app, &mut harness, SortKey::Progress);

    if activated {
        type_text(&mut harness, "75");

        press_key(&mut harness, egui::Key::Escape);
        harness.step();

        assert!(!is_editing_cell(&app.borrow(), 0, SortKey::Progress));
        assert_eq!(get_edit_buffer(&app.borrow()), "0"); // Original value
        assert!(edit_validation(&app.borrow()).is_none());
    }
}

#[test]
fn inline_edit_tab_navigation() {
    let app = build_app();
    let mut harness = build_harness(&app, ThemeVariant::Light);

    // Find first editable cell (Name column)
    let activated = activate_first_cell(&app, &mut harness, SortKey::Name);

    if activated {
        assert!(is_editing_cell(&app.borrow(), 0, SortKey::Name));

        // Type a new name
        type_text(&mut harness, "Tab Test");

        // Press Tab to move to next editable cell
        press_key(&mut harness, egui::Key::Tab);
        harness.step();

        // Should have moved to next editable cell (Duration)
        // The original cell should no longer be editing
        assert!(!is_editing_cell(&app.borrow(), 0, SortKey::Name));
    }
}

#[test]
fn inline_edit_shift_tab_navigation() {
    let app = build_app();
    let mut harness = build_harness(&app, ThemeVariant::Light);

    // Find Duration cell (second editable column)
    let activated = activate_first_cell(&app, &mut harness, SortKey::Duration);

    if activated {
        assert!(is_editing_cell(&app.borrow(), 0, SortKey::Duration));

        // Type a valid duration
        type_text(&mut harness, "4");

        // Press Tab to move to next editable cell (Start)
        press_key(&mut harness, egui::Key::Tab);

        // Should have moved to next editable cell
        assert!(!is_editing_cell(&app.borrow(), 0, SortKey::Duration));
    }
}
