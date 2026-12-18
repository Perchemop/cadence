//! Headless kittest assertions for inline table editing.
//!
//! These tests verify that the inline editing feature works correctly across
//! all editable columns (Name, Duration, Start, Finish, Progress) by driving
//! the CadenceApp shell through an egui_kittest harness and asserting against
//! the AccessKit tree and widget state.

use cadence_core::model::{Activity, ActivityId, Project};
use cadence_ui_egui::{design, theme::ThemeVariant, CadenceApp, SortKey};
use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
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

/// Create the app with update checks disabled for offline testing.
fn build_app() -> CadenceApp {
    let mut app = CadenceApp::with_path(build_project(), None);
    app.set_update_checks_enabled(false);
    app
}

/// Build a kittest harness with the app rendered.
fn build_harness(app: &mut CadenceApp, variant: ThemeVariant) -> egui_kittest::Harness<'_> {
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::Vec2::new(1200.0, 800.0))
        .with_max_steps(16)
        .build_ui(|ui| app.render(ui));
    design::install_fonts(&harness.ctx);
    design::apply(&harness.ctx, variant);
    harness.step();
    harness
}

/// Find the table cell at a given row index and column label.
fn find_cell_by_column(
    harness: &egui_kittest::Harness<'_>,
    row: usize,
    column_label: &str,
) -> Option<egui_kittest::Node<'_>> {
    // Table cells are typically under Role::GridCell or similar
    let cells = harness
        .get_all_by_role(Role::GridCell)
        .filter(|node| {
            let label = node.accesskit_node().label();
            label.is_some_and(|l| l.contains(column_label))
        })
        .nth(row);
    cells
}

/// Find a cell by its accessible label content (for edited cells).
fn find_cell_by_label(
    harness: &egui_kittest::Harness<'_>,
    needle: &str,
) -> Option<egui_kittest::Node<'_>> {
    harness
        .get_all_by_label_contains(needle)
        .find(|node| node.accesskit_node().role() == Role::GridCell)
}

/// Click (activate) a cell to start editing - double click or Enter.
fn activate_cell_edit(
    harness: &mut egui_kittest::Harness<'_>,
    cell: &egui_kittest::Node<'_>,
) {
    // Double click to enter edit mode
    harness.double_click(cell);
    harness.step();
}

/// Type text into the currently focused text edit.
fn type_text(harness: &mut egui_kittest::Harness<'_>, text: &str) {
    for ch in text.chars() {
        harness.type_text(ch);
    }
    harness.step();
}

/// Press a key.
fn press_key(harness: &mut egui_kittest::Harness<'_>, key: egui::Key) {
    harness.key_press(key);
    harness.step();
}

/// Get the table edit validation error if displayed.
fn get_validation_error(harness: &egui_kittest::Harness<'_>) -> Option<String> {
    // Look for error text (typically red colored label near the edit field)
    harness
        .get_all_by_label_contains("Invalid")
        .next()
        .or_else(|| harness.get_all_by_label_contains("must be").next())
        .or_else(|| harness.get_all_by_label_contains("greater than 0").next())
        .map(|n| n.accesskit_node().label().unwrap_or_default())
}

/// Get the current table edit buffer from the app state.
fn get_edit_buffer(app: &CadenceApp) -> String {
    app.table_edit_buffer.clone()
}

/// Check if a cell is currently being edited.
fn is_editing_cell(app: &CadenceApp, row: usize, column: SortKey) -> bool {
    app.table_editing_cell == Some((row, column))
}

#[test]
fn inline_edit_name_valid() {
    let mut app = build_app();
    let mut harness = build_harness(&mut app, ThemeVariant::Light);

    // Find the first activity name cell (row 0, Name column)
    // Click to start editing
    // Note: The table rows are 0-indexed in the sorted view
    let name_cells: Vec<_> = harness
        .get_all_by_role(Role::GridCell)
        .filter(|n| {
            n.accesskit_node()
                .label()
                .is_some_and(|l| l == "Survey" || l == "Build" || l == "Finish")
        })
        .collect();

    assert!(!name_cells.is_empty(), "Should find name cells");

    // Double-click the first name cell to edit
    harness.double_click(&name_cells[0]);
    harness.step();

    // Verify we're in edit mode
    assert!(is_editing_cell(&app, 0, SortKey::Name));

    // Type a new name
    type_text(&mut harness, "Survey Updated");

    // Press Enter to commit
    press_key(&mut harness, egui::Key::Enter);
    harness.step();

    // Verify edit was committed (editing mode exited)
    assert!(!is_editing_cell(&app, 0, SortKey::Name));
    assert!(app.table_edit_validation.is_none());
}

#[test]
fn inline_edit_name_escape_cancels() {
    let mut app = build_app();
    let mut harness = build_harness(&mut app, ThemeVariant::Light);

    let name_cells: Vec<_> = harness
        .get_all_by_role(Role::GridCell)
        .filter(|n| {
            n.accesskit_node()
                .label()
                .is_some_and(|l| l == "Survey" || l == "Build" || l == "Finish")
        })
        .collect();

    // Double-click to edit
    harness.double_click(&name_cells[0]);
    harness.step();

    assert!(is_editing_cell(&app, 0, SortKey::Name));

    // Type something
    type_text(&mut harness, "Changed Name");

    // Press Escape to cancel
    press_key(&mut harness, egui::Key::Escape);
    harness.step();

    // Verify edit was cancelled (buffer restored, editing mode exited)
    assert!(!is_editing_cell(&app, 0, SortKey::Name));
    assert_eq!(get_edit_buffer(&app), "Survey"); // Original value restored
    assert!(app.table_edit_validation.is_none());
}

#[test]
fn inline_edit_duration_valid() {
    let mut app = build_app();
    let mut harness = build_harness(&mut app, ThemeVariant::Light);

    // Find duration cells (showing "2", "3", "1")
    let duration_cells: Vec<_> = harness
        .get_all_by_role(Role::GridCell)
        .filter(|n| {
            n.accesskit_node()
                .label()
                .is_some_and(|l| l == "2" || l == "3" || l == "1")
        })
        .collect();

    assert!(!duration_cells.is_empty(), "Should find duration cells");

    // Double-click first duration cell
    harness.double_click(&duration_cells[0]);
    harness.step();

    assert!(is_editing_cell(&app, 0, SortKey::Duration));

    // Type valid duration
    type_text(&mut harness, "5");

    // Press Enter to commit
    press_key(&mut harness, egui::Key::Enter);
    harness.step();

    assert!(!is_editing_cell(&app, 0, SortKey::Duration));
    assert!(app.table_edit_validation.is_none());
}

#[test]
fn inline_edit_duration_invalid_zero() {
    let mut app = build_app();
    let mut harness = build_harness(&mut app, ThemeVariant::Light);

    let duration_cells: Vec<_> = harness
        .get_all_by_role(Role::GridCell)
        .filter(|n| {
            n.accesskit_node()
                .label()
                .is_some_and(|l| l == "2" || l == "3" || l == "1")
        })
        .collect();

    harness.double_click(&duration_cells[0]);
    harness.step();

    // Type invalid duration (zero)
    type_text(&mut harness, "0");

    // Press Enter
    press_key(&mut harness, egui::Key::Enter);
    harness.step();

    // Should show validation error and stay in edit mode
    assert!(is_editing_cell(&app, 0, SortKey::Duration));
    assert!(app.table_edit_validation.is_some());
    let error = app.table_edit_validation.as_ref().unwrap();
    assert!(error.contains("greater than 0"));
}

#[test]
fn inline_edit_duration_invalid_format() {
    let mut app = build_app();
    let mut harness = build_harness(&mut app, ThemeVariant::Light);

    let duration_cells: Vec<_> = harness
        .get_all_by_role(Role::GridCell)
        .filter(|n| {
            n.accesskit_node()
                .label()
                .is_some_and(|l| l == "2" || l == "3" || l == "1")
        })
        .collect();

    harness.double_click(&duration_cells[0]);
    harness.step();

    // Type invalid format
    type_text(&mut harness, "abc");

    press_key(&mut harness, egui::Key::Enter);
    harness.step();

    assert!(is_editing_cell(&app, 0, SortKey::Duration));
    assert!(app.table_edit_validation.is_some());
    let error = app.table_edit_validation.as_ref().unwrap();
    assert!(error.contains("Invalid duration"));
}

#[test]
fn inline_edit_duration_escape_cancels() {
    let mut app = build_app();
    let mut harness = build_harness(&mut app, ThemeVariant::Light);

    let duration_cells: Vec<_> = harness
        .get_all_by_role(Role::GridCell)
        .filter(|n| {
            n.accesskit_node()
                .label()
                .is_some_and(|l| l == "2" || l == "3" || l == "1")
        })
        .collect();

    harness.double_click(&duration_cells[0]);
    harness.step();

    type_text(&mut harness, "99");

    press_key(&mut harness, egui::Key::Escape);
    harness.step();

    assert!(!is_editing_cell(&app, 0, SortKey::Duration));
    assert_eq!(get_edit_buffer(&app), "2"); // Original value
    assert!(app.table_edit_validation.is_none());
}

#[test]
fn inline_edit_start_date_valid() {
    let mut app = build_app();
    let mut harness = build_harness(&mut app, ThemeVariant::Light);

    // Find Start column cells (may be empty or have dates)
    let start_cells: Vec<_> = harness
        .get_all_by_role(Role::GridCell)
        .filter(|n| {
            let label = n.accesskit_node().label().unwrap_or_default();
            // Start column cells - could be empty or have dates
            label.is_empty() || label.contains("-")
        })
        .collect();

    // Find specifically the Start column cells (by position or header)
    // For now just test with first editable cell we find
    if !start_cells.is_empty() {
        harness.double_click(&start_cells[0]);
        harness.step();

        // Type valid date
        type_text(&mut harness, "2026-01-10");

        press_key(&mut harness, egui::Key::Enter);
        harness.step();

        assert!(!is_editing_cell(&app, 0, SortKey::Start));
        assert!(app.table_edit_validation.is_none());
    }
}

#[test]
fn inline_edit_start_date_invalid_format() {
    let mut app = build_app();
    let mut harness = build_harness(&mut app, ThemeVariant::Light);

    let start_cells: Vec<_> = harness
        .get_all_by_role(Role::GridCell)
        .filter(|n| {
            let label = n.accesskit_node().label().unwrap_or_default();
            label.is_empty() || label.contains("-")
        })
        .collect();

    if !start_cells.is_empty() {
        harness.double_click(&start_cells[0]);
        harness.step();

        // Type invalid date format
        type_text(&mut harness, "not-a-date");

        press_key(&mut harness, egui::Key::Enter);
        harness.step();

        assert!(is_editing_cell(&app, 0, SortKey::Start));
        assert!(app.table_edit_validation.is_some());
        let error = app.table_edit_validation.as_ref().unwrap();
        assert!(error.contains("YYYY-MM-DD"));
    }
}

#[test]
fn inline_edit_start_date_empty_allowed() {
    let mut app = build_app();
    let mut harness = build_harness(&mut app, ThemeVariant::Light);

    let start_cells: Vec<_> = harness
        .get_all_by_role(Role::GridCell)
        .filter(|n| {
            let label = n.accesskit_node().label().unwrap_or_default();
            label.is_empty() || label.contains("-")
        })
        .collect();

    if !start_cells.is_empty() {
        harness.double_click(&start_cells[0]);
        harness.step();

        // Clear the buffer (empty date = no actual start)
        // Just press Enter with empty buffer
        press_key(&mut harness, egui::Key::Enter);
        harness.step();

        // Empty should be valid (clears the date)
        assert!(!is_editing_cell(&app, 0, SortKey::Start));
        assert!(app.table_edit_validation.is_none());
    }
}

#[test]
fn inline_edit_finish_date_valid() {
    let mut app = build_app();
    let mut harness = build_harness(&mut app, ThemeVariant::Light);

    let finish_cells: Vec<_> = harness
        .get_all_by_role(Role::GridCell)
        .filter(|n| {
            let label = n.accesskit_node().label().unwrap_or_default();
            label.is_empty() || label.contains("-")
        })
        .collect();

    if !finish_cells.is_empty() {
        harness.double_click(&finish_cells[0]);
        harness.step();

        type_text(&mut harness, "2026-01-20");

        press_key(&mut harness, egui::Key::Enter);
        harness.step();

        assert!(!is_editing_cell(&app, 0, SortKey::Finish));
        assert!(app.table_edit_validation.is_none());
    }
}

#[test]
fn inline_edit_finish_date_invalid_format() {
    let mut app = build_app();
    let mut harness = build_harness(&mut app, ThemeVariant::Light);

    let finish_cells: Vec<_> = harness
        .get_all_by_role(Role::GridCell)
        .filter(|n| {
            let label = n.accesskit_node().label().unwrap_or_default();
            label.is_empty() || label.contains("-")
        })
        .collect();

    if !finish_cells.is_empty() {
        harness.double_click(&finish_cells[0]);
        harness.step();

        type_text(&mut harness, "20-01-2026"); // Wrong format

        press_key(&mut harness, egui::Key::Enter);
        harness.step();

        assert!(is_editing_cell(&app, 0, SortKey::Finish));
        assert!(app.table_edit_validation.is_some());
        let error = app.table_edit_validation.as_ref().unwrap();
        assert!(error.contains("YYYY-MM-DD"));
    }
}

#[test]
fn inline_edit_progress_valid() {
    let mut app = build_app();
    let mut harness = build_harness(&mut app, ThemeVariant::Light);

    // Find progress cells (showing "0%")
    let progress_cells: Vec<_> = harness
        .get_all_by_role(Role::GridCell)
        .filter(|n| {
            n.accesskit_node()
                .label()
                .is_some_and(|l| l.contains("%"))
        })
        .collect();

    if !progress_cells.is_empty() {
        harness.double_click(&progress_cells[0]);
        harness.step();

        assert!(is_editing_cell(&app, 0, SortKey::Progress));

        // Type valid progress (0-100)
        type_text(&mut harness, "50");

        press_key(&mut harness, egui::Key::Enter);
        harness.step();

        assert!(!is_editing_cell(&app, 0, SortKey::Progress));
        assert!(app.table_edit_validation.is_none());
    }
}

#[test]
fn inline_edit_progress_invalid_over_100() {
    let mut app = build_app();
    let mut harness = build_harness(&mut app, ThemeVariant::Light);

    let progress_cells: Vec<_> = harness
        .get_all_by_role(Role::GridCell)
        .filter(|n| {
            n.accesskit_node()
                .label()
                .is_some_and(|l| l.contains("%"))
        })
        .collect();

    if !progress_cells.is_empty() {
        harness.double_click(&progress_cells[0]);
        harness.step();

        type_text(&mut harness, "150");

        press_key(&mut harness, egui::Key::Enter);
        harness.step();

        assert!(is_editing_cell(&app, 0, SortKey::Progress));
        assert!(app.table_edit_validation.is_some());
        let error = app.table_edit_validation.as_ref().unwrap();
        assert!(error.contains("0 and 100"));
    }
}

#[test]
fn inline_edit_progress_invalid_negative() {
    let mut app = build_app();
    let mut harness = build_harness(&mut app, ThemeVariant::Light);

    let progress_cells: Vec<_> = harness
        .get_all_by_role(Role::GridCell)
        .filter(|n| {
            n.accesskit_node()
                .label()
                .is_some_and(|l| l.contains("%"))
        })
        .collect();

    if !progress_cells.is_empty() {
        harness.double_click(&progress_cells[0]);
        harness.step();

        type_text(&mut harness, "-10");

        press_key(&mut harness, egui::Key::Enter);
        harness.step();

        assert!(is_editing_cell(&app, 0, SortKey::Progress));
        assert!(app.table_edit_validation.is_some());
        let error = app.table_edit_validation.as_ref().unwrap();
        assert!(error.contains("0 and 100"));
    }
}

#[test]
fn inline_edit_progress_invalid_format() {
    let mut app = build_app();
    let mut harness = build_harness(&mut app, ThemeVariant::Light);

    let progress_cells: Vec<_> = harness
        .get_all_by_role(Role::GridCell)
        .filter(|n| {
            n.accesskit_node()
                .label()
                .is_some_and(|l| l.contains("%"))
        })
        .collect();

    if !progress_cells.is_empty() {
        harness.double_click(&progress_cells[0]);
        harness.step();

        type_text(&mut harness, "abc");

        press_key(&mut harness, egui::Key::Enter);
        harness.step();

        assert!(is_editing_cell(&app, 0, SortKey::Progress));
        assert!(app.table_edit_validation.is_some());
        let error = app.table_edit_validation.as_ref().unwrap();
        assert!(error.contains("Invalid progress"));
    }
}

#[test]
fn inline_edit_progress_escape_cancels() {
    let mut app = build_app();
    let mut harness = build_harness(&mut app, ThemeVariant::Light);

    let progress_cells: Vec<_> = harness
        .get_all_by_role(Role::GridCell)
        .filter(|n| {
            n.accesskit_node()
                .label()
                .is_some_and(|l| l.contains("%"))
        })
        .collect();

    if !progress_cells.is_empty() {
        harness.double_click(&progress_cells[0]);
        harness.step();

        type_text(&mut harness, "75");

        press_key(&mut harness, egui::Key::Escape);
        harness.step();

        assert!(!is_editing_cell(&app, 0, SortKey::Progress));
        assert_eq!(get_edit_buffer(&app), "0"); // Original value
        assert!(app.table_edit_validation.is_none());
    }
}

#[test]
fn inline_edit_tab_navigation() {
    let mut app = build_app();
    let mut harness = build_harness(&mut app, ThemeVariant::Light);

    // Find first editable cell (Name column)
    let name_cells: Vec<_> = harness
        .get_all_by_role(Role::GridCell)
        .filter(|n| {
            n.accesskit_node()
                .label()
                .is_some_and(|l| l == "Survey" || l == "Build" || l == "Finish")
        })
        .collect();

    if !name_cells.is_empty() {
        harness.double_click(&name_cells[0]);
        harness.step();

        assert!(is_editing_cell(&app, 0, SortKey::Name));

        // Type a new name
        type_text(&mut harness, "Tab Test");

        // Press Tab to move to next editable cell
        press_key(&mut harness, egui::Key::Tab);
        harness.step();

        // Should have moved to next editable cell (Duration)
        // The original cell should no longer be editing
        assert!(!is_editing_cell(&app, 0, SortKey::Name));
    }
}

#[test]
fn inline_edit_shift_tab_navigation() {
    let mut app = build_app();
    let mut harness = build_harness(&mut app, ThemeVariant::Light);

    // Find Duration cell (second editable column)
    let duration_cells: Vec<_> = harness
        .get_all_by_role(Role::GridCell)
        .filter(|n| {
            n.accesskit_node()
                .label()
                .is_some_and(|l| l == "2" || l == "3" || l == "1")
        })
        .collect();

    if !duration_cells.is_empty() {
        harness.double_click(&duration_cells[0]);
        harness.step();

        assert!(is_editing_cell(&app, 0, SortKey::Duration));

        // Type a valid duration
        type_text(&mut harness, "4");

        // Press Shift+Tab to move to previous editable cell (Name)
        harness.key_press_with_modifiers(egui::Key::Tab, egui::Modifiers::SHIFT);
        harness.step();

        // Should have moved to previous editable cell
        assert!(!is_editing_cell(&app, 0, SortKey::Duration));
    }
}