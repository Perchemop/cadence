//! egui/eframe user interface for Cadence.
//!
//! Phase 2 starts here: a small, dependency-light shell that renders the
//! scheduled project in a window. The scheduling engine remains the single
//! source of truth; this crate only displays its results and routes edits
//! through the command layer.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::PathBuf;
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use cadence_assistant::{
    map_proposal_to_commands, parse_proposal_response, AssistantProvider, HttpProvider,
    ProposedChange,
};
use cadence_commands::{
    AddResourceToActivity, AssignActivityWbs, CaptureBaseline, Command, CommandStack,
    CreateCalendar, CreateRelationship, CreateResource, DeleteCalendar, DeleteDailyNote,
    DeleteProduction, DeleteRelationship, DeleteResource, RemoveBaseline, RemoveLookaheadSnapshot,
    RemoveResourceFromActivity, RenameActivity, RenameCalendar, RenameResource,
    SetActivityActualCost, SetActivityActualDates, SetActivityBudget, SetActivityCalendar,
    SetActivityConstraint, SetActivityDuration, SetActivityLocation, SetActivityOwner,
    SetActivityProgress, SetActivityPromise, SetCalendarDefinition, SetRelationshipLag,
    SetRelationshipType, SetResourceCapacity, SetResourceKind,
};
use cadence_commands::{
    ClearAssignmentCostOverride, SetAssignmentCostOverride, SetAssignmentUnits,
    SetResourceCostRate, SetResourceRatePeriods,
};
use cadence_core::audit::{audit, AuditConfig, AuditReport, CheckOutcome, Finding};
use cadence_core::settings::SettingsContext;

use cadence_core::calendar_set::CalendarId;
use cadence_core::clash::location_clashes;
use cadence_core::engine::schedule;
use cadence_core::engine::Schedule;
use cadence_core::engine::{
    activity_progress, evm_metrics, level_resources, resource_conflicts, resource_histogram,
    schedule_with_progress, ProgressState, ResourceConflict, ResourceHistogram,
};
use cadence_core::lookahead::{lookahead, LookaheadEntry};
use cadence_core::model::FULL_UNITS;
use cadence_core::model::{
    Activity, ActivityId, Baseline, BaselineId, Calendar, Constraint, DailyNoteId, EvmMetrics,
    LinkType, LookaheadSnapshotEntry, LookaheadSnapshotId, ProductionEntryId, Project,
    RelationshipId, ResourceId, ResourceKind,
};
use cadence_core::wbs::WbsId;
use egui::{Align2, Color32, ComboBox, Context, Grid, Pos2, Rect, ScrollArea, Sense, Ui, Vec2};
use egui_extras::DatePickerButton;
use time::{Date, Month};

use crate::theme::ThemeVariant;

pub mod command_palette;
pub mod crash;
pub mod design;
pub mod design_tokens;
pub mod theme;
// Update checking lives in crates/update-check (D27);
// re-export the module so the public path `cadence_ui_egui::update_check`
// is unchanged from when the code was an inline module.
pub use cadence_update_check::update_check;

/// Accent colour used for selection and highlights in both themes.
pub use design::ACCENT;

/// Design tokens shared by the light and dark themes.
#[derive(Debug, Clone, Copy)]
pub struct DesignTokens {
    /// Primary accent.
    pub accent: Color32,
    /// Critical activity colour.
    pub critical: Color32,
    /// Non-critical activity colour.
    pub normal: Color32,
    /// Primary action background.
    pub primary_bg: Color32,
    /// Accent background (for selected tabs).
    pub accent_bg: Color32,
    /// Panel/Toolbar background.
    pub panel_bg: Color32,
    /// Panel corner radius (soft — 8px).
    pub panel_radius: f32,
    /// UI density (Compact / Standard / Comfortable).
    pub density: crate::design_tokens::Density,
}

impl DesignTokens {
    /// Tokens for the requested theme variant, sourced from the design palette so
    /// both themes keep their WCAG AA verified contrast.
    pub fn for_variant(variant: ThemeVariant) -> Self {
        let colors = design::palette(variant);
        let tokens = design_tokens::light_tokens(); // get radius from tokens
        Self {
            accent: ACCENT,
            critical: colors.critical,
            normal: colors.normal,
            primary_bg: ACCENT.linear_multiply(0.15),
            accent_bg: ACCENT.linear_multiply(0.2),
            panel_bg: colors.panel.linear_multiply(0.95),
            panel_radius: tokens.radius.soft,
            density: design_tokens::Density::Standard,
        }
    }

    /// Creates DesignTokens from the new comprehensive token system.
    pub fn from_theme(theme: &dyn design::Theme) -> Self {
        let colors = theme.colors();
        let radius = theme.radius();
        Self {
            accent: colors.accent,
            critical: colors.status_critical,
            normal: colors.status_normal,
            primary_bg: colors.accent.linear_multiply(0.15),
            accent_bg: colors.accent.linear_multiply(0.2),
            panel_bg: colors.surface_raised,
            panel_radius: radius.soft,
            density: theme.density(),
        }
    }
}

/// Apply a theme to an egui context using the new token system.
pub fn apply_theme(
    ctx: &Context,
    variant: ThemeVariant,
    density: design_tokens::Density,
    _high_contrast: bool,
) {
    let registry = design::theme_registry();
    let mut registry = registry.lock().unwrap();

    // Update density on all themes
    design::Theme::set_density(registry.light_mut(), density);
    design::Theme::set_density(registry.dark_mut(), density);
    design::Theme::set_density(registry.high_contrast_mut(), density);

    // Apply the theme
    registry.apply(ctx, variant);
}

/// Apply a theme using the new Theme trait.
pub fn apply_theme_with(ctx: &Context, theme: &dyn design::Theme) {
    theme.apply(ctx);
}

/// Sort key for the activity table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SortKey {
    Name,
    Wbs,
    Duration,
    RemainingDuration,
    Start,
    Finish,
    Progress,
    Float,
    Critical,
}

impl SortKey {
    /// Every data column that can be shown in the activity table, in the order
    /// they appear left to right.
    fn ordered_columns() -> Vec<SortKey> {
        vec![
            SortKey::Name,
            SortKey::Wbs,
            SortKey::Duration,
            SortKey::RemainingDuration,
            SortKey::Start,
            SortKey::Finish,
            SortKey::Progress,
            SortKey::Float,
            SortKey::Critical,
        ]
    }

    /// Every data column as a set (for membership tests).
    fn all_columns() -> BTreeSet<SortKey> {
        Self::ordered_columns().into_iter().collect()
    }

    /// Human-readable column label.
    fn label(self) -> &'static str {
        match self {
            SortKey::Name => "Activity",
            SortKey::Wbs => "WBS",
            SortKey::Duration => "Dur",
            SortKey::RemainingDuration => "Rem Dur",
            SortKey::Start => "Start",
            SortKey::Finish => "Finish",
            SortKey::Progress => "Progress",
            SortKey::Float => "Float",
            SortKey::Critical => "Critical",
        }
    }

    /// Fixed pixel width of the column, or `0.0` when it flexes to fill.
    fn width(self) -> f32 {
        match self {
            SortKey::Name => 0.0,
            SortKey::Wbs => 120.0,
            SortKey::Duration => 60.0,
            SortKey::RemainingDuration => 72.0,
            SortKey::Start => 96.0,
            SortKey::Finish => 96.0,
            SortKey::Progress => 72.0,
            SortKey::Float => 56.0,
            SortKey::Critical => 64.0,
        }
    }
}

/// Which top-level view is shown. Public so an embedding host (and the
/// AccessKit harness) can select the initial view.
pub use cadence_core::model::ViewMode;

/// Which chrome group a view belongs to in the two-tier view switcher: the
/// three core tabs stay always visible; the seven specialist views live in
/// labelled groups inside the More-views menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ViewGroup {
    /// Always-visible core tabs (Table, Gantt, Resources).
    Core,
    /// "Plan & time" group: snapshots and working calendars.
    PlanTime,
    /// "Progress & site" group: site records and short-interval planning.
    ProgressSite,
    /// "Quality & assist" group: schedule quality and the assistant.
    Quality,
}

impl ViewGroup {
    /// The caption rendered above the group in the menus.
    fn label(self) -> &'static str {
        match self {
            ViewGroup::Core => "Core views",
            ViewGroup::PlanTime => "Plan & time",
            ViewGroup::ProgressSite => "Progress & site",
            ViewGroup::Quality => "Quality & assist",
        }
    }
}

/// Everything the chrome needs to present a view, in one place: the View
/// menu, the core tab strip and the More-views menu all render from this
/// table, so the three surfaces can never drift apart. Fields:
/// `(mode, label, tooltip, icon, group, shortcut)` — the shortcut string is
/// shown in the View menu only and matches the Ctrl+N handler verbatim.
/// Entries are ordered by group so menu captions never repeat.
const VIEW_META: [(ViewMode, &str, &str, &str, ViewGroup, &str); 10] = [
    (
        ViewMode::Table,
        "Table",
        "Activity table: list, sort, edit and link activities",
        egui_phosphor::regular::TABLE,
        ViewGroup::Core,
        "Ctrl+1",
    ),
    (
        ViewMode::Gantt,
        "Gantt",
        "Gantt chart: bars, dependencies, milestones, today line",
        egui_phosphor::regular::CHART_BAR,
        ViewGroup::Core,
        "Ctrl+2",
    ),
    (
        ViewMode::Resources,
        "Resources",
        "Assignments, usage histograms and cost rates",
        egui_phosphor::regular::USERS,
        ViewGroup::Core,
        "Ctrl+3",
    ),
    (
        ViewMode::Baselines,
        "Baselines",
        "Saved schedule snapshots to compare against",
        egui_phosphor::regular::STACK,
        ViewGroup::PlanTime,
        "Ctrl+4",
    ),
    (
        ViewMode::Calendars,
        "Calendars",
        "Working-day calendars and holiday exceptions",
        egui_phosphor::regular::CALENDAR,
        ViewGroup::PlanTime,
        "Ctrl+5",
    ),
    (
        ViewMode::Lookahead,
        "Lookahead",
        "Rolling short-interval window and snapshots",
        egui_phosphor::regular::BINOCULARS,
        ViewGroup::ProgressSite,
        "Ctrl+7",
    ),
    (
        ViewMode::Diary,
        "Diary",
        "Dated site notes linked to activities",
        egui_phosphor::regular::NOTE_PENCIL,
        ViewGroup::ProgressSite,
        "Ctrl+8",
    ),
    (
        ViewMode::Production,
        "Production",
        "Actual progress per activity and date",
        egui_phosphor::regular::GAUGE,
        ViewGroup::ProgressSite,
        "Ctrl+9",
    ),
    (
        ViewMode::Audit,
        "Audit",
        "Schedule-quality checks over the programme",
        egui_phosphor::regular::SHIELD_CHECK,
        ViewGroup::Quality,
        "Ctrl+6",
    ),
    (
        ViewMode::Assistant,
        "Assistant",
        "AI assistant for proposal review",
        egui_phosphor::regular::CHAT_CIRCLE_TEXT,
        ViewGroup::Quality,
        "",
    ),
];

/// Severity of a `status_message`, used to pick its colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusSeverity {
    Info,
    Success,
    Warning,
    Error,
}

impl StatusSeverity {
    /// Classify a status message by its wording.
    pub fn from_message(message: &str) -> Self {
        let lower = message.to_ascii_lowercase();
        if lower.contains("cannot")
            || lower.contains("must")
            || lower.contains("select")
            || lower.contains("empty")
            || lower.contains("invalid")
            || lower.contains("needs")
            || lower.contains("not a valid")
        {
            return Self::Error;
        }
        if lower.starts_with("saved")
            || lower.starts_with("opened")
            || lower.starts_with("activity created")
            || lower.starts_with("report")
            || lower.starts_with("gantt printed")
            || lower.starts_with("diary note")
            || lower.starts_with("production entry")
            || lower.starts_with("activity deleted")
        {
            return Self::Success;
        }
        if lower.contains("warning") || lower.contains("warn") {
            return Self::Warning;
        }
        Self::Info
    }

    /// Colour for this severity, taken from the design tokens.
    pub fn color(self, variant: ThemeVariant) -> Color32 {
        let palette = design::palette(variant);
        match self {
            Self::Info => palette.text_muted,
            Self::Success => palette.ok,
            Self::Warning => palette.warn,
            Self::Error => palette.critical,
        }
    }
}

/// How long an info or success status message stays visible before it is
/// auto-cleared. Errors and warnings persist until dismissed or replaced.
const STATUS_MESSAGE_TTL: Duration = Duration::from_secs(5);

/// Whether a shown status message should be auto-cleared right now.
///
/// Info and success messages expire after the TTL; warnings and errors do
/// not. Pure so it can be unit-tested without an egui context.
fn should_auto_clear_status(severity: StatusSeverity, shown_at: Instant, now: Instant) -> bool {
    matches!(severity, StatusSeverity::Info | StatusSeverity::Success)
        && now.duration_since(shown_at) > STATUS_MESSAGE_TTL
}

/// One row in the diary view: identifier, date, content, activity link and
/// lookahead-window link.
type DiaryRow = (DailyNoteId, Date, String, Option<ActivityId>, Option<Date>);

const CONSTRAINT_LABELS: [&str; 8] = [
    "As soon as possible",
    "As late as possible",
    "Start no earlier than",
    "Start no later than",
    "Finish no earlier than",
    "Finish no later than",
    "Must start on",
    "Must finish on",
];

/// Labels for the resource kinds, in the order of [`ResourceKind`].
const RESOURCE_KIND_LABELS: [&str; 3] = ["Labour", "Equipment", "Material"];

/// Labels for the four relationship types, in [`LinkType::ALL`] order.
const LINK_TYPE_LABELS: [&str; 4] = [
    "Finish → Start (FS)",
    "Start → Start (SS)",
    "Finish → Finish (FF)",
    "Start → Finish (SF)",
];

/// Convert a relationship type into its index in [`LINK_TYPE_LABELS`].
fn link_type_index(link_type: LinkType) -> usize {
    LinkType::ALL
        .iter()
        .position(|candidate| *candidate == link_type)
        .unwrap_or(0)
}

/// Convert a relationship-type index back into a [`LinkType`].
fn link_type_from_index(index: usize) -> LinkType {
    LinkType::ALL[index.min(LinkType::ALL.len() - 1)]
}

/// The display label for a relationship-type index.
fn link_type_label(index: usize) -> &'static str {
    LINK_TYPE_LABELS[index.min(LINK_TYPE_LABELS.len() - 1)]
}

/// Validate the inspector's predecessor/successor choice.
fn link_endpoints(
    predecessor: Option<ActivityId>,
    successor: Option<ActivityId>,
) -> Result<(ActivityId, ActivityId), String> {
    match (predecessor, successor) {
        (Some(predecessor), Some(successor)) if predecessor != successor => {
            Ok((predecessor, successor))
        }
        (Some(_), Some(_)) => Err("A link needs two different activities".to_string()),
        _ => Err("Choose both a predecessor and a successor".to_string()),
    }
}

/// Convert a resource kind into its index in [`RESOURCE_KIND_LABELS`].
fn resource_kind_index(kind: ResourceKind) -> usize {
    match kind {
        ResourceKind::Labour => 0,
        ResourceKind::Equipment => 1,
        ResourceKind::Material => 2,
    }
}

/// Convert a resource kind index back into a [`ResourceKind`].
fn resource_kind_from_index(index: usize) -> ResourceKind {
    match index {
        1 => ResourceKind::Equipment,
        2 => ResourceKind::Material,
        _ => ResourceKind::Labour,
    }
}

/// One activity's planned-versus-rescheduled finish in the progress preview.
#[derive(Debug, Clone)]
struct RescheduleRow {
    name: String,
    planned_finish: Option<Date>,
    progress_finish: Date,
    variance_days: Option<i64>,
}

/// A non-destructive preview of progress-driven rescheduling.
///
/// The preview never edits the project or its cached schedule: it answers the
/// question "if I rescheduled from recorded progress now, what would move?"
/// without committing an answer. Applying the result is a later slice.
#[derive(Debug, Clone)]
struct ReschedulePreview {
    data_date: Date,
    project_finish: Date,
    not_started: u32,
    in_progress: u32,
    complete: u32,
    rows: Vec<RescheduleRow>,
}

impl ReschedulePreview {
    /// Reschedule the project from recorded progress and collect the result.
    ///
    /// The current `plan` (if any) is the baseline the variance is measured
    /// against: a positive variance means the outstanding work now finishes
    /// later than the plan.
    fn build(project: &Project, plan: Option<&Schedule>, data_date: Date) -> Result<Self, String> {
        let schedule =
            schedule_with_progress(project, data_date).map_err(|error| error.to_string())?;
        let mut not_started = 0u32;
        let mut in_progress = 0u32;
        let mut complete = 0u32;
        let mut rows = Vec::with_capacity(project.activities.len());
        for activity in &project.activities {
            match activity_progress(activity).state {
                ProgressState::NotStarted => not_started += 1,
                ProgressState::InProgress => in_progress += 1,
                ProgressState::Complete => complete += 1,
            }
            let Some(result) = schedule.activity(activity.id) else {
                continue;
            };
            let planned_finish = plan
                .and_then(|plan| plan.activity(activity.id))
                .map(|planned| planned.scheduled_finish);
            let variance_days = planned_finish.map(|planned| {
                project
                    .calendar
                    .working_days_between(planned, result.scheduled_finish)
            });
            rows.push(RescheduleRow {
                name: activity.name.clone(),
                planned_finish,
                progress_finish: result.scheduled_finish,
                variance_days,
            });
        }
        Ok(Self {
            data_date,
            project_finish: schedule.project_finish,
            not_started,
            in_progress,
            complete,
            rows,
        })
    }
}

/// A file action deferred because the current project has unsaved changes.
#[derive(Clone)]
enum PendingFileAction {
    /// Close the window once the user resolves the unsaved changes.
    Close,
    /// Open this project once the user resolves the unsaved changes.
    Open(PathBuf),
}

use command_palette::CommandPaletteState;

/// The Cadence application state.
#[allow(dead_code)]
pub struct CadenceApp {
    project: Project,
    /// Path the project was loaded from or last saved to, if any.
    project_path: Option<PathBuf>,
    /// Recently opened project files (most recent first, max 10).
    recent_files: Vec<PathBuf>,
    /// Cached schedule result; exposed for integration tests asserting
    /// fixture invariants (F-24 design QA gate).
    #[cfg(any(test, feature = "test-support"))]
    pub schedule: Result<Schedule, String>,
    #[cfg(not(any(test, feature = "test-support")))]
    schedule: Result<Schedule, String>,
    /// Theme variant: Light, Dark, or HighContrast.
    variant: ThemeVariant,
    /// UI density: Compact, Standard, or Comfortable.
    density: design_tokens::Density,
    /// High contrast mode for accessibility.
    high_contrast: bool,
    stack: CommandStack,
    selected: Option<ActivityId>,
    sort_key: SortKey,
    sort_ascending: bool,
    view_mode: ViewMode,
    pixels_per_day: f32,
    drag_start: Option<usize>,
    /// In-flight Gantt bar move/resize drag, if any (P3-interaction).
    gantt_drag: Option<GanttDrag>,
    status_message: Option<String>,
    dirty: bool,
    /// Set when a Close or Open request must wait for the user to resolve
    /// unsaved changes through the Save / Discard / Cancel dialog.
    pending_file_action: Option<PendingFileAction>,
    /// Whether a baseline is available, shown in the status bar.
    baseline_active: bool,
    /// When the current `status_message` was first shown, used to auto-clear
    /// info and success messages after the TTL so they don't linger forever.
    status_shown_at: Option<Instant>,
    /// Earned-value metrics for the most recent baseline, shown in the status bar.
    evm_metrics: Option<EvmMetrics>,
    /// Cached critical-activity count, recomputed once per edit in `recompute`
    //  so the status bar does not rescan every frame.
    critical_count: usize,
    confirm_delete_activity: bool,
    confirm_delete_relationship: bool,
    confirm_delete_resource: bool,
    pending_delete_resource_id: Option<ResourceId>,
    confirm_delete_calendar: bool,
    confirm_delete_baseline: bool,
    pending_delete_baseline_id: Option<BaselineId>,
    confirm_delete_note: bool,
    pending_delete_note_id: Option<DailyNoteId>,
    confirm_delete_snapshot: bool,
    pending_delete_snapshot_id: Option<LookaheadSnapshotId>,
    confirm_delete_production: bool,
    pending_delete_production_id: Option<ProductionEntryId>,
    /// Extra selected rows beyond the primary selection (S2-5): ctrl-click
    /// toggles a row, shift-click selects the range from the anchor. The
    /// primary `selected` row is the anchor and always counts as selected.
    multi_selected: BTreeSet<ActivityId>,
    /// Whether the user has confirmed deleting the multi-selection.
    confirm_delete_selection: bool,
    /// Activity ids frozen when the "Delete N activities?" dialog was raised,
    /// so the count and the deletion cannot drift while the modal is open.
    confirm_delete_ids: Vec<ActivityId>,
    drag_link_type_index: usize,
    /// Whether the user has confirmed applying leveled dates (destructive).
    confirm_leveling: bool,
    selected_relationship: Option<cadence_core::model::RelationshipId>,
    /// The diary note being edited, if any (S2-10: notes are editable after
    /// creation via the undoable `UpdateDailyNote` command).
    editing_note: Option<DailyNoteId>,
    /// Buffer for the note text while a note is being edited.
    diary_edit_buffer: String,
    lag_buffer: String,
    /// Edit buffer for assistant model (plain String, not Option<String>).
    assistant_model_edit: String,
    /// Edit buffer for assistant base URL (plain String, not Option<String>).
    assistant_base_url_edit: String,
    /// Edit buffer for assistant provider name (plain String).
    assistant_provider_edit: String,
    /// Edit buffer for assistant enabled state.
    assistant_enabled_edit: bool,
    /// Edit buffer for assistant API key (plain String, not Option<SecretKey>).
    assistant_api_key_edit: String,
    /// Edit buffer for assistant temperature (plain String).
    assistant_temperature_edit: String,
    /// Edit buffer for assistant max tokens (plain String).
    assistant_max_tokens_edit: String,
    last_rel: Option<cadence_core::model::RelationshipId>,
    name_buffer: String,
    duration_buffer: String,
    /// Inline table editing state: which cell (row index, column) is being edited.
    table_editing_cell: Option<(usize, SortKey)>,
    /// Buffer for inline cell editing.
    table_edit_buffer: String,
    /// Validation error message for the currently edited cell.
    table_edit_validation: Option<String>,
    /// Row index of the cell being double-clicked (to start editing next frame).
    table_double_click_row: Option<usize>,
    /// Column key of the cell being double-clicked.
    table_double_click_col: Option<SortKey>,
    constraint_kind: usize,
    constraint_date_buffer: String,
    progress_buffer: String,
    actual_cost_buffer: String,
    actual_start_buffer: String,
    actual_finish_buffer: String,
    budget_buffer: String,
    selected_resource: Option<ResourceId>,
    resource_name_buffer: String,
    resource_kind_index: usize,
    resource_capacity_buffer: String,
    resource_cost_rate_buffer: String,
    assignment_units_buffers: BTreeMap<(ActivityId, ResourceId), String>,
    /// Draft rows of the selected resource's rate table, one (date, rate)
    /// pair per period. Edited in place and committed as a single
    /// [`SetResourceRatePeriods`] command, so the whole table edit undoes as
    /// one step.
    rate_period_buffers: Vec<(String, String)>,
    /// Per-assignment cost-override buffers, keyed like
    /// [`Self::assignment_units_buffers`]. An empty buffer means no override.
    assignment_cost_override_buffers: BTreeMap<(ActivityId, ResourceId), String>,
    leveling_report: Option<String>,
    selected_baseline: Option<BaselineId>,
    baseline_name_buffer: String,
    status_date_buffer: String,
    selected_calendar: Option<CalendarId>,
    calendar_name_buffer: String,
    calendar_weekdays: [bool; 7],
    calendar_holidays_buffer: String,
    gantt_print_path: Option<PathBuf>,
    /// Screenshot delivered by the egui 0.38 `ScreenshotCallback`, waiting to
    /// be written to the PDF the user chose. The callback captures a clone of
    /// this `Arc<Mutex<..>>` and deposits the frame here; the render loop
    /// drains it. `None` until a capture arrives.
    gantt_capture: std::sync::Arc<std::sync::Mutex<Option<std::sync::Arc<egui::ColorImage>>>>,
    crash_log: String,
    crash_notes: String,
    show_crash_dialog: bool,
    update_status: update_check::UpdateStatus,
    update_receiver: Option<mpsc::Receiver<update_check::UpdateStatus>>,
    show_update_dialog: bool,
    /// When we last checked for updates (to avoid excessive API calls).
    last_update_check: Option<Instant>,
    /// The last window title sent to the OS, so the title command is only
    /// sent when the title actually changes (each command requests a
    /// repaint, and the title only changes when the dirty flag does).
    last_window_title: Option<String>,
    /// Whether the periodic auto-update check may run. Only the headless
    /// render tests turn it off: `cargo test` must not touch the network.
    update_checks_enabled: bool,
    settings: SettingsContext,
    assistant_config: cadence_assistant::AssistantConfig,
    assistant_request_buffer: String,
    assistant_receiver: Option<mpsc::Receiver<Result<String, cadence_assistant::AssistantError>>>,
    assistant_validation_errors: Vec<cadence_assistant::ProposalError>,
    /// Whether a proposal request is in progress.
    assistant_request_in_progress: bool,
    /// Whether the proposal review panel is open.
    show_proposal_review: bool,
    /// The proposal being reviewed (separate from assistant_proposal to allow review without auto-applying).
    review_proposal: Option<cadence_assistant::Proposal>,
    /// Per-change selection state for partial apply (default all selected).
    review_selections: Vec<bool>,
    link_predecessor: Option<ActivityId>,
    link_successor: Option<ActivityId>,
    link_type_index: usize,
    link_lag_buffer: String,
    show_shortcuts_dialog: bool,
    /// Whether the release notes dialog is open.
    show_release_notes: bool,
    scroll_to_selection: bool,
    audit_report: Option<AuditReport>,
    audit_status_applied: Option<Date>,
    audit_status_buffer: String,
    audit_version: u64,
    edit_version: u64,
    lookahead_start_buffer: String,
    lookahead_weeks: usize,
    lookahead_snapshot_name_buffer: String,
    selected_lookahead_snapshot: Option<LookaheadSnapshotId>,
    diary_date_buffer: String,
    diary_content_buffer: String,
    diary_activity_buffer: String,
    diary_window_buffer: String,
    production_activity_buffer: String,
    production_date_buffer: String,
    production_percent: i64,
    production_percent_buffer: String,
    reschedule_date_buffer: String,
    reschedule_preview: Option<ReschedulePreview>,
    owner_buffer: String,
    location_buffer: String,
    wbs_buffer: Option<WbsId>,
    promised_buffer: bool,
    delay_reason_buffer: String,
    /// Resource conflicts against the current schedule, rebuilt in `recompute`
    /// against the edit version so the Resources view never recomputes per
    /// frame. Shared behind an `Arc` because the view's closures borrow `self`
    /// mutably and need an owned handle to the data.
    conflicts_cache: Arc<Vec<ResourceConflict>>,
    conflicts_version: u64,
    /// The resource-day histogram for the current schedule, rebuilt in
    /// `recompute` for the same reason; `resource_day_usage` filters it rather
    /// than rebuilding it per frame.
    histogram_cache: Arc<ResourceHistogram>,
    histogram_version: u64,
    /// The cached lookahead window, keyed by the edit version and the window
    /// (start date, weeks) the user has chosen, so panning the window or
    /// editing the programme is the only thing that rebuilds it.
    lookahead_cache: Option<Arc<Vec<LookaheadEntry>>>,
    lookahead_version: u64,
    lookahead_window: Option<(Date, usize)>,
    sorted_cache: Vec<Activity>,
    sorted_edit_version: u64,
    sorted_key: SortKey,
    sorted_ascending: bool,
    /// Filter text typed into the table view (case-insensitive substring match
    /// on the activity name; empty means "show everything").
    table_filter_buffer: String,
    /// When set, the table shows only activities on the critical path.
    table_critical_only: bool,
    /// The filtered table rows, materialised only while a filter is active.
    table_rows: Vec<Activity>,
    /// Whether `table_rows` currently holds a filtered subset.
    table_rows_active: bool,
    /// Cache keys for `table_rows`: rebuilt when any of these change.
    table_rows_edit_version: u64,
    table_rows_filter: String,
    table_rows_critical_only: bool,
    table_rows_source_len: usize,
    table_rows_sorted_key: SortKey,
    table_rows_sorted_ascending: bool,
    show_split_gantt: bool,
    visible_columns: BTreeSet<SortKey>,
    /// WBS nodes the user has collapsed in the outline (UI-only state).
    collapsed_wbs: HashSet<WbsId>,
    /// Pending activity deletion for confirmation dialog.
    pending_delete_activity_id: Option<ActivityId>,
    /// Import dialog state.
    show_import_dialog: bool,
    /// Pending import-loss disclosure (v0.36.0, gate 5): set when a successful
    /// import did not preserve every category of project data. The modal is
    /// shown once per import action; acknowledging it does not roll the import
    /// back. Holds the imported file's path and the interchange `LossReport`.
    pending_import_loss: Option<(std::path::PathBuf, cadence_interchange::LossReport)>,
    /// Export dialog state.
    show_export_dialog: bool,
    /// Command palette state (Ctrl+K)
    command_palette: CommandPaletteState,
    /// Active toast notifications, oldest first (GUI-006). The stack is
    /// capped at [`MAX_TOASTS`]; a newly pushed toast dismisses the oldest.
    toasts: Vec<ActiveToast>,
    /// Monotonic counter handing each toast a unique id, so dismissing one
    /// toast never dismisses a newer toast that reused the same text.
    next_toast_id: u64,
    /// Show the longest path / driving chain in the Gantt view (GUI-007).
    /// Persisted in the global settings so the preference survives a restart.
    show_driving_chain: bool,
    /// Whether the Table-view inspector is expanded (F-04). The user's
    /// explicit collapse/expand choice, remembered across launches and
    /// never overwritten by the auto-collapse rule below.
    inspector_expanded: bool,
    /// Inspector size the user set by dragging (F-04), persisted so the
    /// chosen width survives a restart. Clamped to
    /// [`INSPECTOR_MIN_WIDTH`]..[`INSPECTOR_MAX_WIDTH`] on write.
    inspector_width: f32,
    /// Set when the inspector was auto-collapsed by the width rule so the
    /// user's manual expand is not immediately re-collapsed (F-04).
    inspector_auto_collapsed: bool,
    /// Draft project name typed into the empty-state card's name field
    /// (F-03). Applied on "Create first activity" and cleared afterwards.
    empty_project_name_buffer: String,
    /// Id of the currently displayed schedule-error toast, so we can dismiss
    /// it when the schedule recovers (GUI-006/008 integration).
    schedule_error_toast_id: Option<String>,
}

/// Maximum simultaneously visible toasts. A push beyond this retires the
/// oldest, so rapid actions queue instead of covering the whole window.
const MAX_TOASTS: usize = 4;

/// Narrowest inspector width, in points (F-04: resizable 240-420).
const INSPECTOR_MIN_WIDTH: f32 = 240.0;
/// Widest inspector width, in points (F-04: resizable 240-420).
const INSPECTOR_MAX_WIDTH: f32 = 420.0;
/// Window width below which the inspector auto-collapses when nothing is
/// selected (F-04). At 1440 px and wider the user has room to keep it open.
const INSPECTOR_AUTO_COLLAPSE_WIDTH: f32 = 1440.0;

/// A toast in the active stack: the spec plus the expiry instant the
/// lifecycle needs. Pure data so the dismiss rules can be unit-tested
/// without a context, and the render pass stays a projection of this value.
#[derive(Debug, Clone)]
struct ActiveToast {
    spec: design_tokens::Toast,
    expires_at: Option<Instant>,
}

/// The WBS outline position of an activity, used for the F-05 default row
/// order: a path of sibling indexes from the root down to the activity's WBS
/// node, so pre-order traversal of the tree equals lexical order of the path.
/// Siblings keep outline/creation order (`WbsTree` children vec); activities
/// without a WBS node sort first with an empty path.
fn activity_wbs_path(wbs: &cadence_core::wbs::WbsTree, activity: &Activity) -> Vec<u64> {
    let Some(node_id) = activity.wbs else {
        return Vec::new();
    };
    // Walk to the root collecting (parent, child-index) pairs, then reverse.
    let mut path: Vec<u64> = Vec::new();
    let mut current = node_id;
    while let Some(node) = wbs.node(current) {
        if let Some(parent_id) = node.parent {
            if let Some(parent) = wbs.node(parent_id) {
                let index = parent
                    .children
                    .iter()
                    .position(|child| *child == current)
                    .unwrap_or(0) as u64;
                path.push(index);
                current = parent_id;
                continue;
            }
        }
        // Reached the root (or a node without a resolvable parent chain).
        break;
    }
    path.reverse();
    path
}

/// Whether an activity passes the table filter: a case-insensitive substring
/// match on the name (an empty needle matches everything), and — when
/// `critical_only` is set — only activities on the critical path.
fn activity_matches_filter(
    activity: &Activity,
    needle: &str,
    critical_only: bool,
    schedule: Option<&Schedule>,
) -> bool {
    (needle.is_empty() || activity.name.to_ascii_lowercase().contains(needle))
        && (!critical_only
            || schedule
                .and_then(|s| s.activity(activity.id))
                .map(|r| r.critical)
                .unwrap_or(false))
}

/// Export format for the export dialog.
#[derive(Clone, Copy)]
enum ExportFormat {
    Json,
    Mspdi,
    Csv,
}

impl CadenceApp {
    /// Read access for integration tests: currently edited cell (row, column).
    pub fn editing_cell(&self) -> Option<(usize, SortKey)> {
        self.table_editing_cell
    }

    /// Read access for integration tests: current inline-edit buffer.
    pub fn edit_buffer(&self) -> String {
        self.table_edit_buffer.clone()
    }

    /// Read access for integration tests: current inline-edit validation message.
    pub fn table_edit_validation_message(&self) -> Option<&str> {
        self.table_edit_validation.as_deref()
    }

    /// Return the design tokens for the current theme.
    fn design_tokens(&self) -> DesignTokens {
        // Use the new theme registry system
        let registry = design::theme_registry();
        let guard = registry.lock().unwrap();
        let theme = guard.active_theme(self.variant);
        let mut tokens = DesignTokens::from_theme(theme);
        // Override theme density with user preference
        tokens.density = self.density;
        tokens
    }

    /// Select the top-level view to show (used by embedding hosts and tests).
    /// Select an activity programmatically, loading its inspector buffers.
    ///
    /// Public seam for headless tests (the a11y harness and the evidence
    /// renders), matching [`Self::set_view_mode`] and
    /// [`Self::set_update_checks_enabled`].
    pub fn select_activity(&mut self, id: ActivityId) {
        self.select(id);
    }

    /// Select a resource programmatically, loading the resource-editor and
    /// rate-table buffers. Public seam for headless tests.
    pub fn select_resource_for_tests(&mut self, id: ResourceId) {
        self.select_resource(id);
    }

    /// Import a project from a path, driving the same `import_from_path` the
    /// Import dialog uses. Public seam for headless tests: the kittest
    /// harness cannot open a native file dialog, so tests trigger the import
    /// here and then assert on the resulting disclosure state.
    pub fn import_for_tests(&mut self, path: &std::path::Path) {
        self.import_from_path(path.to_path_buf());
    }

    /// Whether an import data-loss disclosure (v0.36.0) is currently
    /// pending. Public seam for headless tests.
    pub fn has_pending_import_loss(&self) -> bool {
        self.pending_import_loss.is_some()
    }

    /// The current status-bar message, if one is showing.
    pub fn status_message(&self) -> Option<&str> {
        self.status_message.as_deref()
    }

    /// The project currently loaded in the app.
    pub fn project(&self) -> &cadence_core::model::Project {
        &self.project
    }

    /// Open a table cell for inline editing programmatically, prefilling the
    /// buffer with the cell's current value. Public seam for headless tests:
    /// kittest cannot reliably deliver the double-click that opens a cell
    /// editor, so tests open the editor here and then drive the editing
    /// session itself (typing, commit keys) through real widget events.
    pub fn start_table_edit_for_tests(&mut self, row: usize, column: SortKey) {
        self.refresh_sorted();
        self.table_editing_cell = Some((row, column));
        self.table_edit_validation = None;
        if let Some(activity) = self.sorted_cache.get(row) {
            self.table_edit_buffer = match column {
                SortKey::Name => activity.name.clone(),
                SortKey::Duration => activity.original_duration.to_string(),
                SortKey::RemainingDuration => activity
                    .remaining_duration
                    .map(|d| d.to_string())
                    .unwrap_or_default(),
                SortKey::Start => activity
                    .actual_start
                    .map(|d| d.to_string())
                    .unwrap_or_default(),
                SortKey::Finish => activity
                    .actual_finish
                    .map(|d| d.to_string())
                    .unwrap_or_default(),
                SortKey::Progress => activity
                    .percent_complete
                    .map(|p| (p / 100).to_string())
                    .unwrap_or_else(|| "0".to_string()),
                _ => String::new(),
            };
        } else {
            self.table_editing_cell = None;
        }
    }

    pub fn set_view_mode(&mut self, mode: ViewMode) {
        self.view_mode = mode;
    }

    /// The grouped list of specialist views inside the More-views menu,
    /// rendered from [`VIEW_META`] with weak group captions.
    fn more_views_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(180.0);
        let mut group = None;
        for (mode, label, tooltip, _icon, meta_group, shortcut) in VIEW_META {
            if meta_group == ViewGroup::Core {
                continue;
            }
            if group != Some(meta_group) {
                group = Some(meta_group);
                ui.separator();
                ui.weak(meta_group.label());
            }
            let hint = if shortcut.is_empty() {
                label.to_string()
            } else {
                format!("{label} ({shortcut})")
            };
            let response = ui.radio(self.view_mode == mode, hint);
            if response.on_hover_text(tooltip).clicked() {
                self.view_mode = mode;
            }
        }
    }

    /// Build the application from a loaded project.
    pub fn new(project: Project) -> Self {
        Self::with_path(project, None)
    }

    /// Build the application from a loaded project and the file it came from.
    pub fn with_path(project: Project, path: Option<PathBuf>) -> Self {
        // Load global settings from config directory for persistence across sessions
        let global_settings = cadence_core::settings::load_global_settings()
            .unwrap_or_else(|_| cadence_core::settings::GlobalSettings::default());
        let project_settings = cadence_core::settings::ProjectSettings::default();
        let settings_context =
            cadence_core::settings::SettingsContext::new(global_settings.clone(), project_settings);
        // Read the persisted Gantt preference before `settings_context` moves
        // into the struct below.
        let show_driving_chain = settings_context.global.show_driving_chain;
        // Inspector shell state (F-04): restored from the persisted settings;
        // the width is clamped so an out-of-range hand-edited file cannot
        // wedge the panel.
        let inspector_expanded = settings_context.global.inspector_expanded;
        let inspector_width = settings_context
            .global
            .inspector_width
            .clamp(INSPECTOR_MIN_WIDTH, INSPECTOR_MAX_WIDTH);

        // Convert persisted settings to UI state
        let variant = match global_settings.theme {
            cadence_core::settings::ThemePreference::System => ThemeVariant::Dark,
            cadence_core::settings::ThemePreference::Light => ThemeVariant::Light,
            cadence_core::settings::ThemePreference::Dark => ThemeVariant::Dark,
        };
        let density = design_tokens::Density::from(global_settings.density);
        let high_contrast = global_settings.high_contrast;

        let schedule = schedule(&project).map_err(|error| error.to_string());
        let crash_log = crash::read_log().unwrap_or_default();
        let show_crash_dialog = !crash_log.is_empty();
        let update_status =
            update_check::cached_status().unwrap_or(update_check::UpdateStatus::NotChecked);
        Self {
            project,
            project_path: path,
            recent_files: Vec::new(),
            schedule,
            variant,
            density,
            high_contrast,
            stack: CommandStack::new(),
            selected: None,
            // F-05: the default row order is WBS tree order; column sorting is
            // an explicit, reversible mode (deliverable 7).
            sort_key: SortKey::Wbs,
            sort_ascending: true,
            view_mode: ViewMode::Table,
            pixels_per_day: 14.0,
            drag_start: None,
            gantt_drag: None,
            status_message: None,
            status_shown_at: None,
            last_window_title: None,
            dirty: false,
            pending_file_action: None,
            baseline_active: false,
            evm_metrics: None,
            critical_count: 0,
            confirm_delete_activity: false,
            confirm_delete_relationship: false,
            confirm_delete_resource: false,
            pending_delete_resource_id: None,
            confirm_delete_calendar: false,
            confirm_delete_baseline: false,
            pending_delete_baseline_id: None,
            confirm_delete_note: false,
            pending_delete_note_id: None,
            confirm_delete_snapshot: false,
            pending_delete_snapshot_id: None,
            confirm_delete_production: false,
            pending_delete_production_id: None,
            multi_selected: BTreeSet::new(),
            confirm_delete_selection: false,
            confirm_delete_ids: Vec::new(),
            drag_link_type_index: 0,
            confirm_leveling: false,
            selected_relationship: None,
            editing_note: None,
            diary_edit_buffer: String::new(),
            lag_buffer: String::new(),
            last_rel: None,
            name_buffer: String::new(),
            duration_buffer: String::new(),
            table_editing_cell: None,
            table_edit_buffer: String::new(),
            table_edit_validation: None,
            table_double_click_row: None,
            table_double_click_col: None,
            constraint_kind: 0,
            constraint_date_buffer: String::new(),
            progress_buffer: String::new(),
            actual_cost_buffer: String::new(),
            actual_start_buffer: String::new(),
            actual_finish_buffer: String::new(),
            budget_buffer: String::new(),
            selected_resource: None,
            resource_name_buffer: String::new(),
            resource_kind_index: 0,
            resource_capacity_buffer: "1".to_string(),
            resource_cost_rate_buffer: "0".to_string(),
            assignment_units_buffers: BTreeMap::new(),
            rate_period_buffers: Vec::new(),
            assignment_cost_override_buffers: BTreeMap::new(),
            leveling_report: None,
            selected_baseline: None,
            baseline_name_buffer: String::new(),
            status_date_buffer: today().to_string(),
            selected_calendar: None,
            calendar_name_buffer: String::new(),
            calendar_weekdays: [true, true, true, true, true, false, false],
            calendar_holidays_buffer: String::new(),
            gantt_print_path: None,
            gantt_capture: std::sync::Arc::new(std::sync::Mutex::new(None)),
            crash_log,
            crash_notes: String::new(),
            show_crash_dialog,
            update_status,
            update_receiver: None,
            show_update_dialog: false,
            link_predecessor: None,
            link_successor: None,
            link_type_index: 0,
            link_lag_buffer: "0".to_string(),
            show_shortcuts_dialog: false,
            show_release_notes: false,
            last_update_check: None,
            update_checks_enabled: true,
            settings: settings_context,
            assistant_config: {
                let cfg = &global_settings.assistant;
                cadence_assistant::AssistantConfig {
                    enabled: cfg.enabled,
                    provider_name: cfg.provider_name.clone(),
                    api_key: None,
                    model: if cfg.model.is_empty() {
                        None
                    } else {
                        Some(cfg.model.clone())
                    },
                    base_url: if cfg.base_url.is_empty() {
                        None
                    } else {
                        Some(cfg.base_url.clone())
                    },
                    temperature: cfg.temperature,
                    max_tokens: cfg.max_tokens,
                }
            },
            assistant_request_buffer: String::new(),
            assistant_receiver: None,
            assistant_validation_errors: Vec::new(),
            assistant_request_in_progress: false,
            show_proposal_review: false,
            review_proposal: None,
            review_selections: Vec::new(),
            assistant_model_edit: global_settings.assistant.model.clone(),
            assistant_base_url_edit: global_settings.assistant.base_url.clone(),
            assistant_provider_edit: global_settings
                .assistant
                .provider_name
                .clone()
                .unwrap_or_default(),
            assistant_enabled_edit: global_settings.assistant.enabled,
            assistant_api_key_edit: String::new(), // never persist API key
            assistant_temperature_edit: global_settings.assistant.temperature.to_string(),
            assistant_max_tokens_edit: global_settings.assistant.max_tokens.to_string(),
            scroll_to_selection: false,
            audit_report: None,
            audit_status_applied: None,
            audit_status_buffer: String::new(),
            audit_version: 0,
            edit_version: 0,
            lookahead_start_buffer: today().to_string(),
            lookahead_weeks: 2,
            lookahead_snapshot_name_buffer: String::new(),
            selected_lookahead_snapshot: None,
            diary_date_buffer: today().to_string(),
            diary_content_buffer: String::new(),
            diary_activity_buffer: String::new(),
            diary_window_buffer: String::new(),
            production_activity_buffer: String::new(),
            production_date_buffer: today().to_string(),
            production_percent: 0,
            production_percent_buffer: "0".to_string(),
            reschedule_date_buffer: today().to_string(),
            reschedule_preview: None,
            owner_buffer: String::new(),
            location_buffer: String::new(),
            wbs_buffer: None,
            promised_buffer: false,
            delay_reason_buffer: String::new(),
            conflicts_cache: Arc::new(Vec::new()),
            conflicts_version: u64::MAX,
            histogram_cache: Arc::new(ResourceHistogram {
                entries: BTreeMap::new(),
            }),
            histogram_version: u64::MAX,
            lookahead_cache: None,
            lookahead_version: u64::MAX,
            lookahead_window: None,
            sorted_cache: Vec::new(),
            sorted_edit_version: u64::MAX,
            sorted_key: SortKey::Wbs,
            sorted_ascending: true,
            table_filter_buffer: String::new(),
            table_critical_only: false,
            table_rows: Vec::new(),
            table_rows_active: false,
            table_rows_edit_version: u64::MAX,
            table_rows_filter: String::new(),
            table_rows_critical_only: false,
            table_rows_source_len: usize::MAX,
            // F-05: WBS default order - the mirror must start at the same
            // key as `sort_key` or the first `refresh_sorted` rebuild looks
            // like a no-op and the cache stays empty.
            table_rows_sorted_key: SortKey::Wbs,
            table_rows_sorted_ascending: true,
            show_split_gantt: true,
            // F-01c: Sane defaults - five planner columns (Activity, Dur, Start, Finish, Float)
            visible_columns: [
                SortKey::Name,
                SortKey::Duration,
                SortKey::Start,
                SortKey::Finish,
                SortKey::Float,
            ]
            .into_iter()
            .collect(),
            collapsed_wbs: HashSet::new(),
            pending_delete_activity_id: None,
            show_import_dialog: false,
            pending_import_loss: None,
            show_export_dialog: false,
            command_palette: CommandPaletteState::default(),
            toasts: Vec::new(),
            next_toast_id: 1,
            show_driving_chain,
            inspector_expanded,
            inspector_width,
            inspector_auto_collapsed: false,
            empty_project_name_buffer: String::new(),
            schedule_error_toast_id: None,
        }
    }

    /// Start a background update check unless one is already running.
    /// Enable or disable the periodic auto-update check.
    ///
    /// The headless test harnesses turn it off: `cargo test` must never touch
    /// the network.
    pub fn set_update_checks_enabled(&mut self, enabled: bool) {
        self.update_checks_enabled = enabled;
    }

    /// Install an assistant configuration without the settings file.
    ///
    /// Used by headless tests and a future CLI flag to drive the assistant
    /// view into a configured state without touching disk. The edit buffers
    /// mirror the incoming config: the Assistant view syncs buffers → config
    /// every frame before checking `is_configured()` (RP-5), so seeding only
    /// the config would be clobbered on the first frame and the configured
    /// state would never render.
    pub fn set_assistant_config(&mut self, config: cadence_assistant::AssistantConfig) {
        self.assistant_provider_edit = config.provider_name.clone().unwrap_or_default();
        self.assistant_model_edit = config.model.clone().unwrap_or_default();
        self.assistant_base_url_edit = config.base_url.clone().unwrap_or_default();
        self.assistant_enabled_edit = config.enabled;
        self.assistant_api_key_edit = config
            .api_key
            .as_ref()
            .map(|key| key.as_str().to_owned())
            .unwrap_or_default();
        self.assistant_temperature_edit = config.temperature.to_string();
        self.assistant_max_tokens_edit = config.max_tokens.to_string();
        self.assistant_config = config;
    }

    /// Allows the kittest harness to render the review surface without
    /// any network call — opens the review state directly with the given
    /// proposal (bypassing parse/validate), for tests that seed a known
    /// proposal and assert the panel.
    pub fn set_assistant_proposal(&mut self, proposal: cadence_assistant::Proposal) {
        self.review_proposal = Some(proposal);
        self.show_proposal_review = true;
    }

    /// Start a proposal request in the background.
    fn request_proposal(&mut self) {
        if self.assistant_request_in_progress {
            return;
        }
        if self.assistant_request_buffer.trim().is_empty() {
            self.set_status("Please enter a request first.");
            return;
        }
        let provider = HttpProvider::from_config(&self.assistant_config);
        if let Err(e) = &provider {
            self.set_status(format!("Configuration error: {e}"));
            return;
        }
        let provider = provider.unwrap();
        let prompt = self.assistant_request_buffer.clone();

        self.assistant_request_in_progress = true;
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = provider.complete(&prompt);
            let _ = sender.send(result);
        });
        self.assistant_receiver = Some(receiver);
    }

    /// Show the proposal review panel.
    fn show_proposal_review_panel(&mut self, ui: &mut Ui) {
        // Take the proposal out to avoid borrowing issues with the closure
        let proposal = self.review_proposal.take();
        if let Some(proposal) = proposal {
            // Initialize selections if not already done
            if self.review_selections.len() != proposal.changes.len() {
                self.review_selections = vec![true; proposal.changes.len()];
            }

            let mut apply = false;
            let mut reject = false;

            ui.group(|ui| {
                ui.heading("Proposal Review");
                ui.add_space(4.0);
                ui.label(&proposal.prose);
                ui.separator();

                for (idx, change) in proposal.changes.iter().enumerate() {
                    // Ensure selections vector is large enough
                    if idx >= self.review_selections.len() {
                        self.review_selections.resize(proposal.changes.len(), true);
                    }

                    ui.group(|ui| {
                        ui.horizontal(|ui| {
                            // Checkbox for selecting this change
                            let mut selected = self.review_selections[idx];
                            let checkbox_label = Self::describe_change(change);
                            ui.checkbox(&mut selected, &checkbox_label);
                            self.review_selections[idx] = selected;
                            ui.strong(format!("{}.", idx + 1));
                            ui.label(Self::describe_change(change));
                        });
                        ui.add_space(4.0);
                        ui.label(change.rationale().to_string());
                        ui.add_space(4.0);
                        // Show before/after values
                        self.render_change_diff(ui, change);
                    });
                    ui.add_space(8.0);
                }

                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Apply Selected").clicked() {
                        apply = true;
                    }
                    if ui.button("Select All").clicked() {
                        for s in &mut self.review_selections {
                            *s = true;
                        }
                    }
                    if ui.button("Deselect All").clicked() {
                        for s in &mut self.review_selections {
                            *s = false;
                        }
                    }
                    if ui.button("Reject").clicked() {
                        reject = true;
                    }
                });
            });

            // Handle actions after the UI closure to avoid borrowing issues
            if apply {
                self.review_proposal = Some(proposal);
                self.apply_reviewed_proposal();
            } else if reject {
                self.show_proposal_review = false;
                self.review_selections.clear();
                // proposal is dropped here
            } else {
                // Put the proposal back if neither action taken
                self.review_proposal = Some(proposal);
            }
        }
    }

    /// Render the before/after diff for a proposed change.
    fn render_change_diff(&mut self, ui: &mut Ui, change: &ProposedChange) {
        use egui::RichText;
        let palette = design::palette(self.variant);

        match change {
            ProposedChange::CreateActivity {
                name,
                duration_days,
                ..
            } => {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Create:").weak());
                    ui.label(
                        RichText::new(format!("{} ({} days)", name, duration_days))
                            .color(palette.ok),
                    );
                });
            }
            ProposedChange::CreateRelationship {
                predecessor,
                successor,
                ..
            } => {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Link:").weak());
                    ui.label(
                        RichText::new(format!("{} -> {}", predecessor, successor))
                            .color(palette.warn),
                    );
                });
            }
            ProposedChange::SetActivityDuration {
                activity,
                duration_days,
                ..
            } => {
                // Get current duration for before/after
                let current = self
                    .project
                    .activity(*activity)
                    .map(|a| a.original_duration)
                    .unwrap_or(0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Duration:").weak());
                    ui.label(
                        RichText::new(format!(
                            "{}: {} -> {} days",
                            activity, current, duration_days
                        ))
                        .color(palette.normal),
                    );
                });
            }
            ProposedChange::SetActivityProgress {
                activity, percent, ..
            } => {
                // Get current progress for before/after
                let current = self
                    .project
                    .activity(*activity)
                    .map(|a| a.percent_complete.unwrap_or(0))
                    .unwrap_or(0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Progress:").weak());
                    ui.label(
                        RichText::new(format!("{}: {}% -> {}%", activity, current, percent))
                            .color(palette.normal),
                    );
                });
            }
        }
    }

    /// Move the table editing cell to the next/previous editable cell in the same column.
    fn move_table_edit_cell(&mut self, current_index: usize, direction: i32) {
        // Find the next/previous row with the same column that can be edited
        let target_column = self.table_editing_cell.as_ref().map(|(_, col)| *col);
        if let Some(column) = target_column {
            let mut next_index = current_index as i32 + direction;
            let rows = &self.sorted_cache;
            while next_index >= 0 && (next_index as usize) < rows.len() {
                let idx = next_index as usize;
                if idx != current_index {
                    self.table_editing_cell = Some((idx, column));
                    // Set the buffer to the current value
                    let activity = &rows[idx];
                    self.table_edit_buffer = match column {
                        SortKey::Name => activity.name.clone(),
                        SortKey::Duration => activity.original_duration.to_string(),
                        SortKey::Start => activity
                            .actual_start
                            .map(|d| d.to_string())
                            .unwrap_or_default(),
                        SortKey::Finish => activity
                            .actual_finish
                            .map(|d| d.to_string())
                            .unwrap_or_default(),
                        SortKey::Progress => activity
                            .percent_complete
                            .map(|p| (p / 100).to_string())
                            .unwrap_or_else(|| "0".to_string()),
                        _ => String::new(),
                    };
                    self.table_edit_validation = None;
                    break;
                }
                next_index += direction;
            }
        }
    }

    /// Commit an inline edit, handling validation and navigation.
    /// Returns true if the edit was committed (cell should exit edit mode).
    /// The `validate` closure should return `Ok(pending_value)` on success,
    /// or `Err(validation_message)` on failure.
    fn commit_inline_edit<F, T>(&mut self, ui: &mut Ui, index: usize, validate: F) -> bool
    where
        F: FnOnce(&str) -> Result<T, String>,
    {
        let response = ui.add(egui::Label::new("")); // dummy response for lost_focus check
        let enter_pressed = response.lost_focus() || ui.input(|i| i.key_pressed(egui::Key::Enter));
        let tab_pressed = ui.input(|i| i.key_pressed(egui::Key::Tab));
        let shift_tab_pressed = ui.input(|i| i.modifiers.shift && i.key_pressed(egui::Key::Tab));

        if enter_pressed || tab_pressed || shift_tab_pressed {
            match validate(self.table_edit_buffer.trim()) {
                Ok(_) => {
                    self.table_editing_cell = None;
                    self.table_edit_validation = None;
                    if tab_pressed || shift_tab_pressed {
                        let direction = if shift_tab_pressed { -1 } else { 1 };
                        self.move_table_edit_cell(index, direction);
                    }
                    true
                }
                Err(msg) => {
                    self.table_edit_validation = Some(msg);
                    false
                }
            }
        } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            // Escape cancels without committing: returning false lets the
            // per-column caller restore the buffer to the original value.
            self.table_editing_cell = None;
            self.table_edit_validation = None;
            false
        } else {
            false
        }
    }

    /// Describe a proposed change for display in the review panel.
    fn describe_change(change: &ProposedChange) -> String {
        match change {
            ProposedChange::CreateActivity {
                name,
                duration_days,
                ..
            } => {
                format!("Create activity '{}' ({} days)", name, duration_days)
            }
            ProposedChange::CreateRelationship {
                predecessor,
                successor,
                ..
            } => {
                format!("Link {} -> {}", predecessor, successor)
            }
            ProposedChange::SetActivityDuration {
                activity,
                duration_days,
                ..
            } => {
                format!(
                    "Set activity {} duration to {} days",
                    activity, duration_days
                )
            }
            ProposedChange::SetActivityProgress {
                activity, percent, ..
            } => {
                format!("Set activity {} progress to {}%", activity, percent)
            }
        }
    }

    /// Apply the reviewed proposal by converting to commands (only selected changes).
    fn apply_reviewed_proposal(&mut self) {
        if let Some(proposal) = self.review_proposal.take() {
            // Filter changes by selection
            let selected_changes: Vec<ProposedChange> = proposal
                .changes
                .into_iter()
                .zip(self.review_selections.iter())
                .filter_map(|(change, &selected)| if selected { Some(change) } else { None })
                .collect();

            if selected_changes.is_empty() {
                self.set_status("No changes selected for application.");
                self.show_proposal_review = false;
                self.review_selections.clear();
                return;
            }

            let filtered_proposal = cadence_assistant::Proposal {
                prose: proposal.prose,
                changes: selected_changes,
            };

            match map_proposal_to_commands(&self.project, &filtered_proposal) {
                Ok(commands) => {
                    let mut success = true;
                    for cmd in commands {
                        if self.stack.execute(&mut self.project, cmd).is_err() {
                            success = false;
                            break;
                        }
                    }
                    if success {
                        self.recompute();
                        self.set_status("Selected changes applied successfully.");
                    } else {
                        self.set_status("Failed to apply selected changes.");
                    }
                }
                Err(e) => {
                    self.set_status(format!("Failed to map proposal to commands: {e}"));
                }
            }
            self.show_proposal_review = false;
            self.review_selections.clear();
        }
    }

    fn start_update_check(&mut self) {
        if self.update_receiver.is_some() {
            return;
        }
        self.update_status = update_check::UpdateStatus::Checking;
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let status = update_check::check_for_update();
            let _ = sender.send(status);
        });
        self.update_receiver = Some(receiver);
    }

    /// Record a status message, stamping when it was first shown so info and
    /// success messages can be auto-cleared after the TTL.
    fn set_status(&mut self, text: impl Into<String>) {
        self.status_message = Some(text.into());
        self.status_shown_at = Some(Instant::now());
    }

    /// Clear an info/success status message once its TTL has elapsed. Errors
    /// and warnings persist until dismissed or replaced.
    fn maybe_clear_status(&mut self, now: Instant) {
        let should_clear = self.status_message.as_ref().is_some_and(|message| {
            let severity = StatusSeverity::from_message(message);
            self.status_shown_at
                .is_some_and(|shown_at| should_auto_clear_status(severity, shown_at, now))
        });
        if should_clear {
            self.status_message = None;
            self.status_shown_at = None;
        }
    }

    /// Queue a toast (GUI-006). The newest toast always shows; when the stack
    /// is full the oldest retires first, so a burst of actions never buries
    /// the message the user just caused. Returns the toast's id so a caller
    /// can dismiss it later if it holds a handle to the underlying action.
    fn set_toast(&mut self, spec: design_tokens::Toast) -> String {
        let id = spec.id.clone();
        let expires_at = spec
            .timeout
            .filter(|timeout| !timeout.is_zero())
            .map(|timeout| Instant::now() + timeout);
        self.toasts.push(ActiveToast { spec, expires_at });
        // Retire from the oldest end while over the cap so the newest toast
        // is always visible.
        while self.toasts.len() > MAX_TOASTS {
            self.toasts.remove(0);
        }
        id
    }

    /// Queue a toast from its parts, giving it a fresh unique id.
    fn push_toast(
        &mut self,
        kind: design_tokens::ToastType,
        title: impl Into<String>,
        message: impl Into<String>,
        timeout: Option<Duration>,
    ) -> String {
        self.next_toast_id = self.next_toast_id.wrapping_add(1);
        let spec = design_tokens::Toast {
            id: format!("toast-{}", self.next_toast_id),
            r#type: kind,
            title: title.into(),
            message: message.into(),
            timeout,
            show_undo: false,
            undo_action: None,
        };
        self.set_toast(spec)
    }

    /// Queue an undo-offer toast for a reversible action: it persists for the
    /// undo window and offers the undo button, so a destructive edit is never
    /// a one-way door.
    fn push_undo_toast(&mut self, title: impl Into<String>, message: impl Into<String>) -> String {
        self.next_toast_id = self.next_toast_id.wrapping_add(1);
        let spec = design_tokens::Toast {
            id: format!("toast-{}", self.next_toast_id),
            r#type: design_tokens::ToastType::Undo,
            title: title.into(),
            message: message.into(),
            timeout: Some(Duration::from_millis(design_tokens::TOAST_UNDO_MS)),
            show_undo: true,
            undo_action: Some("Undo".to_string()),
        };
        self.set_toast(spec)
    }

    /// Drop every toast whose timeout has elapsed, and clear the undo offer on
    /// any that outlived its window. Persistent toasts (no timeout) stay until
    /// dismissed. Pure with respect to rendering: it only mutates the stack.
    fn maybe_clear_toasts(&mut self, now: Instant) {
        self.toasts
            .retain(|toast| toast.expires_at.is_none_or(|expires_at| now < expires_at));
    }

    /// Dismiss one toast by id; a newer toast is never caught by an older id.
    fn dismiss_toast(&mut self, id: &str) {
        self.toasts.retain(|toast| toast.spec.id != id);
    }

    fn recompute(&mut self) {
        self.edit_version = self.edit_version.wrapping_add(1);
        self.schedule = schedule(&self.project).map_err(|error| error.to_string());
        self.dirty = true;
        // Refresh the baseline flag and earned-value metrics the status bar
        // shows, so they follow edits and undo/redo without recomputing per
        // frame.
        self.baseline_active = self.project.baselines.last().is_some();
        // Drop multi-selection rows whose activities no longer exist, so the
        // range selection can never hold a dangling id (S2-5).
        self.multi_selected
            .retain(|id| self.project.activity(*id).is_some());
        self.evm_metrics = self
            .project
            .baselines
            .last()
            .map(|baseline| evm_metrics(&self.project, Some(baseline), today()));
        // Cache the critical-activity count so the status bar does not rescan
        // every frame.
        // A recovered schedule retires any schedule-error toast first, so the
        // borrow of `self.schedule` below never overlaps the mutation.
        let recovered_toast_id = if self.schedule.is_ok() {
            self.schedule_error_toast_id.take()
        } else {
            None
        };
        if let Some(id) = recovered_toast_id {
            self.dismiss_toast(&id);
        }
        let schedule = match self.schedule.as_ref() {
            Ok(schedule) => schedule,
            Err(error) => {
                self.critical_count = 0;
                // An unschedulable programme has no conflicts, no usage and no
                // lookahead; clear the caches so the views reflect that.
                self.conflicts_cache = Arc::new(Vec::new());
                self.histogram_cache = Arc::new(ResourceHistogram {
                    entries: BTreeMap::new(),
                });
                self.conflicts_version = self.edit_version;
                self.histogram_version = self.edit_version;
                // Push a persistent error toast for the schedule failure if we
                // don't already have one for this error message (GUI-006/008).
                if self.schedule_error_toast_id.is_none() {
                    let id = self.push_toast(
                        design_tokens::ToastType::Error,
                        "Schedule error",
                        format!("The schedule cannot be computed: {error}"),
                        None, // no auto-dismiss
                    );
                    self.schedule_error_toast_id = Some(id);
                }
                return;
            }
        };
        self.critical_count = self
            .project
            .activities
            .iter()
            .filter(|activity| {
                schedule
                    .activity(activity.id)
                    .is_some_and(|result| result.critical)
            })
            .count();
        // Cache the resource conflicts and the day histogram once per edit, so
        // the Resources view does not rescan the assignments every frame
        // (S2-11). Shared behind an `Arc`; the views clone the handle.
        self.conflicts_cache = Arc::new(resource_conflicts(&self.project, schedule));
        self.histogram_cache = Arc::new(resource_histogram(&self.project, schedule));
        self.conflicts_version = self.edit_version;
        self.histogram_version = self.edit_version;
    }

    /// Reload the inspector buffers for the selected activity after an undo or
    /// redo, so the fields never show a value that is no longer in the model.
    fn refresh_selection(&mut self) {
        match self.selected {
            Some(id) if self.project.activity(id).is_some() => self.select(id),
            _ => self.selected = None,
        }
    }

    /// Run the programme audit with the applied status date.
    ///
    /// The audit is pure and cheap, but it is not free on a 10,000-activity
    /// programme, so it runs when the Audit view is shown or its data changed
    /// (tracked by the edit version), never per frame.
    fn run_audit(&mut self) {
        let Some(schedule) = self.schedule.clone().ok() else {
            self.audit_report = None;
            self.audit_version = self.edit_version;
            return;
        };
        let config = AuditConfig {
            status_date: self.audit_status_applied,
            ..AuditConfig::default()
        };
        let report = audit(
            &self.project,
            &schedule,
            self.project.baselines.last(),
            &config,
        );
        self.audit_report = Some(report);
        self.audit_version = self.edit_version;
    }

    fn select(&mut self, id: ActivityId) {
        self.selected = Some(id);
        if let Some(activity) = self.project.activity(id) {
            self.name_buffer = activity.name.clone();
            self.duration_buffer = activity.original_duration.to_string();
            let (kind, date) = match activity.constraint {
                Constraint::AsSoonAsPossible => (0, None),
                Constraint::AsLateAsPossible => (1, None),
                Constraint::StartNoEarlierThan(date) => (2, Some(date)),
                Constraint::StartNoLaterThan(date) => (3, Some(date)),
                Constraint::FinishNoEarlierThan(date) => (4, Some(date)),
                Constraint::FinishNoLaterThan(date) => (5, Some(date)),
                Constraint::MustStartOn(date) => (6, Some(date)),
                Constraint::MustFinishOn(date) => (7, Some(date)),
                _ => (0, None),
            };
            self.constraint_kind = kind;
            self.constraint_date_buffer = date.map(|d| d.to_string()).unwrap_or_default();
            self.progress_buffer = activity
                .percent_complete
                .map(|percent| (percent as f64 / 100.0).to_string())
                .unwrap_or_default();
            self.actual_cost_buffer = activity.actual_cost.map(format_money).unwrap_or_default();
            self.actual_start_buffer = activity
                .actual_start
                .map(|date| date.to_string())
                .unwrap_or_default();
            self.actual_finish_buffer = activity
                .actual_finish
                .map(|date| date.to_string())
                .unwrap_or_default();
            self.budget_buffer = activity
                .budget_at_completion
                .map(format_money)
                .unwrap_or_default();
        }
        self.link_predecessor = Some(id);
        if self.link_successor == Some(id) {
            self.link_successor = None;
        }
        if let Some(activity) = self.project.activity(id) {
            self.owner_buffer = activity.owner.clone().unwrap_or_default();
            self.location_buffer = activity.location.clone().unwrap_or_default();
            self.wbs_buffer = activity.wbs;
            self.promised_buffer = activity.promised;
            self.delay_reason_buffer = activity.delay_reason.clone().unwrap_or_default();
        }
    }

    /// Apply the field-planning buffers through the command layer.
    ///
    /// The owner, the location and the promise/delay-reason are separate
    /// commands so each undoes on its own; moving a promised activity later
    /// still asks for the reason in the delay-reason field, which the
    /// promise command records.
    fn apply_field_planning(&mut self, id: ActivityId) {
        let Some(activity) = self.project.activity(id).cloned() else {
            return;
        };
        let owner_text = self.owner_buffer.trim();
        let owner = if owner_text.is_empty() {
            None
        } else {
            Some(owner_text.to_string())
        };
        let reason = self.delay_reason_buffer.trim();
        let delay_reason = if reason.is_empty() {
            None
        } else {
            Some(reason.to_string())
        };

        // Only push history for the fields that actually changed, and report a
        // rejected command instead of dropping it silently.
        if owner != activity.owner {
            if let Err(error) = self
                .stack
                .execute(&mut self.project, Box::new(SetActivityOwner { id, owner }))
            {
                self.set_status(error);
                return;
            }
        }
        let location = if self.location_buffer.trim().is_empty() {
            None
        } else {
            Some(self.location_buffer.trim().to_string())
        };
        if location != activity.location {
            if let Err(error) = self.stack.execute(
                &mut self.project,
                Box::new(SetActivityLocation { id, location }),
            ) {
                self.set_status(error);
                return;
            }
        }
        if self.promised_buffer != activity.promised || delay_reason != activity.delay_reason {
            if let Err(error) = self.stack.execute(
                &mut self.project,
                Box::new(SetActivityPromise {
                    id,
                    promised: self.promised_buffer,
                    delay_reason,
                }),
            ) {
                self.set_status(error);
                return;
            }
        }
        self.recompute();
    }

    /// Add the rows between the anchor and `end` (inclusive) to the
    /// multi-selection, then move the anchor to `end` (S2-5).
    fn select_range(&mut self, end: ActivityId) {
        let ids: Vec<ActivityId> = self.table_rows().iter().map(|row| row.id).collect();
        let Some(anchor) = self.selected else {
            self.select(end);
            return;
        };
        let Some(from) = ids.iter().position(|id| *id == anchor) else {
            self.select(end);
            return;
        };
        let Some(to) = ids.iter().position(|id| *id == end) else {
            self.select(end);
            return;
        };
        let (low, high) = if from <= to { (from, to) } else { (to, from) };
        for id in &ids[low..=high] {
            self.multi_selected.insert(*id);
        }
        self.select(end);
    }

    /// Add a row to the multi-selection, or remove it if it is already there.
    fn toggle_multi_select(&mut self, id: ActivityId) {
        if self.multi_selected.contains(&id) {
            self.multi_selected.remove(&id);
        } else {
            self.multi_selected.insert(id);
        }
    }

    /// Delete the multi-selection as one undoable step.
    #[allow(dead_code)]
    fn delete_selection(&mut self) {
        let ids: Vec<ActivityId> = self.multi_selected.iter().copied().collect();
        self.delete_activities(ids);
    }

    /// Delete exactly `ids` in one undo step. The confirm dialog calls this
    /// with the ids frozen when the dialog was raised, so clicks that land on
    /// the table behind the modal cannot change what "Delete" removes.
    fn delete_activities(&mut self, ids: Vec<ActivityId>) {
        if ids.is_empty() {
            return;
        }
        let command = cadence_commands::DeleteActivities { ids };
        if self
            .stack
            .execute(&mut self.project, Box::new(command))
            .is_ok()
        {
            self.recompute();
            if self
                .selected
                .is_some_and(|id| self.project.activity(id).is_none())
            {
                self.selected = None;
            }
            self.multi_selected.clear();
            self.refresh_selection();
            self.set_status("Selected activities deleted.");
            // Destructive, but reversible: offer the undo for the window
            // rather than making deletion a one-way door (GUI-006).
            self.push_undo_toast("Activities deleted", "Undo restores them in one step.");
        }
    }

    /// Change an existing relationship's type, issuing the undoable command
    /// and recomputing the schedule (S2-8).
    fn set_relationship_type(
        &mut self,
        id: cadence_core::model::RelationshipId,
        link_type: LinkType,
    ) {
        let _ = self.stack.execute(
            &mut self.project,
            Box::new(SetRelationshipType { id, link_type }),
        );
        self.recompute();
    }

    /// Add a dependency link from the inspector form.
    ///
    /// This is the pointer-free equivalent of dragging between two Gantt bars.
    fn add_link_from_form(&mut self) {
        let endpoints = link_endpoints(self.link_predecessor, self.link_successor);
        let (predecessor, successor) = match endpoints {
            Ok(pair) => pair,
            Err(message) => {
                self.set_status(message);
                return;
            }
        };
        let Ok(lag) = self.link_lag_buffer.trim().parse::<i64>() else {
            self.set_status("Lag must be a whole number of working days");
            return;
        };
        let link_type = link_type_from_index(self.link_type_index);
        let id = self.project.next_relationship_id();
        match self.stack.execute(
            &mut self.project,
            Box::new(CreateRelationship::new(
                id,
                predecessor,
                successor,
                link_type,
                lag,
            )),
        ) {
            Ok(()) => {
                self.recompute();
                match self.schedule.clone() {
                    Err(error) => {
                        let _ = self.stack.undo(&mut self.project);
                        self.recompute();
                        self.set_status(format!("Cannot add link: {error}"));
                    }
                    Ok(_) => {
                        self.selected_relationship = Some(id);
                        self.last_rel = None;
                        self.set_status(format!(
                            "Added {} link {} → {}",
                            link_type, predecessor, successor
                        ));
                    }
                }
            }
            Err(error) => {
                self.set_status(format!("Cannot add link: {error}"));
            }
        }
    }

    fn apply_edits(&mut self) {
        let Some(id) = self.selected else {
            return;
        };
        let Some(activity) = self.project.activity(id).cloned() else {
            return;
        };

        if self.name_buffer.trim().is_empty() {
            self.set_status("The activity name must not be empty.");
            return;
        }
        if self.name_buffer != activity.name {
            if let Err(error) = self.stack.execute(
                &mut self.project,
                Box::new(RenameActivity {
                    id,
                    name: self.name_buffer.clone(),
                }),
            ) {
                self.set_status(error);
                return;
            }
        }

        match self.duration_buffer.trim() {
            "" => {}
            text => match text.parse::<u32>() {
                Ok(duration) => {
                    if duration != activity.original_duration {
                        if let Err(error) = self.stack.execute(
                            &mut self.project,
                            Box::new(SetActivityDuration { id, duration }),
                        ) {
                            self.set_status(error);
                            return;
                        }
                    }
                }
                Err(_) => {
                    self.set_status("Duration must be a whole number of working days.");
                    return;
                }
            },
        }

        let constraint = match self.constraint_kind {
            0 => Constraint::AsSoonAsPossible,
            1 => Constraint::AsLateAsPossible,
            kind => {
                let Some(date) = parse_date(self.constraint_date_buffer.trim()) else {
                    self.set_status("A date constraint needs a date in YYYY-MM-DD format.");
                    return;
                };
                match kind {
                    2 => Constraint::StartNoEarlierThan(date),
                    3 => Constraint::StartNoLaterThan(date),
                    4 => Constraint::FinishNoEarlierThan(date),
                    5 => Constraint::FinishNoLaterThan(date),
                    6 => Constraint::MustStartOn(date),
                    _ => Constraint::MustFinishOn(date),
                }
            }
        };

        if constraint != activity.constraint {
            if let Err(error) = self.stack.execute(
                &mut self.project,
                Box::new(SetActivityConstraint { id, constraint }),
            ) {
                self.set_status(error);
                return;
            }
        }

        let percent = match parse_percent(self.progress_buffer.trim()) {
            Some(percent) => percent,
            None => {
                self.set_status("Progress must be a percentage between 0 and 100.");
                return;
            }
        };
        if percent != activity.percent_complete {
            if let Err(error) = self.stack.execute(
                &mut self.project,
                Box::new(SetActivityProgress {
                    id,
                    percent_complete: percent,
                }),
            ) {
                self.set_status(error);
                return;
            }
        }

        let budget = match parse_optional_money(self.budget_buffer.trim()) {
            Some(value) => value,
            None => {
                self.set_status("Budget must be a number.");
                return;
            }
        };
        if budget != activity.budget_at_completion {
            if let Err(error) = self.stack.execute(
                &mut self.project,
                Box::new(SetActivityBudget {
                    id,
                    budget_at_completion: budget,
                }),
            ) {
                self.set_status(error);
                return;
            }
        }

        let cost = match parse_optional_money(self.actual_cost_buffer.trim()) {
            Some(value) => value,
            None => {
                self.set_status("Actual cost must be a number.");
                return;
            }
        };
        if cost != activity.actual_cost {
            if let Err(error) = self.stack.execute(
                &mut self.project,
                Box::new(SetActivityActualCost {
                    id,
                    actual_cost: cost,
                }),
            ) {
                self.set_status(error);
                return;
            }
        }

        let actual_start = match parse_optional_date(self.actual_start_buffer.trim()) {
            Some(date) => date,
            None => {
                self.set_status("Actual start must be a date in YYYY-MM-DD format.");
                return;
            }
        };
        let actual_finish = match parse_optional_date(self.actual_finish_buffer.trim()) {
            Some(date) => date,
            None => {
                self.set_status("Actual finish must be a date in YYYY-MM-DD format.");
                return;
            }
        };
        if actual_start != activity.actual_start || actual_finish != activity.actual_finish {
            if let Err(error) = self.stack.execute(
                &mut self.project,
                Box::new(SetActivityActualDates {
                    id,
                    actual_start,
                    actual_finish,
                }),
            ) {
                self.set_status(error);
                return;
            }
        }

        self.recompute();
        self.select(id);
    }

    /// Load the resource editor buffers for the given resource.
    fn select_resource(&mut self, id: ResourceId) {
        self.selected_resource = Some(id);
        if let Some(resource) = self.project.resource(id) {
            self.resource_name_buffer = resource.name.clone();
            self.resource_capacity_buffer = resource.capacity.to_string();
            self.resource_cost_rate_buffer = format_money(resource.cost_per_unit);
            self.resource_kind_index = resource_kind_index(resource.kind);
            self.rate_period_buffers = resource
                .rate_periods
                .iter()
                .map(|period| {
                    (
                        period.effective_from.to_string(),
                        format_money(period.cost_per_unit),
                    )
                })
                .collect();
        }
    }

    /// Commit the rate-table draft through one undoable command. A row with
    /// an unparseable date or rate is reported and blocks the commit; an
    /// empty draft clears the table.
    fn apply_rate_periods(&mut self) {
        let Some(id) = self.selected_resource else {
            return;
        };
        let mut periods = Vec::new();
        for (date_text, rate_text) in &self.rate_period_buffers {
            let Some(effective_from) = parse_date(date_text.trim()) else {
                self.set_status(format!(
                    "Rate period date \"{date_text}\" must be YYYY-MM-DD"
                ));
                return;
            };
            let Some(cost_per_unit) = parse_money(rate_text.trim()) else {
                self.set_status(format!(
                    "Rate period amount \"{rate_text}\" must be a number"
                ));
                return;
            };
            periods.push(cadence_core::model::RatePeriod {
                effective_from,
                cost_per_unit,
            });
        }
        match self.stack.execute(
            &mut self.project,
            Box::new(SetResourceRatePeriods { id, periods }),
        ) {
            Ok(()) => {
                self.status_message = None;
                self.recompute();
                self.select_resource(id);
            }
            Err(error) => self.set_status(error),
        }
    }

    /// Apply the resource editor buffers through the command stack.
    fn apply_resource_edits(&mut self) {
        let Some(id) = self.selected_resource else {
            return;
        };
        let Some(resource) = self.project.resource(id).cloned() else {
            return;
        };

        let name = self.resource_name_buffer.trim().to_string();
        if !name.is_empty() && name != resource.name {
            if let Err(error) = self
                .stack
                .execute(&mut self.project, Box::new(RenameResource { id, name }))
            {
                self.set_status(error);
            }
        }

        if let Ok(capacity) = self.resource_capacity_buffer.trim().parse::<u32>() {
            if capacity != resource.capacity {
                if let Err(error) = self.stack.execute(
                    &mut self.project,
                    Box::new(SetResourceCapacity { id, capacity }),
                ) {
                    self.set_status(error);
                }
            }
        }

        // The rate is typed as a decimal amount, like every other money field.
        if let Some(cost_rate) = parse_money(self.resource_cost_rate_buffer.trim()) {
            if cost_rate != resource.cost_per_unit {
                if let Err(error) = self.stack.execute(
                    &mut self.project,
                    Box::new(SetResourceCostRate {
                        id,
                        cost_per_unit: cost_rate,
                    }),
                ) {
                    self.set_status(error);
                }
            }
        }

        let kind = resource_kind_from_index(self.resource_kind_index);
        if kind != resource.kind {
            if let Err(error) = self
                .stack
                .execute(&mut self.project, Box::new(SetResourceKind { id, kind }))
            {
                self.set_status(error);
            }
        }

        self.recompute();
        self.select_resource(id);
    }

    /// Add a new resource to the dictionary.
    fn create_resource(&mut self) {
        let name = self.resource_name_buffer.trim().to_string();
        if name.is_empty() {
            self.set_status("Resource name must not be empty");
            return;
        }
        let id = self.project.next_resource_id();
        let command = CreateResource {
            id,
            name,
            kind: resource_kind_from_index(self.resource_kind_index),
            capacity: self
                .resource_capacity_buffer
                .trim()
                .parse::<u32>()
                .unwrap_or(1)
                .max(1),
        };
        match self.stack.execute(&mut self.project, Box::new(command)) {
            Ok(()) => {
                self.status_message = None;
                // A non-zero rate typed alongside the new resource is applied
                // with a second command, so it stays undoable on its own.
                if let Some(rate) = parse_money(self.resource_cost_rate_buffer.trim()) {
                    if rate > 0 {
                        if let Err(error) = self.stack.execute(
                            &mut self.project,
                            Box::new(SetResourceCostRate {
                                id,
                                cost_per_unit: rate,
                            }),
                        ) {
                            self.set_status(error);
                        }
                    }
                }
                self.recompute();
                self.select_resource(id);
            }
            Err(error) => self.set_status(error),
        }
    }

    /// Create a new activity and select it (used by the toolbar button).
    fn create_activity(&mut self) {
        let id = self.project.next_activity_id();
        let command = cadence_commands::CreateActivity::new(id, "New activity", 1);
        if self
            .stack
            .execute(&mut self.project, Box::new(command))
            .is_ok()
        {
            self.recompute();
            self.select(id);
            self.scroll_to_selection = true;
            self.set_status("Activity created.");
        }
    }

    /// Duplicate the selected activity (used by Edit → Duplicate).
    /// This creates a copy of the selected activity with a new ID.
    /// Note: Full implementation would require a DuplicateActivity command.
    fn duplicate_selected_activity(&mut self) {
        if let Some(_id) = self.selected {
            self.set_status(
                "Duplicate activity: feature coming soon - use Ctrl+C to copy in Table view",
            );
        }
    }

    /// Delete the selected activity (with confirmation) (used by Edit → Delete).
    fn delete_selected_activity(&mut self) {
        if let Some(id) = self.selected {
            self.pending_delete_activity_id = Some(id);
            self.confirm_delete_activity = true;
        }
    }

    /// Break incoming links to a selected activity (used by Edit → Break link).
    fn break_incoming_links(&mut self, activity_id: ActivityId) {
        let relationships: Vec<RelationshipId> = self
            .project
            .relationships
            .iter()
            .filter_map(|r| {
                if r.successor == activity_id {
                    Some(r.id)
                } else {
                    None
                }
            })
            .collect();

        if relationships.is_empty() {
            self.set_status("No incoming links to break.");
            return;
        }

        // Delete each relationship individually
        for rel_id in relationships {
            let _ = self.stack.execute(
                &mut self.project,
                Box::new(cadence_commands::DeleteRelationship { id: rel_id }),
            );
        }
        self.recompute();
        self.set_status("Links broken.");
    }

    /// Start a new project dialog (used by File → New).
    fn new_project(&mut self) {
        // For now, just create a new empty project
        let project = Project::new("New project", today());
        self.project = project;
        self.project_path = None;
        self.stack = CommandStack::new();
        self.selected = None;
        self.dirty = false;
        self.set_status("New project created.");
    }

    /// Rename the current project (F-03 empty-state card). Direct field
    /// write: the project name is document metadata, not a scheduled
    /// change, and no RenameProject command exists in the command layer.
    /// Marks the document dirty so the change is surfaced to Save.
    fn rename_project(&mut self, name: String) {
        let trimmed = name.trim();
        if trimmed.is_empty() || trimmed == self.project.name {
            return;
        }
        self.project.name = trimmed.to_string();
        self.dirty = true;
    }

    /// Replace the workspace with the built-in demo programme (F-03
    /// empty-state card). Same reset shape as [`Self::new_project`].
    fn open_demo_project(&mut self) {
        let project = demo_project();
        self.project = project;
        self.project_path = None;
        self.stack = CommandStack::new();
        self.selected = None;
        self.dirty = false;
        self.recompute();
        self.set_status("Demo programme loaded.");
    }

    /// Load the calendar editor buffers for the given calendar.
    fn select_calendar(&mut self, id: CalendarId) {
        self.selected_calendar = Some(id);
        if let Some(named) = self.project.calendars.named(id) {
            self.calendar_name_buffer = named.name.clone();
            self.calendar_weekdays = named.calendar.working_weekdays();
            self.calendar_holidays_buffer = named
                .calendar
                .holidays()
                .iter()
                .map(|date| date.to_string())
                .collect::<Vec<_>>()
                .join(", ");
        }
    }

    /// Create a calendar from the editor buffers.
    fn create_calendar(&mut self) {
        let name = self.calendar_name_buffer.trim().to_string();
        if name.is_empty() {
            self.set_status("Calendar name must not be empty");
            return;
        }
        let Some(calendar) = self.build_calendar() else {
            return;
        };
        let id = self.project.calendars.next_id();
        let command = CreateCalendar::new(id, name, calendar);
        match self.stack.execute(&mut self.project, Box::new(command)) {
            Ok(()) => {
                self.status_message = None;
                self.select_calendar(id);
            }
            Err(error) => self.set_status(error),
        }
    }

    /// Apply the editor buffers to the selected calendar.
    fn apply_calendar_edits(&mut self) {
        let Some(id) = self.selected_calendar else {
            return;
        };
        let Some(named) = self.project.calendars.named(id).cloned() else {
            return;
        };

        let mut changed = false;
        let name = self.calendar_name_buffer.trim().to_string();
        if !name.is_empty() && name != named.name {
            if let Err(error) = self
                .stack
                .execute(&mut self.project, Box::new(RenameCalendar { id, name }))
            {
                self.set_status(error);
            } else {
                changed = true;
            }
        }

        let Some(calendar) = self.build_calendar() else {
            return;
        };
        if calendar != named.calendar {
            if let Err(error) = self.stack.execute(
                &mut self.project,
                Box::new(SetCalendarDefinition { id, calendar }),
            ) {
                self.set_status(error);
            } else {
                changed = true;
            }
        }

        if changed {
            // A working-day change moves every activity that uses the
            // calendar, so the schedule must be recomputed.
            self.recompute();
        }
        self.select_calendar(id);
    }

    /// Delete the selected calendar, refusing while an activity uses it.
    fn delete_selected_calendar(&mut self) {
        let Some(id) = self.selected_calendar else {
            return;
        };
        if self
            .project
            .activities
            .iter()
            .any(|activity| activity.calendar == Some(id))
        {
            self.set_status(format!(
                "{} activity(ies) use this calendar — clear their calendar first",
                self.project
                    .activities
                    .iter()
                    .filter(|activity| activity.calendar == Some(id))
                    .count()
            ));
            return;
        }
        match self
            .stack
            .execute(&mut self.project, Box::new(DeleteCalendar { id }))
        {
            Ok(()) => {
                self.selected_calendar = None;
                self.status_message = None;
            }
            Err(error) => self.set_status(error),
        }
    }

    /// Build a calendar from the editor buffers, reporting why it is invalid.
    fn build_calendar(&mut self) -> Option<Calendar> {
        if !self.calendar_weekdays.iter().any(|working| *working) {
            self.set_status("A calendar needs at least one working day");
            return None;
        }
        let mut calendar = Calendar::new(self.calendar_weekdays).ok()?;
        for entry in self.calendar_holidays_buffer.split(',') {
            let trimmed = entry.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Some(date) = parse_date(trimmed) else {
                self.set_status(format!("\"{trimmed}\" is not a valid date"));
                return None;
            };
            calendar = calendar.with_holiday(date);
        }
        Some(calendar)
    }

    /// Remove the selected resource from the dictionary.
    #[expect(dead_code)]
    fn delete_selected_resource(&mut self) {
        let Some(id) = self.selected_resource else {
            return;
        };
        match self
            .stack
            .execute(&mut self.project, Box::new(DeleteResource { id }))
        {
            Ok(()) => {
                self.selected_resource = None;
                self.status_message = None;
                self.recompute();
            }
            Err(error) => self.set_status(error),
        }
    }

    /// Assign the given resource to the selected activity, or remove it.
    fn toggle_assignment(&mut self, resource_id: ResourceId) {
        let Some(activity_id) = self.selected else {
            self.set_status("Select an activity first");
            return;
        };
        let assigned = self
            .project
            .activity(activity_id)
            .map(|activity| activity.resources.contains(&resource_id))
            .unwrap_or(false);

        let outcome = if assigned {
            self.stack.execute(
                &mut self.project,
                Box::new(RemoveResourceFromActivity {
                    activity_id,
                    resource_id,
                }),
            )
        } else {
            self.stack.execute(
                &mut self.project,
                Box::new(AddResourceToActivity {
                    activity_id,
                    resource_id,
                }),
            )
        };

        match outcome {
            Ok(()) => {
                self.status_message = None;
                self.recompute();
            }
            Err(error) => self.set_status(error),
        }
    }

    /// Compute the leveled schedule and report what it would change.
    fn preview_leveling(&mut self) {
        let Some(schedule) = self.schedule.clone().ok() else {
            self.leveling_report = Some("The project cannot be scheduled".to_string());
            return;
        };
        match level_resources(&self.project, &schedule) {
            Ok(result) => {
                let delayed: Vec<&cadence_core::engine::LeveledActivity> = result
                    .activities
                    .iter()
                    .filter(|activity| activity.delay > 0)
                    .collect();
                if !result.conflicts.is_empty() {
                    self.leveling_report = Some(format!(
                        "{} over-allocated days remain after leveling",
                        result.conflicts.len()
                    ));
                } else if delayed.is_empty() {
                    self.leveling_report =
                        Some("The schedule is already free of over-allocation".to_string());
                } else {
                    self.leveling_report = Some(format!(
                        "Leveling delays {} activities, for example {}",
                        delayed.len(),
                        describe_delay(delayed[0])
                    ));
                }
            }
            Err(error) => self.leveling_report = Some(format!("Leveling failed: {error}")),
        }
    }

    /// Apply the leveled dates as start-no-earlier-than constraints.
    fn apply_leveling(&mut self) {
        let Some(schedule) = self.schedule.clone().ok() else {
            self.set_status("The project cannot be scheduled");
            return;
        };
        let Ok(result) = level_resources(&self.project, &schedule) else {
            self.set_status("The project cannot be leveled");
            return;
        };

        // Atomic leveling (S2-15): a single SetConstraints command applies
        // every delayed activity's new constraint all-or-nothing, so undo
        // reverts the whole batch in one step.
        let values: Vec<(ActivityId, Constraint)> = result
            .activities
            .iter()
            .filter(|activity| activity.delay > 0)
            .map(|activity| (activity.id, Constraint::StartNoEarlierThan(activity.start)))
            .collect();
        let applied = values.len();
        match self.stack.execute(
            &mut self.project,
            Box::new(cadence_commands::SetConstraints { values }),
        ) {
            Ok(()) => {
                self.recompute();
                self.leveling_report = Some(format!("Applied leveling to {applied} activities"));
            }
            Err(error) => self.set_status(error),
        }
    }

    /// Capture the current schedule as a new baseline.
    fn capture_baseline_now(&mut self) {
        let typed = self.baseline_name_buffer.trim().to_string();
        let name = if typed.is_empty() {
            format!("Baseline {}", self.project.baselines.len() + 1)
        } else {
            typed
        };
        let command = CaptureBaseline {
            name,
            created_at: today(),
        };
        match self.stack.execute(&mut self.project, Box::new(command)) {
            Ok(()) => {
                self.status_message = None;
                self.recompute();
                self.selected_baseline = self.project.baselines.last().map(|baseline| baseline.id);
                self.baseline_name_buffer.clear();
            }
            Err(error) => self.set_status(error),
        }
    }

    /// Print the project report to a PDF chosen with a native save dialog.
    ///
    /// Cancelling the dialog changes nothing.
    fn print_report_dialog(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("PDF document", &["pdf"])
            .set_file_name(format!("{}.pdf", file_stem(&self.project.name)))
            .save_file()
        else {
            return;
        };
        let pdf = cadence_core::report::project_report_pdf(&self.project, today());
        match std::fs::write(&path, pdf) {
            Ok(()) => {
                self.set_status(format!("Report printed to {}", path.display()));
            }
            Err(error) => {
                self.set_status(format!("Cannot write {}: {error}", path.display()));
            }
        }
    }

    /// Write the Markdown report next to the working directory.
    ///
    /// The report itself needs no dialog; "Print report…" is the one that
    /// opens one, for choosing where a PDF goes.
    /// Save the project to its known path, or prompt for one.
    fn save_or_prompt(&mut self) {
        match self.project_path.clone() {
            Some(path) => self.save_to(path),
            None => self.save_as_dialog(),
        }
    }

    /// Write the project to `path` and remember it as the current file.
    fn save_to(&mut self, path: PathBuf) {
        match cadence_persistence::save_project(&self.project, &path) {
            Ok(()) => {
                self.set_status(format!("Saved to {}", path.display()));
                self.project_path = Some(path);
                self.dirty = false;
            }
            Err(error) => {
                self.set_status(format!("Cannot save: {error}"));
            }
        }
    }

    /// Prompt for a path and save there.
    fn save_as_dialog(&mut self) {
        let file_name = self
            .project_path
            .as_ref()
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| format!("{}.cadence", file_stem(&self.project.name)));
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Cadence project", &["cadence"])
            .set_file_name(file_name)
            .save_file()
        {
            self.save_to(path.clone());
            self.add_to_recent_files(path);
        }
    }

    /// Open the Print Gantt dialog (chooses PDF output path and triggers screenshot).
    fn print_gantt_dialog(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("PDF document", &["pdf"])
            .set_file_name(format!("{}-gantt.pdf", file_stem(&self.project.name)))
            .save_file()
        {
            self.gantt_print_path = Some(path);
            // The screenshot will be captured on the next frame
            // We need to request a repaint to trigger the screenshot capture
            // This is handled in the render loop when gantt_print_path is Some
        }
    }

    /// Prompt for a project file and open it.
    fn open_project_dialog(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Cadence project", &["cadence"])
            .pick_file()
        {
            self.open_from(path);
        }
    }

    /// Load a project from `path`, replacing the current one.
    ///
    /// If the current project has unsaved changes, the open is deferred until
    /// the user resolves them through the Save / Discard / Cancel dialog, so
    /// opening a file can never silently discard edits.
    fn open_from(&mut self, path: PathBuf) {
        if self.dirty && self.pending_file_action.is_none() {
            self.pending_file_action = Some(PendingFileAction::Open(path));
            return;
        }
        self.load_from_path(path);
    }

    /// Replace the current project with the one stored at `path`.
    fn load_from_path(&mut self, path: PathBuf) {
        match cadence_persistence::load_project(&path) {
            Ok(project) => {
                self.project = project;
                self.project_path = Some(path.clone());
                self.add_to_recent_files(path.clone());
                self.stack = CommandStack::new();
                self.selected = None;
                self.selected_relationship = None;
                self.selected_resource = None;
                self.selected_baseline = None;
                self.selected_lookahead_snapshot = None;
                // Activity ids restart at 1 per project, so selection and any
                // transient edit state from the previous project must not
                // survive the switch (a stale multi-selection would otherwise
                // pre-arm "Delete N selected" for rows the user never picked).
                self.multi_selected.clear();
                self.confirm_delete_selection = false;
                self.confirm_delete_ids.clear();
                self.confirm_delete_activity = false;
                self.confirm_delete_relationship = false;
                self.editing_note = None;
                self.diary_edit_buffer.clear();
                self.lag_buffer.clear();
                self.link_predecessor = None;
                self.link_successor = None;
                self.leveling_report = None;
                self.reschedule_preview = None;
                self.pending_file_action = None;
                self.recompute();
                self.dirty = false;
                self.set_status(format!("Opened {}", path.display()));
            }
            Err(error) => {
                self.set_status(format!("Cannot open: {error}"));
            }
        }
    }

    /// Run the file action that was waiting on the unsaved-changes dialog.
    fn run_pending_file_action(&mut self, ctx: &egui::Context) {
        match self.pending_file_action.take() {
            Some(PendingFileAction::Close) => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Some(PendingFileAction::Open(path)) => self.load_from_path(path),
            None => {}
        }
    }

    /// Add a file to the recent files list, keeping only the 10 most recent.
    fn add_to_recent_files(&mut self, path: PathBuf) {
        // Remove if already present
        self.recent_files.retain(|p| p != &path);
        // Insert at front
        self.recent_files.insert(0, path);
        // Keep only 10 most recent
        if self.recent_files.len() > 10 {
            self.recent_files.truncate(10);
        }
    }

    fn save_report(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Markdown document", &["md"])
            .set_file_name(format!("{}.report.md", file_stem(&self.project.name)))
            .save_file()
        else {
            return;
        };
        let report = cadence_core::report::project_report(&self.project, today());
        match std::fs::write(&path, report) {
            Ok(()) => self.set_status(format!("Report written to {}", path.display())),
            Err(error) => self.set_status(format!("Cannot write {}: {error}", path.display())),
        }
    }

    /// Import a project from a file (JSON, MSPDI, MPX, CSV).
    fn import_from_path(&mut self, path: std::path::PathBuf) {
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) => {
                self.set_status(format!("Cannot read {}: {e}", path.display()));
                return;
            }
        };

        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        let project = match ext {
            "json" => cadence_interchange::json::import(&text),
            "xml" | "mspdi" => cadence_interchange::mspdi::import(&text),
            "mpx" => cadence_interchange::mpx::import(&text),
            "csv" => cadence_interchange::csv::import(&text),
            _ => {
                self.set_status(format!("Unsupported format: {ext}"));
                return;
            }
        };

        match project {
            Ok((project, loss)) => {
                self.project = project;
                self.project_path = Some(path.clone());
                self.add_to_recent_files(path.clone());
                self.stack = CommandStack::new();
                self.selected = None;
                self.dirty = false;
                self.recompute();
                // Gate 5 (v0.36.0): disclose data loss at the point of use.
                // The gate is the boolean loss categories, not `LossReport::
                // has_losses()`: the native JSON report carries a single
                // informational note ("preserves all project data") with every
                // loss flag false, and `has_losses()` counts a non-empty notes
                // vec as a loss. Gating on the categories keeps lossless JSON
                // imports silent (spec: "JSON round-trip shows nothing") while
                // CSV / MSPDI / MPX still disclose. The CLI keeps its own
                // `has_losses()` stderr summary unchanged.
                let has_data_losses = loss.wbs_codes
                    || loss.named_calendars
                    || loss.resource_cost_rates
                    || loss.assignment_units
                    || loss.baselines;
                if has_data_losses {
                    // The status line is written when the disclosure is
                    // acknowledged (spec: "Imported <path> (with data loss)");
                    // the modal is the immediate disclosure.
                    self.pending_import_loss = Some((path.clone(), loss));
                } else {
                    self.pending_import_loss = None;
                    self.set_status(format!("Imported {}", path.display()));
                }
            }
            Err(e) => self.set_status(format!("Import failed: {e}")),
        }
    }

    /// Acknowledge the pending import-loss disclosure: clear the modal and
    /// record the import in the status bar. The import itself is never rolled
    /// back (v0.36.0 spec: acknowledging a loss disclosure does not undo it);
    /// closing the window without the button takes the same path.
    fn acknowledge_import_loss(&mut self) {
        if let Some((path, _loss)) = self.pending_import_loss.take() {
            self.set_status(format!("Imported {} (with data loss)", path.display()));
        }
    }

    /// Export the current project to a file.
    fn export_to_path(&mut self, path: std::path::PathBuf, format: ExportFormat) {
        let text = match format {
            ExportFormat::Json => cadence_interchange::json::export(&self.project),
            ExportFormat::Mspdi => match cadence_interchange::mspdi::export(&self.project) {
                Ok(t) => t,
                Err(e) => {
                    self.set_status(format!("Export failed: {e}"));
                    return;
                }
            },
            ExportFormat::Csv => match cadence_interchange::csv::export(&self.project) {
                Ok(t) => t,
                Err(e) => {
                    self.set_status(format!("Export failed: {e}"));
                    return;
                }
            },
        };

        match std::fs::write(&path, text) {
            Ok(()) => self.set_status(format!("Exported to {}", path.display())),
            Err(e) => self.set_status(format!("Cannot write {}: {e}", path.display())),
        }
    }

    /// Remove the selected baseline from the project.
    #[expect(dead_code)]
    fn delete_selected_baseline(&mut self) {
        let Some(id) = self.selected_baseline else {
            return;
        };
        match self
            .stack
            .execute(&mut self.project, Box::new(RemoveBaseline { id }))
        {
            Ok(()) => {
                self.selected_baseline = None;
                self.status_message = None;
            }
            Err(error) => self.set_status(error),
        }
    }

    /// Rebuild the sorted snapshot only when the data or sort order changed.
    ///
    /// The table used to clone and sort the whole programme every frame; on a
    /// 10,000-activity programme that alone dominated the frame time. The
    /// snapshot is now rebuilt on edits and sort changes only.
    fn refresh_sorted(&mut self) {
        if self.sorted_edit_version == self.edit_version
            && self.sorted_key == self.sort_key
            && self.sorted_ascending == self.sort_ascending
            && self.sorted_cache.len() == self.project.activities.len()
        {
            return;
        }
        let mut activities = self.project.activities.clone();
        let schedule = self.schedule.as_ref().ok();
        let sort_key = self.sort_key;
        let ascending = self.sort_ascending;
        activities.sort_by(|left, right| {
            let ordering = match sort_key {
                SortKey::Name => left.name.cmp(&right.name),
                SortKey::Wbs => {
                    // F-05: WBS tree order, not a name sort. Siblings keep
                    // outline/creation order (the `WbsTree` children vec),
                    // parents draw before descendants, and ties fall back to
                    // the activity id so rows without a WBS assignment stay
                    // deterministic.
                    let left_path = activity_wbs_path(&self.project.wbs, left);
                    let right_path = activity_wbs_path(&self.project.wbs, right);
                    left_path
                        .cmp(&right_path)
                        .then_with(|| left.id.cmp(&right.id))
                }
                SortKey::Duration => left.original_duration.cmp(&right.original_duration),
                SortKey::RemainingDuration => {
                    left.remaining_duration.cmp(&right.remaining_duration)
                }
                SortKey::Progress => left.percent_complete.cmp(&right.percent_complete),
                SortKey::Start => {
                    let left_start = schedule
                        .and_then(|s| s.activity(left.id))
                        .map(|r| r.scheduled_start);
                    let right_start = schedule
                        .and_then(|s| s.activity(right.id))
                        .map(|r| r.scheduled_start);
                    left_start.cmp(&right_start)
                }
                SortKey::Finish => {
                    let left_finish = schedule
                        .and_then(|s| s.activity(left.id))
                        .map(|r| r.scheduled_finish);
                    let right_finish = schedule
                        .and_then(|s| s.activity(right.id))
                        .map(|r| r.scheduled_finish);
                    left_finish.cmp(&right_finish)
                }
                SortKey::Float => {
                    let left_float = schedule
                        .and_then(|s| s.activity(left.id))
                        .map(|r| r.total_float);
                    let right_float = schedule
                        .and_then(|s| s.activity(right.id))
                        .map(|r| r.total_float);
                    left_float.cmp(&right_float)
                }
                SortKey::Critical => {
                    let left_critical = schedule
                        .and_then(|s| s.activity(left.id))
                        .map(|r| r.critical);
                    let right_critical = schedule
                        .and_then(|s| s.activity(right.id))
                        .map(|r| r.critical);
                    left_critical.cmp(&right_critical)
                }
            };
            if ascending {
                ordering
            } else {
                ordering.reverse()
            }
        });
        self.sorted_cache = activities;
        self.sorted_edit_version = self.edit_version;
        self.sorted_key = self.sort_key;
        self.sorted_ascending = self.sort_ascending;
    }

    /// The cached sorted activities (the full programme, in row order).
    fn sorted(&self) -> &[Activity] {
        &self.sorted_cache
    }

    /// Whether the table is currently in the WBS default order (deliverable 7).
    ///
    /// WBS order is not a sort mode: it is the neutral state the table returns
    /// to when the user dismisses an explicit column sort.
    fn is_wbs_order(&self) -> bool {
        self.sort_key == SortKey::Wbs && self.sort_ascending
    }

    /// Rebuild the filtered table rows when the filter, the sort order or the
    /// programme changed.
    ///
    /// The table filter must not leak into the other views: the Gantt and the
    /// Resources dictionary read [`Self::sorted`] and always see the whole
    /// programme. This cache is therefore separate from `sorted_cache`, and is
    /// only materialised when a filter is actually active, so the unfiltered
    /// hot path is unchanged.
    fn refresh_table_rows(&mut self, filter: &str, critical_only: bool) {
        let filter = filter.trim();
        let active = !filter.is_empty() || critical_only;
        if active == self.table_rows_active
            && self.table_rows_edit_version == self.edit_version
            && self.table_rows_filter == filter
            && self.table_rows_critical_only == critical_only
            && self.table_rows_source_len == self.project.activities.len()
            && self.table_rows_sorted_key == self.sort_key
            && self.table_rows_sorted_ascending == self.sort_ascending
        {
            return;
        }
        if active {
            let needle = filter.to_ascii_lowercase();
            let schedule = self.schedule.as_ref().ok();
            let rows: Vec<Activity> = self
                .sorted_cache
                .iter()
                .filter(|activity| {
                    activity_matches_filter(activity, &needle, critical_only, schedule)
                })
                .cloned()
                .collect();
            self.table_rows = rows;
        } else {
            self.table_rows.clear();
        }
        self.table_rows_active = active;
        self.table_rows_edit_version = self.edit_version;
        self.table_rows_filter = filter.to_string();
        self.table_rows_critical_only = critical_only;
        self.table_rows_source_len = self.project.activities.len();
        self.table_rows_sorted_key = self.sort_key;
        self.table_rows_sorted_ascending = self.sort_ascending;
    }

    /// The rows the activity table draws: the filtered subset when a filter is
    /// active, otherwise the full sorted programme.
    fn table_rows(&self) -> &[Activity] {
        if self.table_rows_active {
            &self.table_rows
        } else {
            &self.sorted_cache
        }
    }

    /// Whether an activity is visible given the current WBS collapse state.
    fn wbs_visible(&self, activity: &Activity) -> bool {
        let Some(node) = activity.wbs else {
            return true;
        };
        let mut current = self.project.wbs.node(node).and_then(|n| n.parent);
        while let Some(parent) = current {
            if self.collapsed_wbs.contains(&parent) {
                return false;
            }
            current = self.project.wbs.node(parent).and_then(|n| n.parent);
        }
        true
    }

    /// Toggle the collapsed state of a WBS node.
    fn toggle_wbs_collapse(&mut self, node: WbsId) {
        if !self.collapsed_wbs.remove(&node) {
            self.collapsed_wbs.insert(node);
        }
    }

    /// Return the table to the WBS default order (F-05 deliverable 7):
    /// clears the explicit column sort so rows read in outline order again.
    fn return_to_wbs_order(&mut self) {
        self.sort_key = SortKey::Wbs;
        self.sort_ascending = true;
        self.refresh_sorted();
    }

    /// How many activities the given filter would show, for the row counter in
    /// the filter bar. Counted without cloning, so the per-frame cost is one
    /// pass over the names while a filter is active.
    fn table_match_count(&self, filter: &str, critical_only: bool) -> usize {
        let needle = filter.trim().to_ascii_lowercase();
        let schedule = self.schedule.as_ref().ok();
        self.sorted_cache
            .iter()
            .filter(|activity| activity_matches_filter(activity, &needle, critical_only, schedule))
            .count()
    }
}

impl CadenceApp {
    /// Toggle the theme variant between Light and Dark (HighContrast is set
    /// explicitly via the command palette).
    fn toggle_variant(&mut self) {
        self.variant = match self.variant {
            ThemeVariant::Light => ThemeVariant::Dark,
            ThemeVariant::Dark => ThemeVariant::Light,
            ThemeVariant::HighContrast => ThemeVariant::Light,
        };
        // Persist theme to global settings
        self.settings.global.theme = match self.variant {
            ThemeVariant::Light => cadence_core::settings::ThemePreference::Light,
            ThemeVariant::Dark => cadence_core::settings::ThemePreference::Dark,
            ThemeVariant::HighContrast => cadence_core::settings::ThemePreference::Dark,
        };
        let _ = cadence_core::settings::save_global_settings(&self.settings.global);
    }

    /// Persist the inspector's collapsed/expanded state and size to the
    /// global settings file (F-04). Best-effort: a failed write leaves the
    /// session state intact and is retried on the next change.
    fn persist_inspector_settings(&mut self) {
        self.settings.global.inspector_expanded = self.inspector_expanded;
        self.settings.global.inspector_width = self.inspector_width;
        let _ = cadence_core::settings::save_global_settings(&self.settings.global);
    }

    /// Render one frame of the application shell into `ui`.
    ///
    /// This is the entire UI entry point and is deliberately independent of
    /// eframe, so headless tests can drive it with a bare `egui::Context`.
    pub fn render(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();

        // Cadence owns zoom per view (Gantt pixels_per_day, Ctrl+wheel over the
        // chart, Ctrl+Plus/Minus/0). Disable egui's global zoom so it does not
        // double-apply on top of Cadence's own handlers, and so ctrl+wheel is
        // routed to the chart instead of being consumed by the GUI zoom.
        ctx.options_mut(|options| {
            options.input_options.zoom_modifier = egui::Modifiers::NONE;
            options.zoom_with_keyboard = false;
        });

        // The table filter is edited into these locals and written back after
        // the table renders, so the widgets never borrow `self` at the same
        // time as the view closures do.
        let mut filter_text = self.table_filter_buffer.clone();
        let mut critical_only = self.table_critical_only;

        // Reflect unsaved state and version in the window title — but only
        // send the command when the title changes: every ViewportCommand
        // requests a repaint, and re-sending an unchanged title would keep
        // the app repainting (and a headless harness stepping) forever.
        let title = format!(
            "{}{}\n— Cadence {}",
            self.project.name,
            if self.dirty { " •" } else { "" },
            update_check::current_version()
        );
        if self.last_window_title.as_deref() != Some(title.as_str()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.last_window_title = Some(title);
        }

        // Guard against closing with unsaved changes. While the project is
        // dirty every close request is cancelled; the modal (or an already
        // queued Open) is the only way forward.
        if ctx.input(|i| i.viewport().close_requested()) && self.dirty {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if self.pending_file_action.is_none() {
                self.pending_file_action = Some(PendingFileAction::Close);
            }
        }

        // A modal owns the keyboard while it is open: no global shortcut acts
        // behind it, and Escape dismisses it. This covers the confirm windows
        // and the unsaved-changes dialog, not just the information windows.
        let dialog_open = self.show_crash_dialog
            || self.show_update_dialog
            || self.show_shortcuts_dialog
            || self.show_release_notes
            || self.confirm_delete_activity
            || self.confirm_delete_selection
            || self.confirm_leveling
            || self.confirm_delete_relationship
            || self.confirm_delete_resource
            || self.confirm_delete_calendar
            || self.confirm_delete_baseline
            || self.confirm_delete_note
            || self.confirm_delete_snapshot
            || self.confirm_delete_production
            || self.pending_file_action.is_some();

        // Escape dismisses the front dialog with Cancel semantics, so "Delete
        // 3 activities?" followed by Escape can never delete nothing while
        // looking like a confirmed action. The table's own Escape (clearing
        // the multi-selection) is gated on `!dialog_open` below.
        if dialog_open && ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            if self.pending_file_action.is_some() {
                self.pending_file_action = None;
            } else if self.confirm_delete_activity {
                self.confirm_delete_activity = false;
            } else if self.confirm_delete_selection {
                self.confirm_delete_selection = false;
            } else if self.confirm_leveling {
                self.confirm_leveling = false;
            } else if self.confirm_delete_relationship {
                self.confirm_delete_relationship = false;
            } else if self.confirm_delete_resource {
                self.confirm_delete_resource = false;
                self.pending_delete_resource_id = None;
            } else if self.confirm_delete_calendar {
                self.confirm_delete_calendar = false;
            } else if self.confirm_delete_baseline {
                self.confirm_delete_baseline = false;
                self.pending_delete_baseline_id = None;
            } else if self.confirm_delete_note {
                self.confirm_delete_note = false;
                self.pending_delete_note_id = None;
            } else if self.confirm_delete_snapshot {
                self.confirm_delete_snapshot = false;
                self.pending_delete_snapshot_id = None;
            } else if self.confirm_delete_production {
                self.confirm_delete_production = false;
                self.pending_delete_production_id = None;
            } else if self.show_shortcuts_dialog {
                self.show_shortcuts_dialog = false;
            } else if self.show_release_notes {
                self.show_release_notes = false;
            } else if self.show_update_dialog {
                self.show_update_dialog = false;
            } else {
                self.show_crash_dialog = false;
            }
        }

        // Poll the background update check at a low rate; the network request
        // itself happens on its own thread so the UI never blocks.
        if let Some(receiver) = self.update_receiver.take() {
            match receiver.try_recv() {
                Ok(status) => self.update_status = status,
                Err(mpsc::TryRecvError::Empty) => {
                    self.update_receiver = Some(receiver);
                    ctx.request_repaint_after(Duration::from_millis(250));
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.update_status = update_check::UpdateStatus::Unavailable(
                        "the update checker stopped unexpectedly".to_string(),
                    );
                }
            }
        }

        // Poll the assistant proposal request.
        if let Some(receiver) = self.assistant_receiver.take() {
            match receiver.try_recv() {
                Ok(result) => {
                    self.assistant_request_in_progress = false;
                    match result {
                        Ok(completion) => {
                            // Parse the proposal from the completion
                            match parse_proposal_response(&completion) {
                                Ok(proposal) => {
                                    // Validate against the project
                                    let errors = proposal.validate(&self.project);
                                    if errors.is_empty() {
                                        self.review_proposal = Some(proposal);
                                        self.show_proposal_review = true;
                                    } else {
                                        self.assistant_validation_errors = errors;
                                        self.set_status(
                                            "Proposal validation failed. See console for details.",
                                        );
                                    }
                                }
                                Err(e) => {
                                    self.set_status(format!("Failed to parse proposal: {e}"));
                                }
                            }
                        }
                        Err(e) => {
                            self.set_status(format!("Proposal request failed: {e}"));
                        }
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {
                    self.assistant_receiver = Some(receiver);
                    ctx.request_repaint_after(Duration::from_millis(250));
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.assistant_request_in_progress = false;
                    self.set_status("Proposal request stopped unexpectedly.");
                }
            }
        }

        // Periodic auto-update check: once per day (24 hours), avoiding
        // excessive GitHub API calls. Runs on a background thread so the
        // UI never blocks.
        let now = Instant::now();
        let should_check = match self.last_update_check {
            Some(last) => now.duration_since(last) >= Duration::from_secs(24 * 60 * 60),
            None => true, // first run, check immediately
        };
        if self.update_checks_enabled && should_check {
            self.last_update_check = Some(now);
            self.update_status = update_check::UpdateStatus::Checking;
            let (sender, receiver) = mpsc::channel();
            self.update_receiver = Some(receiver);
            std::thread::spawn(move || {
                let status = update_check::check_for_update();
                let _ = sender.send(status);
            });
        }

        if !dialog_open
            && ctx.input(|input| input.key_pressed(egui::Key::D) && input.modifiers.ctrl)
        {
            self.toggle_variant();
            apply_theme(&ctx, self.variant, self.density, self.high_contrast);
        }

        // Ctrl+Shift+D cycles UI density (Compact → Standard → Comfortable → Compact).
        if !dialog_open
            && ctx.input(|input| {
                input.key_pressed(egui::Key::D) && input.modifiers.ctrl && input.modifiers.shift
            })
        {
            self.density = self.density.next();
            // Persist density to global settings
            self.settings.global.density = match self.density {
                design_tokens::Density::Compact => cadence_core::settings::DensityLevel::Compact,
                design_tokens::Density::Standard => cadence_core::settings::DensityLevel::Standard,
                design_tokens::Density::Comfortable => {
                    cadence_core::settings::DensityLevel::Comfortable
                }
            };
            let _ = cadence_core::settings::save_global_settings(&self.settings.global);
            apply_theme(&ctx, self.variant, self.density, self.high_contrast);
        }

        // Ctrl+Shift+H toggles high contrast mode.
        if !dialog_open
            && ctx.input(|input| {
                input.key_pressed(egui::Key::H) && input.modifiers.ctrl && input.modifiers.shift
            })
        {
            self.settings.global.high_contrast = !self.settings.global.high_contrast;
            self.high_contrast = self.settings.global.high_contrast;
            self.variant = if self.settings.global.high_contrast {
                ThemeVariant::HighContrast
            } else {
                ThemeVariant::Dark
            };
            let _ = cadence_core::settings::save_global_settings(&self.settings.global);
            apply_theme(&ctx, self.variant, self.density, self.high_contrast);
        }

        // Ctrl+S saves, Ctrl+O opens. These act everywhere, including while a
        // text field has focus (a save never touches the focused text), but
        // not behind a modal dialog.
        if !dialog_open
            && ctx.input(|input| input.key_pressed(egui::Key::S) && input.modifiers.ctrl)
        {
            self.save_or_prompt();
        }
        if !dialog_open
            && ctx.input(|input| input.key_pressed(egui::Key::O) && input.modifiers.ctrl)
        {
            self.open_project_dialog();
        }
        if !dialog_open
            && ctx.input(|input| input.key_pressed(egui::Key::N) && input.modifiers.ctrl)
        {
            let id = self.project.next_activity_id();
            let command = cadence_commands::CreateActivity::new(id, "New activity", 1);
            if self
                .stack
                .execute(&mut self.project, Box::new(command))
                .is_ok()
            {
                self.recompute();
                self.select(id);
                self.scroll_to_selection = true;
                self.set_status("Activity created.");
            }
        }
        // Ctrl+W: request close, routed through the same unsaved-changes guard
        // as the window's own close button.
        if !dialog_open
            && ctx.input(|input| input.key_pressed(egui::Key::W) && input.modifiers.ctrl)
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }

        // Ctrl+Z / Ctrl+Shift+Z / Ctrl+Y: undo and redo from any view. Skip
        // while a text field is focused, where the field's own undo applies.
        let undo_requested = !dialog_open
            && !ctx.text_edit_focused()
            && ctx.input(|input| {
                input.key_pressed(egui::Key::Z) && input.modifiers.ctrl && !input.modifiers.shift
            });
        let redo_requested = !dialog_open
            && !ctx.text_edit_focused()
            && ctx.input(|input| {
                (input.key_pressed(egui::Key::Y) && input.modifiers.ctrl)
                    || (input.key_pressed(egui::Key::Z)
                        && input.modifiers.ctrl
                        && input.modifiers.shift)
            });
        if undo_requested {
            let _ = self.stack.undo(&mut self.project);
            self.recompute();
            self.refresh_selection();
        }
        if redo_requested {
            let _ = self.stack.redo(&mut self.project);
            self.recompute();
            self.refresh_selection();
        }

        // Refresh the cached sort order once per edit, not once per frame,
        // and re-derive the (filtered) table rows from it.
        self.refresh_sorted();
        self.refresh_table_rows(&filter_text, critical_only);

        // Ctrl+1..Ctrl+9: switch views without reaching for the mouse.
        let (ctrl_held, pressed_view) = ctx.input(|input| {
            (
                input.modifiers.ctrl,
                [
                    egui::Key::Num1,
                    egui::Key::Num2,
                    egui::Key::Num3,
                    egui::Key::Num4,
                    egui::Key::Num5,
                    egui::Key::Num6,
                    egui::Key::Num7,
                    egui::Key::Num8,
                    egui::Key::Num9,
                ]
                .iter()
                .position(|key| input.key_pressed(*key))
                .map(|index| index as u8),
            )
        });
        if ctrl_held && !dialog_open {
            if let Some(index) = pressed_view {
                self.view_mode = match index {
                    0 => ViewMode::Table,
                    1 => ViewMode::Gantt,
                    2 => ViewMode::Resources,
                    3 => ViewMode::Baselines,
                    4 => ViewMode::Calendars,
                    5 => ViewMode::Audit,
                    6 => ViewMode::Lookahead,
                    7 => ViewMode::Diary,
                    8 => ViewMode::Production,
                    _ => ViewMode::Diary,
                };
            }
        }

        // F1 opens the keyboard reference from every view.
        if !dialog_open && ctx.input(|input| input.key_pressed(egui::Key::F1)) {
            self.show_shortcuts_dialog = true;
        }

        // Ctrl+K (or Cmd+K on macOS): open the command palette.
        // This is the primary keyboard shortcut for power users to access any action.
        let palette_requested = !dialog_open
            && !ctx.text_edit_focused()
            && ctx.input(|input| input.key_pressed(egui::Key::K) && input.modifiers.ctrl);
        if palette_requested {
            self.command_palette.open();
            // Rebuild entries in case the project state changed
            self.command_palette
                .rebuild_entries(self.selected, &self.project);
        }

        // Gantt zoom from the keyboard; Ctrl+wheel remains the pointer path.
        if self.view_mode == ViewMode::Gantt && !ctx.text_edit_focused() && !dialog_open {
            let (zoom_in, zoom_out, zoom_reset) = ctx.input(|input| {
                let ctrl = input.modifiers.ctrl;
                let plus =
                    input.key_pressed(egui::Key::Plus) || input.key_pressed(egui::Key::Equals);
                (
                    ctrl && plus,
                    ctrl && input.key_pressed(egui::Key::Minus),
                    ctrl && input.key_pressed(egui::Key::Num0),
                )
            });
            if zoom_in {
                self.pixels_per_day = (self.pixels_per_day * 1.25).clamp(2.0, 60.0);
            }
            if zoom_out {
                self.pixels_per_day = (self.pixels_per_day / 1.25).clamp(2.0, 60.0);
            }
            if zoom_reset {
                self.pixels_per_day = 14.0;
            }
        }

        // Up/Down select the previous/next activity in the Table view. Skip
        // while a text field or a combo popup is using the keyboard.
        if self.view_mode == ViewMode::Table
            && !ctx.text_edit_focused()
            && !ctx.any_popup_open()
            && !dialog_open
        {
            let (previous, next) = ctx.input(|input| {
                (
                    input.key_pressed(egui::Key::ArrowUp),
                    input.key_pressed(egui::Key::ArrowDown),
                )
            });
            if previous || next {
                let activities = self.table_rows();
                if !activities.is_empty() {
                    let current = self
                        .selected
                        .and_then(|id| activities.iter().position(|activity| activity.id == id));
                    let index = if next {
                        current.map_or(0, |index| (index + 1).min(activities.len() - 1))
                    } else {
                        current.map_or(activities.len() - 1, |index| index.saturating_sub(1))
                    };
                    let id = activities[index].id;
                    self.select(id);
                    self.scroll_to_selection = true;
                }
            }

            // Escape drops the extra multi-selection rows; the anchor row
            // stays selected (S2-5).
            let escape_pressed = ctx.input(|input| input.key_pressed(egui::Key::Escape));
            if escape_pressed && !self.multi_selected.is_empty() {
                self.multi_selected.clear();
            }
        }

        // egui 0.38 delivers the screenshot through a `ScreenshotCallback`
        // instead of a queued `Event::Screenshot`. The callback (installed at
        // the request site) deposits the captured frame into `gantt_capture`;
        // drain it here and write the PDF to the path the user chose.
        if let Some(path) = self.gantt_print_path.clone() {
            let screenshot = self.gantt_capture.lock().unwrap().take();
            if let Some(image) = screenshot {
                let resolution = image.resolution();
                let width = resolution[0] as u32;
                let height = resolution[1] as u32;
                let mut rgb = Vec::with_capacity(width as usize * height as usize * 3);
                for pixel in image.pixels() {
                    rgb.push(pixel.r());
                    rgb.push(pixel.g());
                    rgb.push(pixel.b());
                }
                let mut pdf = cadence_core::pdf::Pdf::new();
                pdf.image_page(width, height, rgb);
                match std::fs::write(&path, pdf.to_bytes()) {
                    Ok(()) => {
                        self.set_status(format!("Gantt printed to {}", path.display()));
                    }
                    Err(error) => {
                        self.set_status(format!("Cannot write {}: {error}", path.display()));
                    }
                }
                self.gantt_print_path = None;
            } else {
                ctx.request_repaint();
            }
        }

        // ─── TOP BAR ───
        // Row 1: File / Edit / View / Help menus plus the quick-access
        // cluster (New activity, Undo, Redo). Global commands only; every
        // view-scoped control lives in the view that owns it.
        egui::Panel::top("toolbar")
            .frame(
                egui::Frame::new()
                    .fill(self.design_tokens().panel_bg)
                    .corner_radius(self.design_tokens().panel_radius),
            )
            .show(ui, |ui| {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;

                    // File menu: document operations (file system interactions).
                    // Shortcut hints stay inside menus, where they teach
                    // without cluttering the chrome.
                    ui.menu_button("File", |ui| {
                        ui.set_min_width(160.0);
                        if ui.button("New project…").clicked() {
                            self.new_project();
                        }
                        if ui.button("Open… (Ctrl+O)").clicked() {
                            self.open_project_dialog();
                        }
                        if ui.button("Save (Ctrl+S)").clicked() {
                            self.save_or_prompt();
                        }
                        if ui.button("Save as…").clicked() {
                            self.save_as_dialog();
                        }
                        if !self.recent_files.is_empty() {
                            ui.menu_button("Recent files", |ui| {
                                let recent = self.recent_files.clone();
                                for path in recent {
                                    let display = path.display().to_string();
                                    if ui.button(display).clicked() {
                                        self.open_from(path);
                                    }
                                }
                            });
                        }
                        ui.separator();
                        if ui.button("Import…").clicked() {
                            self.show_import_dialog = true;
                        }
                        if ui.button("Export…").clicked() {
                            self.show_export_dialog = true;
                        }
                        if ui.button("Save report").clicked() {
                            self.save_report();
                        }
                        if ui.button("Print report…").clicked() {
                            self.print_report_dialog();
                        }
                        // Gantt print with proper context
                        if ui
                            .add_enabled(
                                self.view_mode == ViewMode::Gantt,
                                egui::Button::new("Print Gantt…"),
                            )
                            .on_disabled_hover_text(
                                "Switch to the Gantt view to print the Gantt chart.",
                            )
                            .clicked()
                        {
                            if let Some(path) = rfd::FileDialog::new()
                                .add_filter("PDF document", &["pdf"])
                                .set_file_name(format!(
                                    "{}-gantt.pdf",
                                    file_stem(&self.project.name)
                                ))
                                .save_file()
                            {
                                self.gantt_print_path = Some(path);
                                // egui 0.38: hand the captured frame to a
                                // ScreenshotCallback that deposits it into
                                // gantt_capture; the render loop writes the PDF.
                                let capture = std::sync::Arc::clone(&self.gantt_capture);
                                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
                                    egui::ScreenshotCallback::new(move |image| {
                                        *capture.lock().unwrap() = Some(image);
                                    }),
                                ));
                                ctx.request_repaint();
                            }
                        }
                        ui.separator();
                        if ui.button("Close (Ctrl+W)").clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    });

                    // Edit menu: editing operations (actions that modify the project).
                    ui.menu_button("Edit", |ui| {
                        ui.set_min_width(160.0);
                        // Undo/Redo
                        if ui
                            .add_enabled(self.stack.can_undo(), egui::Button::new("Undo (Ctrl+Z)"))
                            .clicked()
                        {
                            let _ = self.stack.undo(&mut self.project);
                            self.recompute();
                            self.refresh_selection();
                        }
                        if ui
                            .add_enabled(self.stack.can_redo(), egui::Button::new("Redo (Ctrl+Y)"))
                            .clicked()
                        {
                            let _ = self.stack.redo(&mut self.project);
                            self.recompute();
                            self.refresh_selection();
                        }
                        ui.separator();
                        // Activity operations
                        if ui.button("New activity (Ctrl+N)").clicked() {
                            self.create_activity();
                        }
                        if ui.button("Duplicate activity").clicked() {
                            self.duplicate_selected_activity();
                        }
                        if ui.button("Delete activity").clicked() {
                            self.delete_selected_activity();
                        }
                        ui.separator();
                        // Relationship operations
                        if ui.button("Break link").clicked() {
                            if let Some(id) = self.selected {
                                self.break_incoming_links(id);
                            }
                        }
                    });

                    // ─── View menu: the two-tier view list shared with the
                    // tab strip (rendered from VIEW_META so the two surfaces
                    // can never drift), plus the appearance toggle. ───
                    ui.menu_button("View", |ui| {
                        ui.set_min_width(200.0);
                        let mut group = None;
                        for (mode, label, _tooltip, _icon, meta_group, shortcut) in VIEW_META {
                            if group != Some(meta_group) {
                                group = Some(meta_group);
                                if meta_group != ViewGroup::Core {
                                    ui.separator();
                                }
                                ui.weak(meta_group.label());
                            }
                            let hint = if shortcut.is_empty() {
                                label.to_string()
                            } else {
                                format!("{label} ({shortcut})")
                            };
                            if ui.radio(self.view_mode == mode, hint).clicked() {
                                self.view_mode = mode;
                            }
                        }
                        ui.separator();
                        if ui.button("Toggle theme (Ctrl+D)").clicked() {
                            self.toggle_variant();
                            apply_theme(&ctx, self.variant, self.density, self.high_contrast);
                        }
                        if ui
                            .button(format!("Density: {:?} (Ctrl+Shift+D)", self.density))
                            .clicked()
                        {
                            self.density = self.density.next();
                            // Persist density to global settings
                            self.settings.global.density = match self.density {
                                design_tokens::Density::Compact => {
                                    cadence_core::settings::DensityLevel::Compact
                                }
                                design_tokens::Density::Standard => {
                                    cadence_core::settings::DensityLevel::Standard
                                }
                                design_tokens::Density::Comfortable => {
                                    cadence_core::settings::DensityLevel::Comfortable
                                }
                            };
                            let _ =
                                cadence_core::settings::save_global_settings(&self.settings.global);
                            apply_theme(&ctx, self.variant, self.density, self.high_contrast);
                        }
                        ui.separator();
                        if ui
                            .add(egui::Checkbox::new(
                                &mut self.settings.global.high_contrast,
                                "High contrast",
                            ))
                            .clicked()
                        {
                            self.high_contrast = self.settings.global.high_contrast;
                            self.variant = if self.settings.global.high_contrast {
                                ThemeVariant::HighContrast
                            } else {
                                ThemeVariant::Dark
                            };
                            let _ =
                                cadence_core::settings::save_global_settings(&self.settings.global);
                            apply_theme(&ctx, self.variant, self.density, self.high_contrast);
                        }
                    });

                    ui.menu_button("Help", |ui| {
                        ui.set_min_width(160.0);
                        if ui.button("Keyboard shortcuts (F1)").clicked() {
                            self.show_shortcuts_dialog = true;
                        }
                        if ui.button("Report a bug…").clicked() {
                            if self.crash_log.is_empty() {
                                if let Some(log) = crash::read_log() {
                                    self.crash_log = log;
                                }
                            }
                            self.crash_notes.clear();
                            self.show_crash_dialog = true;
                        }
                        if ui.button("Check for updates").clicked() {
                            self.show_update_dialog = true;
                        }
                        if ui.button("Release notes").clicked() {
                            self.show_release_notes = true;
                        }
                    });

                    // ─── Quick access: the one primary action and the global
                    // undo/redo pair. Shortcut hints live in the tooltips; the
                    // labels stay short so the bar reads at a glance. ───
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(design::chrome::primary(format!(
                                "{} New activity",
                                egui_phosphor::regular::PLUS
                            )))
                            .on_hover_text("Create a new activity (Ctrl+N)")
                            .clicked()
                        {
                            self.create_activity();
                        }
                        if ui
                            .add_enabled(
                                self.stack.can_undo(),
                                design::chrome::ghost(format!(
                                    "{} Undo",
                                    egui_phosphor::regular::ARROW_COUNTER_CLOCKWISE
                                )),
                            )
                            .on_hover_text("Undo the last edit (Ctrl+Z)")
                            .on_disabled_hover_text("Nothing to undo")
                            .clicked()
                        {
                            let _ = self.stack.undo(&mut self.project);
                            self.recompute();
                            self.refresh_selection();
                        }
                        if ui
                            .add_enabled(
                                self.stack.can_redo(),
                                design::chrome::ghost(format!(
                                    "{} Redo",
                                    egui_phosphor::regular::ARROW_CLOCKWISE
                                )),
                            )
                            .on_hover_text("Redo the last undone edit (Ctrl+Y)")
                            .on_disabled_hover_text("Nothing to redo")
                            .clicked()
                        {
                            let _ = self.stack.redo(&mut self.project);
                            self.recompute();
                            self.refresh_selection();
                        }
                    });
                });
            });

        // ─── Row 2: the view switcher ───
        // Three core tabs plus a grouped More-views menu for the seven
        // specialist views. When a specialist view is active it becomes the
        // menu label, so the current location is always visible.
        egui::Panel::top("view_switcher")
            .frame(
                egui::Frame::new()
                    .fill(self.design_tokens().panel_bg)
                    .corner_radius(self.design_tokens().panel_radius),
            )
            .show(ui, |ui| {
                ui.add_space(2.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for (mode, label, tooltip, icon, group, _shortcut) in VIEW_META {
                        if group != ViewGroup::Core {
                            continue;
                        }
                        if ui
                            .add(design::chrome::tab(
                                self.variant,
                                self.view_mode == mode,
                                format!("{icon} {label}"),
                            ))
                            .on_hover_text(tooltip)
                            .clicked()
                        {
                            self.view_mode = mode;
                        }
                    }
                    // The grouped menu; its label shows the active specialist
                    // view (emphasised), or "More views" when a core tab is
                    // active — so "where am I?" always has a visible answer.
                    let active_specialist = VIEW_META
                        .iter()
                        .find(|(mode, _, _, _, group, _)| {
                            *group != ViewGroup::Core && self.view_mode == *mode
                        })
                        .map(|(_, label, _, icon, _, _)| format!("{icon} {label}"));
                    let menu_label: egui::RichText = match &active_specialist {
                        Some(label) => egui::RichText::new(label.clone()).strong(),
                        None => egui::RichText::new(format!(
                            "{} More views",
                            egui_phosphor::regular::CARET_DOWN
                        )),
                    };
                    ui.menu_button(menu_label, |ui| {
                        self.more_views_menu(ui);
                    })
                    .response
                    .on_hover_text(
                        "Baselines, Calendars, Lookahead, Diary, Production, Audit and the Assistant",
                    );
                });
            });

        // Status bar: transient feedback on the left, schedule facts in the
        // middle, and state + help + identity on the right. It is a bottom
        // panel, so it must be added before the per-view `CentralPanel`
        // (which claims the remaining space).
        egui::Panel::bottom("status_bar")
            .frame(
                egui::Frame::new()
                    .fill(self.design_tokens().panel_bg)
                    .corner_radius(self.design_tokens().panel_radius),
            )
            .show(ui, |ui| {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 16.0;
                    let palette = design::palette(self.variant);
                    // Left: the most recent status message with a severity
                    // glyph, so the state never rides on colour alone.
                    let now = Instant::now();
                    self.maybe_clear_status(now);
                    self.maybe_clear_toasts(now);
                    let message = self.status_message.clone();
                    match message {
                        Some(message) => {
                            let severity = StatusSeverity::from_message(&message);
                            let (glyph, color) = match severity {
                                StatusSeverity::Info => {
                                    (egui_phosphor::regular::INFO, palette.text_muted)
                                }
                                StatusSeverity::Success => {
                                    (egui_phosphor::regular::CHECK_CIRCLE, palette.ok)
                                }
                                StatusSeverity::Warning => {
                                    (egui_phosphor::regular::WARNING, palette.warn)
                                }
                                StatusSeverity::Error => {
                                    (egui_phosphor::regular::X_CIRCLE, palette.critical)
                                }
                            };
                            ui.label(
                                egui::RichText::new(format!("{glyph} {message}"))
                                    .small()
                                    .color(color),
                            );
                        }
                        None => {
                            ui.label(
                                egui::RichText::new("Ready")
                                    .small()
                                    .color(palette.text_muted),
                            );
                        }
                    }
                    // Centre: the schedule facts, in plain language. The full
                    // earned-value breakdown lives in the Baselines view; only
                    // the two indices are surfaced here.
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        let range = match self.schedule.as_ref() {
                            Ok(schedule) => {
                                format!("{} to {}", schedule.project_start, schedule.project_finish)
                            }
                            Err(_) => "Cannot schedule".to_string(),
                        };
                        let mut facts =
                            format!("{range} · {} activities", self.project.activities.len());
                        if self.critical_count > 0 {
                            facts.push_str(&format!(" · {} critical", self.critical_count));
                        }
                        if let (true, Some(metrics)) = (self.baseline_active, &self.evm_metrics) {
                            let spi = metrics.schedule_performance_index.unwrap_or(0.0);
                            let cpi = metrics.cost_performance_index.unwrap_or(0.0);
                            facts.push_str(&format!(" · SPI {spi:.2} · CPI {cpi:.2}"));
                        }
                        ui.label(egui::RichText::new(facts).small().color(palette.text_muted));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        // Identity: subtle bottom-right per the suite standard;
                        // a click opens the release notes.
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new(update_check::current_version())
                                        .small()
                                        .color(palette.text_muted),
                                )
                                .fill(egui::Color32::TRANSPARENT),
                            )
                            .on_hover_text("Release notes")
                            .clicked()
                        {
                            self.show_release_notes = true;
                        }
                        // F1 footer: the keyboard reference is one click away
                        // from anywhere, matching the F1 binding.
                        if ui
                            .small_button("Shortcuts (F1)")
                            .on_hover_text("Open the keyboard reference (F1)")
                            .clicked()
                        {
                            self.show_shortcuts_dialog = true;
                        }
                        // Save indicator: a word, not a colour alone.
                        let (save_text, save_color) = if self.dirty {
                            ("● Unsaved", palette.critical)
                        } else {
                            ("✓ Saved", palette.ok)
                        };
                        ui.label(egui::RichText::new(save_text).small().color(save_color));
                    });
                });
            });

        match self.view_mode {
            ViewMode::Table => {
                // F-04: the inspector auto-collapses when nothing is selected
                // at widths under 1440 px, so an empty panel never eats a
                // third of a small window. A manual expand within the same
                // session is respected (`inspector_auto_collapsed`), and the
                // user's own collapse/expand choice persists (deliverable 8).
                // F-03: with no activities the panel is hidden entirely; the
                // empty-state card carries onboarding instead.
                let mut inspector_expanded = self.inspector_expanded;
                let inspector_response = if self.project.activities.is_empty() {
                    None
                } else {
                    if self.selected.is_none() && self.multi_selected.is_empty() {
                        if ui.available_width() + self.inspector_width
                            < INSPECTOR_AUTO_COLLAPSE_WIDTH
                        {
                            if self.inspector_expanded {
                                self.inspector_expanded = false;
                            }
                            self.inspector_auto_collapsed = true;
                        }
                    } else {
                        // A selection appeared: undo an auto-collapse (but
                        // never a user's own collapse).
                        if self.inspector_auto_collapsed {
                            self.inspector_expanded = true;
                            self.persist_inspector_settings();
                        }
                        self.inspector_auto_collapsed = false;
                    };
                    let panel = egui::Panel::right("inspector")
                        .default_size(self.inspector_width)
                        .min_size(INSPECTOR_MIN_WIDTH)
                        .max_size(INSPECTOR_MAX_WIDTH)
                        .resizable(true)
                        .show_collapsible(ui, &mut inspector_expanded, |ui| {
                            egui::ScrollArea::vertical()
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.heading("Inspector");
                                    if self.selected.is_none() && self.multi_selected.is_empty() {
                                        // F-04: with nothing selected the panel
                                        // shows a project summary, not
                                        // instructions for a selection that has
                                        // not happened.
                                        let tokens = self.design_tokens();
                                        ui.add_space(4.0);
                                        ui.separator();
                                        ui.label(
                                            egui::RichText::new("Project summary")
                                                .strong()
                                                .size(14.0)
                                                .color(tokens.accent),
                                        );
                                        let start = self.project.start_date;
                                        ui.label(format!("Starts {}", start));
                                        if let Some(finish) = self
                                            .schedule
                                            .as_ref()
                                            .ok()
                                            .map(|schedule| schedule.project_finish)
                                        {
                                            ui.label(format!("Finishes {}", finish));
                                        }
                                        ui.label(format!(
                                            "{} activities · {} critical",
                                            self.project.activities.len(),
                                            self.critical_count,
                                        ));
                                        ui.label(if self.baseline_active {
                                            "Baseline set".to_string()
                                        } else {
                                            "No baseline".to_string()
                                        });
                                        ui.add_space(8.0);
                                        ui.label(egui::RichText::new("Next actions").strong());
                                        if self.project.activities.is_empty() {
                                            ui.label("Create the first activity");
                                            ui.label("Import a programme");
                                            ui.label("Open the demo project");
                                        } else {
                                            ui.label("Select a row to edit it");
                                            if !self.baseline_active {
                                                ui.label("Capture a baseline");
                                            }
                                        }
                                    }
                                    if !self.multi_selected.is_empty() {
                                        // S2-5: the range selection deletes as one
                                        // undoable step. The ids are frozen now so
                                        // the dialog's count cannot drift.
                                        let count = self.multi_selected.len();
                                        if ui.button(format!("Delete {count} selected")).clicked() {
                                            self.confirm_delete_ids =
                                                self.multi_selected.iter().copied().collect();
                                            self.confirm_delete_selection = true;
                                        }
                                    }
                                    if let Some(id) = self.selected {
                                        if ui.button("Delete activity").clicked() {
                                            self.confirm_delete_activity = true;
                                        }
                                        ui.label(
                                            egui::RichText::new(format!("Activity {}", id))
                                                .monospace(),
                                        );
                                        let tokens = self.design_tokens();
                                        let section = |ui: &mut Ui, icon: &str, title: &str| {
                                            ui.add_space(4.0);
                                            ui.separator();
                                            ui.label(
                                                egui::RichText::new(format!("{icon} {title}"))
                                                    .strong()
                                                    .size(14.0)
                                                    .color(tokens.accent),
                                            )
                                        };
                                        let icon_basic = egui_phosphor::regular::INFO;
                                        let icon_calendar = egui_phosphor::regular::CALENDAR;
                                        let icon_plan = egui_phosphor::regular::TARGET;
                                        let icon_progress = egui_phosphor::regular::TREND_UP;
                                        let icon_links = egui_phosphor::regular::TREE_STRUCTURE;
                                        section(ui, icon_basic, "Basic info");
                                        let name_label = ui.label("Name");
                                        ui.text_edit_singleline(&mut self.name_buffer)
                                            .labelled_by(name_label.id);
                                        let duration_label = ui.label("Duration (working days)");
                                        ui.text_edit_singleline(&mut self.duration_buffer)
                                            .labelled_by(duration_label.id);
                                        let constraint_label = ui.label("Constraint");
                                        let labels = CONSTRAINT_LABELS;
                                        ComboBox::from_id_salt("constraint_kind")
                                            .selected_text(CONSTRAINT_LABELS[self.constraint_kind])
                                            .show_ui(ui, |ui| {
                                                for (index, label) in labels.iter().enumerate() {
                                                    ui.selectable_value(
                                                        &mut self.constraint_kind,
                                                        index,
                                                        *label,
                                                    );
                                                }
                                            })
                                            .response
                                            .labelled_by(constraint_label.id);
                                        if self.constraint_kind >= 2 {
                                            date_field(
                                                ui,
                                                self.variant,
                                                "Constraint date",
                                                &mut self.constraint_date_buffer,
                                            );
                                        }

                                        let calendar_section =
                                            section(ui, icon_calendar, "Calendar");
                                        let calendar_names =
                                            self.project.calendars.calendars().to_vec();
                                        let current = self
                                            .project
                                            .activity(id)
                                            .and_then(|activity| activity.calendar);
                                        let selected_text = current
                                            .and_then(|current| {
                                                calendar_names
                                                    .iter()
                                                    .find(|named| named.id == current)
                                                    .map(|named| named.name.clone())
                                            })
                                            .unwrap_or_else(|| "Project default".to_string());
                                        ComboBox::from_id_salt("activity_calendar")
                                            .selected_text(selected_text)
                                            .show_ui(ui, |ui| {
                                                if ui
                                                    .selectable_label(
                                                        current.is_none(),
                                                        "Project default",
                                                    )
                                                    .clicked()
                                                    && current.is_some()
                                                {
                                                    let _ = self.stack.execute(
                                                        &mut self.project,
                                                        Box::new(SetActivityCalendar {
                                                            activity: id,
                                                            calendar: None,
                                                        }),
                                                    );
                                                    self.recompute();
                                                }
                                                for named in &calendar_names {
                                                    let picked = current == Some(named.id);
                                                    if ui
                                                        .selectable_label(picked, &named.name)
                                                        .clicked()
                                                        && !picked
                                                    {
                                                        let _ = self.stack.execute(
                                                            &mut self.project,
                                                            Box::new(SetActivityCalendar {
                                                                activity: id,
                                                                calendar: Some(named.id),
                                                            }),
                                                        );
                                                        self.recompute();
                                                    }
                                                }
                                            })
                                            .response
                                            .labelled_by(calendar_section.id);

                                        section(ui, icon_plan, "Field planning");
                                        let wbs_label = ui.label("WBS");
                                        let selected_text = self
                                            .wbs_buffer
                                            .and_then(|id| self.project.wbs.node(id))
                                            .map(|node| {
                                                if let Some(code) = &node.external_code {
                                                    format!("{} · {}", code, node.name)
                                                } else {
                                                    node.name.clone()
                                                }
                                            })
                                            .unwrap_or_else(|| "None".to_string());
                                        let wbs_nodes: Vec<(WbsId, String)> = self
                                            .project
                                            .wbs
                                            .nodes()
                                            .iter()
                                            .map(|node| {
                                                let depth =
                                                    self.project.wbs.depth(node.id).unwrap_or(0);
                                                let indent = "  ".repeat(depth);
                                                let display =
                                                    if let Some(code) = &node.external_code {
                                                        format!("{indent}{} · {}", code, node.name)
                                                    } else {
                                                        format!("{indent}{}", node.name)
                                                    };
                                                (node.id, display)
                                            })
                                            .collect();
                                        ComboBox::from_id_salt("activity_wbs")
                                            .selected_text(selected_text)
                                            .show_ui(ui, |ui| {
                                                if ui
                                                    .selectable_label(
                                                        self.wbs_buffer.is_none(),
                                                        "None",
                                                    )
                                                    .clicked()
                                                    && self.wbs_buffer.is_some()
                                                {
                                                    if let Some(id) = self.selected {
                                                        match self.stack.execute(
                                                            &mut self.project,
                                                            Box::new(AssignActivityWbs {
                                                                activity: id,
                                                                wbs: None,
                                                            }),
                                                        ) {
                                                            Ok(()) => {
                                                                self.wbs_buffer = None;
                                                                self.recompute();
                                                            }
                                                            Err(error) => self.set_status(error),
                                                        }
                                                    }
                                                }
                                                for (node_id, label_text) in &wbs_nodes {
                                                    let picked = self.wbs_buffer == Some(*node_id);
                                                    if ui
                                                        .selectable_label(picked, label_text)
                                                        .clicked()
                                                        && !picked
                                                    {
                                                        if let Some(id) = self.selected {
                                                            match self.stack.execute(
                                                                &mut self.project,
                                                                Box::new(AssignActivityWbs {
                                                                    activity: id,
                                                                    wbs: Some(*node_id),
                                                                }),
                                                            ) {
                                                                Ok(()) => {
                                                                    self.wbs_buffer =
                                                                        Some(*node_id);
                                                                    self.recompute();
                                                                }
                                                                Err(error) => {
                                                                    self.set_status(error)
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                            })
                                            .response
                                            .labelled_by(wbs_label.id);

                                        let owner_label = ui.label("Owner");
                                        ui.text_edit_singleline(&mut self.owner_buffer)
                                            .labelled_by(owner_label.id);
                                        let location_label = ui.label("Location");
                                        ui.text_edit_singleline(&mut self.location_buffer)
                                            .labelled_by(location_label.id);
                                        ui.checkbox(
                                            &mut self.promised_buffer,
                                            "Promised in the lookahead",
                                        );
                                        let delay_reason_label =
                                            ui.label("Delay reason (why dates moved)");
                                        ui.text_edit_singleline(&mut self.delay_reason_buffer)
                                            .labelled_by(delay_reason_label.id);
                                        if ui.button("Apply field planning").clicked() {
                                            self.apply_field_planning(id);
                                        }

                                        section(ui, icon_progress, "Progress");
                                        let progress_label = ui.label("Percent complete");
                                        ui.text_edit_singleline(&mut self.progress_buffer)
                                            .labelled_by(progress_label.id)
                                            .on_hover_text("Percent complete, from 0 to 100.");
                                        let budget_label = ui.label("Budget at completion");
                                        ui.text_edit_singleline(&mut self.budget_buffer)
                                            .labelled_by(budget_label.id);
                                        let actual_cost_label = ui.label("Actual cost");
                                        ui.text_edit_singleline(&mut self.actual_cost_buffer)
                                            .labelled_by(actual_cost_label.id);
                                        date_field(
                                            ui,
                                            self.variant,
                                            "Actual start",
                                            &mut self.actual_start_buffer,
                                        );
                                        date_field(
                                            ui,
                                            self.variant,
                                            "Actual finish",
                                            &mut self.actual_finish_buffer,
                                        );

                                        if ui.button("Apply").clicked() {
                                            self.apply_edits();
                                        }

                                        // Per-assignment cost overrides: what each
                                        // assigned resource charges on this
                                        // activity instead of its own rate. An
                                        // empty field clears the override.
                                        let icon_cost = egui_phosphor::regular::COINS;
                                        section(ui, icon_cost, "Cost overrides");
                                        let assigned: Vec<ResourceId> = self
                                            .project
                                            .activity(id)
                                            .map(|activity| activity.resources.clone())
                                            .unwrap_or_default();
                                        let mut pending_override: Option<(
                                            ActivityId,
                                            ResourceId,
                                            Option<i64>,
                                        )> = None;
                                        for &resource_id in &assigned {
                                            let resource_name = self
                                                .project
                                                .resource(resource_id)
                                                .map(|resource| resource.name.clone())
                                                .unwrap_or_else(|| resource_id.to_string());
                                            let current =
                                                self.project.activity(id).and_then(|activity| {
                                                    activity.cost_override_for(resource_id)
                                                });
                                            let current_text = current.map(format_money);
                                            // `Some(value)` = a change is pending;
                                            // `None` = nothing to do this frame.
                                            let mut pending: Option<Option<i64>> = None;
                                            let mut bad_override = false;
                                            {
                                                let entry = self
                                                    .assignment_cost_override_buffers
                                                    .entry((id, resource_id))
                                                    .or_insert_with(|| {
                                                        current_text.clone().unwrap_or_default()
                                                    });
                                                let label =
                                                    ui.label(format!("{resource_name} override"));
                                                let field = ui
                                                    .text_edit_singleline(entry)
                                                    .labelled_by(label.id)
                                                    .on_hover_text(
                                                        "Rate charged per unit per working day on \
                                                     this activity only; empty uses the \
                                                     resource's rate",
                                                    );
                                                // Read and commit the typed value while
                                                // the buffer borrow is alive, before
                                                // any resync can overwrite it.
                                                if field.lost_focus() {
                                                    let text = entry.trim().to_string();
                                                    if text.is_empty() {
                                                        if current.is_some() {
                                                            pending = Some(None);
                                                        }
                                                    } else if let Some(rate) = parse_money(&text) {
                                                        if Some(rate) != current {
                                                            pending = Some(Some(rate));
                                                        }
                                                    } else {
                                                        bad_override = true;
                                                    }
                                                }
                                                // Only resync when the field is not
                                                // being edited, so the typed value
                                                // survives to the next frame.
                                                if !field.has_focus() && pending.is_none() {
                                                    let model_text =
                                                        current_text.unwrap_or_default();
                                                    if *entry != model_text {
                                                        *entry = model_text;
                                                    }
                                                }
                                            }
                                            if bad_override {
                                                self.set_status(
                                                    "Cost override must be a number (or empty).",
                                                );
                                            }
                                            if let Some(rate) = pending {
                                                pending_override = Some((id, resource_id, rate));
                                            }
                                        }
                                        if let Some((activity_id, resource_id, override_rate)) =
                                            pending_override
                                        {
                                            let command: Box<dyn Command> = match override_rate {
                                                Some(rate) => Box::new(SetAssignmentCostOverride {
                                                    activity_id,
                                                    resource_id,
                                                    cost_per_unit: rate,
                                                }),
                                                None => Box::new(ClearAssignmentCostOverride {
                                                    activity_id,
                                                    resource_id,
                                                }),
                                            };
                                            match self.stack.execute(&mut self.project, command) {
                                                Ok(()) => {
                                                    self.status_message = None;
                                                    self.recompute();
                                                }
                                                Err(error) => self.set_status(error),
                                            }
                                        }

                                        let links_section =
                                            section(ui, icon_links, "Relationships");
                                        ComboBox::from_id_salt("relationship_select")
                                            .selected_text(
                                                self.selected_relationship
                                                    .and_then(|id| self.project.relationship(id))
                                                    .map(|r| format!("rel {}", r.id))
                                                    .unwrap_or_else(|| {
                                                        "Select relationship".to_string()
                                                    }),
                                            )
                                            .show_ui(ui, |ui| {
                                                for rel in self.project.relationships.clone() {
                                                    ui.selectable_value(
                                                        &mut self.selected_relationship,
                                                        Some(rel.id),
                                                        format!(
                                                            "{} -> {}",
                                                            rel.predecessor, rel.successor
                                                        ),
                                                    );
                                                }
                                            })
                                            .response
                                            .labelled_by(links_section.id);

                                        if self.last_rel != self.selected_relationship {
                                            self.last_rel = self.selected_relationship;
                                            self.lag_buffer = self
                                                .selected_relationship
                                                .and_then(|id| self.project.relationship(id))
                                                .map(|r| r.lag.to_string())
                                                .unwrap_or_default();
                                        }

                                        if self.selected_relationship.is_some() {
                                            let relationship = self
                                                .selected_relationship
                                                .and_then(|id| self.project.relationship(id))
                                                .map(|rel| (rel.id, rel.link_type));
                                            if let Some((rel_id, current_type)) = relationship {
                                                // S2-8: retype an existing
                                                // relationship instead of only
                                                // reading its type back.
                                                let current_index = link_type_index(current_type);
                                                let type_label = ui.label("Type");
                                                ComboBox::from_id_salt("relationship_type")
                                                    .selected_text(LINK_TYPE_LABELS[current_index])
                                                    .show_ui(ui, |ui| {
                                                        for (index, label) in
                                                            LINK_TYPE_LABELS.iter().enumerate()
                                                        {
                                                            let response = ui.selectable_label(
                                                                index == current_index,
                                                                *label,
                                                            );
                                                            if response.clicked() {
                                                                self.set_relationship_type(
                                                                    rel_id,
                                                                    link_type_from_index(index),
                                                                );
                                                            }
                                                        }
                                                    })
                                                    .response
                                                    .labelled_by(type_label.id);
                                            }
                                            let lag_label = ui.label("Lag (working days)");
                                            ui.text_edit_singleline(&mut self.lag_buffer)
                                                .labelled_by(lag_label.id);
                                            if ui.button("Apply lag").clicked() {
                                                if let (Some(id), Ok(lag)) = (
                                                    self.selected_relationship,
                                                    self.lag_buffer.trim().parse::<i64>(),
                                                ) {
                                                    let _ = self.stack.execute(
                                                        &mut self.project,
                                                        Box::new(SetRelationshipLag { id, lag }),
                                                    );
                                                    self.recompute();
                                                }
                                            }
                                            if ui.button("Delete relationship").clicked() {
                                                self.confirm_delete_relationship = true;
                                            }
                                        }

                                        ui.separator();
                                        ui.heading("Add relationship");
                                        ui.label(
                                            "This form is the keyboard path; dragging between \
                                         Gantt bars is a shortcut.",
                                        );
                                        let activity_choices = self.project.activities.clone();
                                        let predecessor_text = self
                                            .link_predecessor
                                            .and_then(|id| self.project.activity(id))
                                            .map(|activity| activity.name.clone())
                                            .unwrap_or_else(|| "Select activity".to_string());
                                        let predecessor_label = ui.label("Predecessor");
                                        ComboBox::from_id_salt("link_predecessor")
                                            .selected_text(predecessor_text)
                                            .show_ui(ui, |ui| {
                                                for activity in &activity_choices {
                                                    ui.selectable_value(
                                                        &mut self.link_predecessor,
                                                        Some(activity.id),
                                                        &activity.name,
                                                    );
                                                }
                                            })
                                            .response
                                            .labelled_by(predecessor_label.id);
                                        let successor_text = self
                                            .link_successor
                                            .and_then(|id| self.project.activity(id))
                                            .map(|activity| activity.name.clone())
                                            .unwrap_or_else(|| "Select activity".to_string());
                                        let successor_label = ui.label("Successor");
                                        ComboBox::from_id_salt("link_successor")
                                            .selected_text(successor_text)
                                            .show_ui(ui, |ui| {
                                                for activity in &activity_choices {
                                                    ui.selectable_value(
                                                        &mut self.link_successor,
                                                        Some(activity.id),
                                                        &activity.name,
                                                    );
                                                }
                                            })
                                            .response
                                            .labelled_by(successor_label.id);
                                        let link_type_combo_label = ui.label("Type");
                                        let link_types = LINK_TYPE_LABELS;
                                        ComboBox::from_id_salt("link_type")
                                            .selected_text(link_type_label(self.link_type_index))
                                            .show_ui(ui, |ui| {
                                                for (index, label) in link_types.iter().enumerate()
                                                {
                                                    ui.selectable_value(
                                                        &mut self.link_type_index,
                                                        index,
                                                        *label,
                                                    );
                                                }
                                            })
                                            .response
                                            .labelled_by(link_type_combo_label.id);
                                        let link_lag_label = ui.label("Lag (working days)");
                                        ui.text_edit_singleline(&mut self.link_lag_buffer)
                                            .labelled_by(link_lag_label.id);
                                        if ui.button("Add link").clicked() {
                                            self.add_link_from_form();
                                        }
                                    } else {
                                        ui.label(
                                            egui::RichText::new(
                                                "No activity selected. Choose a row in the table, \
                                             or press Up/Down to move the selection.",
                                            )
                                            .weak()
                                            .small(),
                                        );
                                    }
                                });
                        });
                    panel
                };
                // Write back the collapse toggle: show_collapsible mutated the
                // hoisted local, not the field, to avoid an E0500 double
                // borrow of `self` inside the panel closure.
                if self.inspector_expanded != inspector_expanded {
                    self.inspector_expanded = inspector_expanded;
                }
                // F-04: remember the panel size the resize handle settled on,
                // so the user's chosen width survives a restart. `None` while
                // the panel is fully collapsed (no drag happened).
                if let Some(response) = inspector_response {
                    let width = response
                        .response
                        .rect
                        .width()
                        .clamp(INSPECTOR_MIN_WIDTH, INSPECTOR_MAX_WIDTH);
                    if (width - self.inspector_width).abs() > 0.5 {
                        self.inspector_width = width;
                        self.persist_inspector_settings();
                    }
                }

                if self.show_split_gantt && !self.project.activities.is_empty() {
                    let activities: Vec<Activity> = self
                        .sorted_cache
                        .iter()
                        .filter(|activity| self.wbs_visible(activity))
                        .cloned()
                        .collect();
                    let mut gantt_changed = false;
                    let mut gantt_selected = self.selected;
                    let gantt_status_date =
                        parse_optional_date(self.status_date_buffer.trim()).flatten();
                    egui::Panel::right("workbench_gantt")
                        .default_size(420.0)
                        .min_size(300.0)
                        .resizable(true)
                        .show(ui, |ui| {
                            gantt_changed = render_gantt(
                                ui,
                                &mut self.project,
                                &mut self.schedule,
                                &mut self.stack,
                                &mut self.drag_start,
                                &mut self.status_message,
                                &activities,
                                self.pixels_per_day,
                                &mut self.pixels_per_day,
                                &mut self.drag_link_type_index,
                                &mut self.gantt_drag,
                                gantt_status_date,
                                self.variant,
                                gantt_selected,
                                &mut gantt_selected,
                                self.show_driving_chain,
                            );
                        });
                    if let Some(id) = gantt_selected {
                        if Some(id) != self.selected {
                            self.select(id);
                        }
                    }
                    if gantt_changed {
                        // A drag-created link changes the schedule; bump the
                        // edit version so cached sort and audit results refresh.
                        self.recompute();
                    }
                }

                // Table filter row (S2-5): narrow the rows by name and/or to
                // the critical path. Rendered as its own top panel so the
                // widgets never borrow `self` inside the table's CentralPanel.
                // F-05: the WBS-order affordance is set inside the filter
                // panel's Columns menu (rendered above) and consumed after the
                // table, so the flag is declared here, before the panel.
                let mut return_to_wbs_requested = false;
                egui::Panel::top("table_filter").show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let filter_label = ui.label("Filter:");
                        let filter_response = ui
                            .text_edit_singleline(&mut filter_text)
                            .labelled_by(filter_label.id);
                        filter_response.on_hover_text("Show only activities matching this name");
                        let critical_response = ui.checkbox(&mut critical_only, "Critical only");
                        critical_response.on_hover_text("Show only critical-path activities");
                        if !filter_text.trim().is_empty() || critical_only {
                            let shown = self.table_match_count(&filter_text, critical_only);
                            let total = self.project.activities.len();
                            ui.label(
                                egui::RichText::new(format!("{shown} of {total}"))
                                    .weak()
                                    .small(),
                            );
                        }
                        ui.separator();
                        // The Columns chooser lives here because it only
                        // affects this table; a view-scoped control belongs in
                        // its view, not in the global chrome.
                        ui.menu_button("Columns", |ui| {
                            ui.set_min_width(180.0);
                            ui.heading("Visible columns");
                            for key in SortKey::ordered_columns() {
                                let mut visible = self.visible_columns.contains(&key);
                                if ui.checkbox(&mut visible, key.label()).changed() {
                                    if visible {
                                        self.visible_columns.insert(key);
                                    } else {
                                        self.visible_columns.remove(&key);
                                    }
                                }
                            }
                            ui.separator();
                            if ui.button("Reset to default").clicked() {
                                self.visible_columns = SortKey::all_columns();
                            }
                        });
                        // The split-Gantt toggle next to the data it splits
                        // (moved here from the former Window menu).
                        let split = ui.checkbox(&mut self.show_split_gantt, "Split Gantt");
                        split.on_hover_text("Show the Gantt chart beside the activity table");
                        // F-05 deliverable 7: a visible affordance to leave an
                        // explicit column sort and return to the WBS default
                        // order. Hidden in the neutral WBS state, where there
                        // is nothing to return to.
                        if !self.is_wbs_order() && ui.button("WBS order").clicked() {
                            return_to_wbs_requested = true;
                        }
                    });
                });
                // Apply any change from this frame before the rows are drawn.
                self.table_filter_buffer = filter_text.clone();
                self.table_critical_only = critical_only;
                self.refresh_table_rows(&filter_text, critical_only);

                let schedule = self.schedule.clone();
                let sorted: Vec<Activity> = self
                    .table_rows()
                    .iter()
                    .filter(|activity| self.wbs_visible(activity))
                    .cloned()
                    .collect();
                let selected_id = self.selected;
                let scroll_to_selection = self.scroll_to_selection;
                let mut clicked_activity = None;
                let mut context_menu_activity = None;
                let mut header_clicked = None;
                // WBS collapse toggles are collected inside the table-rendering
                // closure below and applied once it returns, so the closure can
                // borrow `toggle_wbs` mutably while the read here happens after.
                let mut toggle_wbs: Option<WbsId> = None;
                // The empty-filter "Clear filter" CTA only records the request
                // here: the closure borrows `self.schedule`, so the reset runs
                // after the panel closes (same pattern as `toggle_wbs`).
                let mut clear_filter_requested = false;
                let mut create_activity_requested = false;
                let mut import_requested = false;
                let mut demo_requested = false;
                // Inline-edit commits are recorded inside the closure and
                // applied after the panel closes: the closure borrows
                // `self.schedule`, so a `&mut self` command cannot run there.
                let mut pending_rename: Option<(ActivityId, String)> = None;
                let mut pending_duration: Option<(ActivityId, u32)> = None;
                let mut pending_remaining_duration: Option<(ActivityId, Option<u32>)> = None;
                let mut pending_progress: Option<(ActivityId, i64)> = None;
                let mut pending_actual_start: Option<(ActivityId, Date)> = None;
                let mut pending_actual_finish: Option<(ActivityId, Date)> = None;
                egui::CentralPanel::default().show(ui, |ui| match schedule {
                    Err(error) => {
                        ui.colored_label(
                            design::palette(self.variant).critical,
                            format!("Schedule error: {error}"),
                        );
                    }
                    Ok(schedule) => {
                        let row_height = 20.0;
                        let spacing = 12.0;

                        // Column budget with minimums and shedding (F-01b):
                        // Activity column has a hard minimum of 220px; when space
                        // is tight, shed columns by priority (Float, Critical,
                        // Progress, Rem Dur) instead of collapsing Activity.
                        const ACTIVITY_MIN_WIDTH: f32 = 220.0;
                        let mut defs: Vec<(Option<SortKey>, &'static str, f32)> =
                            vec![(None, "#", 36.0)];
                        for key in SortKey::ordered_columns() {
                            if self.visible_columns.contains(&key) {
                                defs.push((Some(key), key.label(), key.width()));
                            }
                        }

                        // Calculate available space and try to shed columns if needed
                        let available = ui.available_width();
                        let mut current_defs = defs.clone();

                        loop {
                            let fixed_sum: f32 = current_defs
                                .iter()
                                .filter(|(_, _, w)| *w > 0.0)
                                .map(|(_, _, w)| *w)
                                .sum();
                            let flexible_budget = (available - fixed_sum - spacing * (current_defs.len() as f32 - 1.0)).max(0.0);

                            // Check if Activity column (flexible, width 0.0) meets minimum
                            if flexible_budget >= ACTIVITY_MIN_WIDTH {
                                break;
                            }

                            // Try to shed a column in priority order: Float, Critical, Progress, Rem Dur
                            let shed_priority = [SortKey::Float, SortKey::Critical, SortKey::Progress, SortKey::RemainingDuration];
                            let mut shed_found = false;

                            for key_to_shed in &shed_priority {
                                if let Some(pos) = current_defs.iter().position(|(key, _, _)| key.as_ref() == Some(key_to_shed)) {
                                    current_defs.remove(pos);
                                    shed_found = true;
                                    break;
                                }
                            }

                            // If no more columns to shed, use the current budget (will be < minimum)
                            if !shed_found {
                                break;
                            }
                        }

                        // Compute total column width to determine if we need horizontal scrolling
                        let fixed_sum: f32 = current_defs
                            .iter()
                            .filter(|(_, _, w)| *w > 0.0)
                            .map(|(_, _, w)| *w)
                            .sum();
                        let available = ui.available_width();
                        // Total width = fixed columns + Activity min width + spacing between them
                        let total_column_width = fixed_sum + ACTIVITY_MIN_WIDTH + spacing * (current_defs.len() as f32 - 1.0);
                        let need_scroll = total_column_width > available && current_defs.len() > 1; // Only scroll if more than just Activity column

                        let mut widths: Vec<f32> = Vec::with_capacity(current_defs.len());
                        for (_, _, w) in &current_defs {
                            widths.push(if *w == 0.0 { ACTIVITY_MIN_WIDTH } else { *w });
                        }

                        // Update defs to the shed version for rendering
                        defs = current_defs;

                        // Sticky header: a fixed row of sort buttons above the
                        // virtualised body, so it stays visible while scrolling.
                        if need_scroll {
                            // Horizontal scroll area for table columns
                            ScrollArea::horizontal().show(ui, |ui| {
                                ui.spacing_mut().item_spacing.x = spacing;
                                ui.add_sized(
                                    [widths[0], 22.0],
                                    egui::Label::new(egui::RichText::new("#").weak()),
                                );
                                for (index, col) in defs.iter().enumerate().skip(1) {
                                    let Some(key) = col.0 else {
                                        continue;
                                    };
                                    // The active sort column shows its direction
                                    // with accent colour. The default WBS order is
                                    // not a sort mode: it draws no arrow (F-05
                                    // deliverable 7); a *descending* WBS click is
                                    // an explicit sort and keeps the arrow.
                                    let active_sort = self.sort_key == key
                                        && !(key == SortKey::Wbs && self.is_wbs_order());
                                    let label_text = if active_sort {
                                        format!(
                                            "{} {}",
                                            key.label(),
                                            if self.sort_ascending { "▲" } else { "▼" }
                                        )
                                    } else {
                                        key.label().to_owned()
                                    };
                                    let label = if active_sort {
                                        egui::RichText::new(label_text).color(ACCENT)
                                    } else {
                                        egui::RichText::new(label_text)
                                    };
                                    if ui
                                        .add_sized(
                                            [widths[index], 22.0],
                                            egui::Button::new(label).frame(false),
                                        )
                                        .on_hover_text(format!(
                                            "Sort by {} ({} order)",
                                            key.label(),
                                            if self.sort_ascending {
                                                "ascending"
                                            } else {
                                                "descending"
                                            }
                                        ))
                                        .clicked()
                                    {
                                        header_clicked = Some(key);
                                    }
                                }
                            });
                        } else {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = spacing;
                                ui.add_sized(
                                    [widths[0], 22.0],
                                    egui::Label::new(egui::RichText::new("#").weak()),
                                );
                                for (index, col) in defs.iter().enumerate().skip(1) {
                                    let Some(key) = col.0 else {
                                        continue;
                                    };
                                    // The active sort column shows its direction
                                    // with accent colour. The default WBS order is
                                    // not a sort mode: it draws no arrow (F-05
                                    // deliverable 7); a *descending* WBS click is
                                    // an explicit sort and keeps the arrow.
                                    let active_sort = self.sort_key == key
                                        && !(key == SortKey::Wbs && self.is_wbs_order());
                                    let label_text = if active_sort {
                                        format!(
                                            "{} {}",
                                            key.label(),
                                            if self.sort_ascending { "▲" } else { "▼" }
                                        )
                                    } else {
                                        key.label().to_owned()
                                    };
                                    let label = if active_sort {
                                        egui::RichText::new(label_text).color(ACCENT)
                                    } else {
                                        egui::RichText::new(label_text)
                                    };
                                    if ui
                                        .add_sized(
                                            [widths[index], 22.0],
                                            egui::Button::new(label).frame(false),
                                        )
                                        .on_hover_text(format!(
                                            "Sort by {} ({} order)",
                                            key.label(),
                                            if self.sort_ascending {
                                                "ascending"
                                            } else {
                                                "descending"
                                            }
                                        ))
                                        .clicked()
                                    {
                                        header_clicked = Some(key);
                                    }
                                }
                            });
                        }
                        ui.separator();

                        if sorted.is_empty() && (!filter_text.trim().is_empty() || critical_only) {
                            // Empty filtered table: show message + clear filter CTA (GUI-008).
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new("No activities match the filter.")
                                        .weak()
                                        .small(),
                                );
                                if ui.button("Clear filter").clicked() {
                                    clear_filter_requested = true;
                                }
                            });
                        } else if sorted.is_empty() {
                            // F-03: with no activities this card is the whole
                            // content area (split Gantt and inspector are
                            // hidden): the product's first impression and
                            // its onboarding in one screen.
                            ui.with_layout(egui::Layout::top_down_justified(egui::Align::Center), |ui| {
                                ui.add_space(ui.available_height() * 0.18);
                                let card_width = 380.0_f32.min(ui.available_width() - 32.0);
                                egui::Frame::group(ui.style())
                                    .inner_margin(egui::Margin::same(24))
                                    .show(ui, |ui| {
                                        ui.set_width(card_width);
                                        ui.vertical_centered(|ui| {
                                            ui.heading("Start a new project");
                                            ui.add_space(4.0);
                                            ui.label(
                                                egui::RichText::new(
                                                    "Name it, create the first activity, or explore with the demo programme.",
                                                )
                                                .weak()
                                                .small(),
                                            );
                                            ui.add_space(12.0);
                                        });
                                        let name_label = ui.label("Project name");
                                        ui.text_edit_singleline(
                                            &mut self.empty_project_name_buffer,
                                        )
                                        .labelled_by(name_label.id);
                                        ui.add_space(12.0);
                                        ui.vertical_centered(|ui| {
                                            if ui
                                                .button(
                                                    egui::RichText::new("+ Create first activity")
                                                        .size(14.0),
                                                )
                                                .clicked()
                                            {
                                                create_activity_requested = true;
                                            }
                                            ui.add_space(4.0);
                                            ui.horizontal(|ui| {
                                                if ui.button("Import").clicked() {
                                                    import_requested = true;
                                                }
                                                if ui.button("Open demo programme").clicked() {
                                                    demo_requested = true;
                                                }
                                            });
                                        });
                                    });
                            });
                        } else {
                            let selected_index = selected_id.and_then(|id| {
                                sorted.iter().position(|activity| activity.id == id)
                            });
                            let mut area = ScrollArea::vertical();
                            if scroll_to_selection {
                                if let Some(index) = selected_index {
                                    let offset = (index as f32 * row_height - 120.0).max(0.0);
                                    area = area.vertical_scroll_offset(offset);
                                }
                            }
                            area.show_rows(ui, row_height, sorted.len(), |ui, range| {
                                ui.spacing_mut().item_spacing.y = 0.0;
                                for index in range {
                                    let activity = &sorted[index];
                                    let Some(result) = schedule.activity(activity.id) else {
                                        continue;
                                    };
                                    // A row counts as selected when it is the
                                    // primary selection or part of the
                                    // ctrl/shift multi-selection (S2-5).
                                    let selected = selected_id == Some(activity.id)
                                        || self.multi_selected.contains(&activity.id);
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = spacing;
                                        // The whole row is a click target, so
                                        // activities stay selectable no matter
                                        // which columns are visible. The Name
                                        // button is drawn after it and keeps
                                        // its own hit area on top.
                                        let row_rect = Rect::from_min_size(
                                            ui.cursor().min,
                                            Vec2::new(ui.available_width(), row_height),
                                        );
                                        let row_response = ui.interact(
                                            row_rect,
                                            egui::Id::unique(("activity_row", activity.id)),
                                            Sense::click(),
                                        );
                                        let row_clicked = row_response.clicked();
                                        let mut context_action = None;
                                        row_response.context_menu(|ui| {
                                            if ui.button("New activity below").clicked() {
                                                context_action = Some("new_below");
                                            }
                                            if ui.button("Duplicate activity").clicked() {
                                                context_action = Some("duplicate");
                                            }
                                            ui.separator();
                                            if ui.button("Show in Gantt").clicked() {
                                                context_action = Some("show_in_gantt");
                                            }
                                            if ui.button("Add to selection").clicked() {
                                                context_action = Some("add_to_selection");
                                            }
                                            ui.separator();
                                            if ui.button("Delete activity").clicked() {
                                                context_action = Some("delete");
                                            }
                                        });
                                        if let Some(action) = context_action {
                                            context_menu_activity = Some((activity.id, action));
                                        }
                                        for (col, (key, _label, _w)) in defs.iter().enumerate() {
                                            match key {
                                                None => {
                                                    let has_children = activity
                                                        .wbs
                                                        .and_then(|node| {
                                                            self.project.wbs.node(node)
                                                        })
                                                        .map(|node| !node.children.is_empty())
                                                        .unwrap_or(false);
                                                    if has_children {
                                                        let node = activity.wbs.unwrap();
                                                        let collapsed =
                                                            self.collapsed_wbs.contains(&node);
                                                        let glyph =
                                                            if collapsed { "+" } else { "-" };
                                                        if ui
                                                            .add_sized(
                                                                [widths[col], row_height],
                                                                egui::Button::new(glyph)
                                                                    .frame(false),
                                                            )
                                                            .clicked()
                                                        {
                                                            toggle_wbs = Some(node);
                                                        }
                                                    } else {
                                                        ui.add_sized(
                                                            [widths[col], row_height],
                                                            egui::Label::new(
                                                                egui::RichText::new(
                                                                    (index + 1).to_string(),
                                                                )
                                                                .monospace()
                                                                .weak(),
                                                            ),
                                                        );
                                                    }
                                                }
                                                Some(SortKey::Name) => {
                                                    // Inline editing: if this cell is being edited,
                                                    // show a text input; otherwise show a button
                                                    // that can be double-clicked to start editing.
                                                    let is_editing = self.table_editing_cell
                                                        == Some((index, SortKey::Name));
                                                    if is_editing {
                                                        let response = ui.add_sized(
                                                            [widths[col], row_height],
                                                            egui::TextEdit::singleline(
                                                                &mut self.table_edit_buffer,
                                                            )
                                                            .desired_width(widths[col]),
                                                        );
                                                        response.request_focus();
                                                        // Show validation error if any
                                                        if let Some(ref error) = self.table_edit_validation {
                                                            ui.colored_label(ui.visuals().error_fg_color, error);
                                                        }
                                                        // Use shared commit handler
                                                        let activity_id = activity.id;
                                                        let original_name = activity.name.clone();
                                                        let committed = self.commit_inline_edit(ui, index, |value| {
                                                            let new_name = value.to_string();
                                                            if new_name.is_empty() {
                                                                Err("Name cannot be empty".to_string())
                                                            } else if new_name != original_name {
                                                                pending_rename = Some((activity_id, new_name));
                                                                Ok(())
                                                            } else {
                                                                Ok(())
                                                            }
                                                        });
                                                        // On Escape, restore original value
                                                        if !committed && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                                            self.table_edit_buffer = original_name;
                                                        }
                                                    } else {
                                                        // Single-draw button: check double-click first,
                                                        // then single-click (F-01a fix)
                                                        let button_response = ui.add_sized(
                                                            [widths[col], row_height],
                                                            egui::Button::new(
                                                                activity.name.as_str(),
                                                            )
                                                            .selected(selected)
                                                            .frame(selected)
                                                            .truncate(),
                                                        );
                                                        if button_response.double_clicked() {
                                                            self.table_editing_cell =
                                                                Some((index, SortKey::Name));
                                                            self.table_edit_buffer =
                                                                activity.name.clone();
                                                            self.table_edit_validation = None;
                                                        } else if button_response.clicked() {
                                                            clicked_activity = Some(activity.id);
                                                        }
                                                    }
                                                }
                                                Some(SortKey::Wbs) => {
                                                    let wbs_text = activity
                                                        .wbs
                                                        .and_then(|node| {
                                                            self.project.wbs.node(node)
                                                        })
                                                        .map(|node| {
                                                            if let Some(code) = &node.external_code
                                                            {
                                                                format!("{} · {}", code, node.name)
                                                            } else {
                                                                node.name.clone()
                                                            }
                                                        })
                                                        .unwrap_or_else(|| "—".to_string());
                                                    ui.add_sized(
                                                        [widths[col], row_height],
                                                        egui::Label::new(
                                                            egui::RichText::new(wbs_text)
                                                                .monospace(),
                                                        ),
                                                    );
                                                }
                                                Some(SortKey::Duration) => {
                                                    let is_editing = self.table_editing_cell
                                                        == Some((index, SortKey::Duration));
                                                    if is_editing {
                                                        let response = ui.add_sized(
                                                            [widths[col], row_height],
                                                            egui::TextEdit::singleline(
                                                                &mut self.table_edit_buffer,
                                                            )
                                                            .desired_width(widths[col]),
                                                        );
                                                        response.request_focus();
                                                        // Show validation error if any
                                                        if let Some(ref error) = self.table_edit_validation {
                                                            ui.colored_label(ui.visuals().error_fg_color, error);
                                                        }
                                                        // Use shared commit handler
                                                        let activity_id = activity.id;
                                                        let original_duration = activity.original_duration;
                                                        let committed = self.commit_inline_edit(ui, index, |value| {
                                                            if let Ok(days) = value.parse::<u32>() {
                                                                if days == 0 {
                                                                    Err("Duration must be greater than 0".to_string())
                                                                } else if days != original_duration {
                                                                    pending_duration = Some((activity_id, days));
                                                                    Ok(())
                                                                } else {
                                                                    Ok(())
                                                                }
                                                            } else {
                                                                Err("Invalid duration format".to_string())
                                                            }
                                                        });
                                                        // On Escape, restore original value
                                                        if !committed && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                                            self.table_edit_buffer = original_duration.to_string();
                                                        }
                                                    } else {
                                                        if ui
                                                            .add_sized(
                                                                [widths[col], row_height],
                                                                egui::Label::new(
                                                                    egui::RichText::new(
                                                                        activity
                                                                            .original_duration
                                                                            .to_string(),
                                                                    )
                                                                    .monospace(),
                                                                ),
                                                            )
                                                            .double_clicked()
                                                        {
                                                            self.table_editing_cell =
                                                                Some((index, SortKey::Duration));
                                                            self.table_edit_buffer =
                                                                activity.original_duration.to_string();
                                                            self.table_edit_validation = None;
                                                        }
                                                    }
                                                }
                                                Some(SortKey::RemainingDuration) => {
                                                    let is_editing = self.table_editing_cell
                                                        == Some((index, SortKey::RemainingDuration));
                                                    if is_editing {
                                                        let response = ui.add_sized(
                                                            [widths[col], row_height],
                                                            egui::TextEdit::singleline(
                                                                &mut self.table_edit_buffer,
                                                            )
                                                            .desired_width(widths[col]),
                                                        );
                                                        response.request_focus();
                                                        // Show validation error if any
                                                        if let Some(ref error) = self.table_edit_validation {
                                                            ui.colored_label(ui.visuals().error_fg_color, error);
                                                        }
                                                        // Use shared commit handler
                                                        let activity_id = activity.id;
                                                        let original_remaining = activity.remaining_duration;
                                                        let committed = self.commit_inline_edit(ui, index, |value| {
                                                            let trimmed = value.trim();
                                                            if trimmed.is_empty() {
                                                                // Empty input clears the field
                                                                if original_remaining.is_some() {
                                                                    pending_remaining_duration = Some((activity_id, None));
                                                                }
                                                                Ok(())
                                                            } else if let Ok(days) = trimmed.parse::<u32>() {
                                                                if days != original_remaining.unwrap_or(0) {
                                                                    pending_remaining_duration = Some((activity_id, Some(days)));
                                                                }
                                                                Ok(())
                                                            } else {
                                                                Err("Invalid number format".to_string())
                                                            }
                                                        });
                                                        // On Escape, restore original value
                                                        if !committed && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                                            self.table_edit_buffer = original_remaining
                                                                .map(|d| d.to_string())
                                                                .unwrap_or_default();
                                                        }
                                                    } else {
                                                        let remaining_text = activity
                                                            .remaining_duration
                                                            .map(|d| d.to_string())
                                                            .unwrap_or_else(|| "—".to_string());
                                                        if ui
                                                            .add_sized(
                                                                [widths[col], row_height],
                                                                egui::Label::new(
                                                                    egui::RichText::new(remaining_text)
                                                                        .monospace(),
                                                                ),
                                                            )
                                                            .double_clicked()
                                                        {
                                                            self.table_editing_cell =
                                                                Some((index, SortKey::RemainingDuration));
                                                            self.table_edit_buffer = activity
                                                                .remaining_duration
                                                                .map(|d| d.to_string())
                                                                .unwrap_or_default();
                                                            self.table_edit_validation = None;
                                                        }
                                                    }
                                                }
                                                Some(SortKey::Start) => {
                                                    let is_editing = self.table_editing_cell
                                                        == Some((index, SortKey::Start));
                                                    if is_editing {
                                                        let response = ui.add_sized(
                                                            [widths[col], row_height],
                                                            egui::TextEdit::singleline(
                                                                &mut self.table_edit_buffer,
                                                            )
                                                            .desired_width(widths[col]),
                                                        );
                                                        response.request_focus();
                                                        // Show validation error if any
                                                        if let Some(ref error) = self.table_edit_validation {
                                                            ui.colored_label(ui.visuals().error_fg_color, error);
                                                        }
                                                        // DatePickerButton for calendar selection
                                                        if ui
                                                            .add(
                                                                DatePickerButton::new(
                                                                    &mut parse_date(
                                                                        self.table_edit_buffer
                                                                            .trim()
                                                                    )
                                                                    .and_then(to_jiff)
                                                                    .unwrap_or_else(|| to_jiff(time::OffsetDateTime::now_utc().date()).unwrap()),
                                                                )
                                                                .id_salt("activity-start")
                                                                // egui_extras 0.38 hardcodes a
                                                                // tear-off-calendar emoji (U+1F4C6)
                                                                // on the button; Cadence's
                                                                // Inter + Phosphor stack has no
                                                                // such glyph and egui 0.38 now
                                                                // panics on a missing glyph (it
                                                                // was silent tofu in 0.36). Drop
                                                                // the icon; the button already
                                                                // shows the date.
                                                                .show_icon(false),
                                                            )
                                                            .changed()
                                                        {
                                                            // DatePickerButton updates the buffer via its internal mechanism
                                                        }
                                                        // Use shared commit handler
                                                        let activity_id = activity.id;
                                                        let original_start = activity.actual_start;
                                                        let committed = self.commit_inline_edit(ui, index, |value| {
                                                            if let Some(date) = parse_date(value) {
                                                                if original_start != Some(date) {
                                                                    pending_actual_start = Some((activity_id, date));
                                                                }
                                                                Ok(())
                                                            } else if !value.is_empty() {
                                                                Err("Invalid date format (use YYYY-MM-DD)".to_string())
                                                            } else {
                                                                Ok(())
                                                            }
                                                        });
                                                        // On Escape, restore original value
                                                        if !committed && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                                            self.table_edit_buffer = original_start.map(|d| d.to_string()).unwrap_or_default();
                                                        }
                                                    } else {
                                                        if ui
                                                            .add_sized(
                                                                [widths[col], row_height],
                                                                egui::Label::new(
                                                                    egui::RichText::new(
                                                                        result
                                                                            .scheduled_start
                                                                            .to_string(),
                                                                    )
                                                                    .monospace(),
                                                                ),
                                                            )
                                                            .double_clicked()
                                                        {
                                                            self.table_editing_cell =
                                                                Some((index, SortKey::Start));
                                                            self.table_edit_buffer =
                                                                activity
                                                                    .actual_start
                                                                    .map(|d| d.to_string())
                                                                    .unwrap_or_default();
                                                            self.table_edit_validation = None;
                                                        }
                                                    }
                                                }
                                                Some(SortKey::Finish) => {
                                                    let is_editing = self.table_editing_cell
                                                        == Some((index, SortKey::Finish));
                                                    if is_editing {
                                                        let response = ui.add_sized(
                                                            [widths[col], row_height],
                                                            egui::TextEdit::singleline(
                                                                &mut self.table_edit_buffer,
                                                            )
                                                            .desired_width(widths[col]),
                                                        );
                                                        response.request_focus();
                                                        // Show validation error if any
                                                        if let Some(ref error) = self.table_edit_validation {
                                                            ui.colored_label(ui.visuals().error_fg_color, error);
                                                        }
                                                        // DatePickerButton for calendar selection
                                                        if ui
                                                            .add(
                                                                DatePickerButton::new(
                                                                    &mut parse_date(
                                                                        self.table_edit_buffer
                                                                            .trim()
                                                                    )
                                                                    .and_then(to_jiff)
                                                                    .unwrap_or_else(|| to_jiff(time::OffsetDateTime::now_utc().date()).unwrap()),
                                                                )
                                                                .id_salt("activity-finish")
                                                                // See the `activity-start`
                                                                // picker: suppress the emoji
                                                                // calendar icon egui_extras 0.38
                                                                // draws, which is not in Cadence's
                                                                // font stack.
                                                                .show_icon(false),
                                                            )
                                                            .changed()
                                                        {
                                                            // DatePickerButton updates the buffer
                                                        }
                                                        // Use shared commit handler
                                                        let activity_id = activity.id;
                                                        let original_finish = activity.actual_finish;
                                                        let committed = self.commit_inline_edit(ui, index, |value| {
                                                            if let Some(date) = parse_date(value) {
                                                                if original_finish != Some(date) {
                                                                    pending_actual_finish = Some((activity_id, date));
                                                                }
                                                                Ok(())
                                                            } else if !value.is_empty() {
                                                                Err("Invalid date format (use YYYY-MM-DD)".to_string())
                                                            } else {
                                                                Ok(())
                                                            }
                                                        });
                                                        // On Escape, restore original value
                                                        if !committed && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                                            self.table_edit_buffer = original_finish.map(|d| d.to_string()).unwrap_or_default();
                                                        }
                                                    } else {
                                                        if ui
                                                            .add_sized(
                                                                [widths[col], row_height],
                                                                egui::Label::new(
                                                                    egui::RichText::new(
                                                                        result
                                                                            .scheduled_finish
                                                                            .to_string(),
                                                                    )
                                                                    .monospace(),
                                                                ),
                                                            )
                                                            .double_clicked()
                                                        {
                                                            self.table_editing_cell =
                                                                Some((index, SortKey::Finish));
                                                            self.table_edit_buffer =
                                                                activity
                                                                    .actual_finish
                                                                    .map(|d| d.to_string())
                                                                    .unwrap_or_default();
                                                            self.table_edit_validation = None;
                                                        }
                                                    }
                                                }
                                                Some(SortKey::Progress) => {
                                                    let is_editing = self.table_editing_cell
                                                        == Some((index, SortKey::Progress));
                                                    if is_editing {
                                                        let response = ui.add_sized(
                                                            [widths[col], row_height],
                                                            egui::TextEdit::singleline(
                                                                &mut self.table_edit_buffer,
                                                            )
                                                            .desired_width(widths[col]),
                                                        );
                                                        response.request_focus();
                                                        // Show validation error if any
                                                        if let Some(ref error) = self.table_edit_validation {
                                                            ui.colored_label(ui.visuals().error_fg_color, error);
                                                        }
                                                        // Use shared commit handler
                                                        let activity_id = activity.id;
                                                        let original_progress = activity.percent_complete.map(|p| p / 100).unwrap_or(0);
                                                        let committed = self.commit_inline_edit(ui, index, |value| {
                                                            if let Ok(percent) = value.trim().parse::<i64>() {
                                                                if (0..=100).contains(&percent) {
                                                                    if percent != original_progress {
                                                                        pending_progress = Some((activity_id, percent));
                                                                    }
                                                                    Ok(())
                                                                } else {
                                                                    Err("Progress must be between 0 and 100".to_string())
                                                                }
                                                            } else {
                                                                Err("Invalid progress format".to_string())
                                                            }
                                                        });
                                                        // On Escape, restore original value
                                                        if !committed && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                                            self.table_edit_buffer = original_progress.to_string();
                                                        }
                                                    } else {
                                                        let percent_text = activity
                                                            .percent_complete
                                                            .map(|p| format!("{}%", p / 100))
                                                            .unwrap_or_else(|| "0%".to_string());
                                                        if ui
                                                            .add_sized(
                                                                [widths[col], row_height],
                                                                egui::Label::new(
                                                                    egui::RichText::new(percent_text)
                                                                        .monospace(),
                                                                ),
                                                            )
                                                            .double_clicked()
                                                        {
                                                            self.table_editing_cell =
                                                                Some((index, SortKey::Progress));
                                                            self.table_edit_buffer = activity
                                                                .percent_complete
                                                                .map(|p| (p / 100).to_string())
                                                                .unwrap_or_else(|| "0".to_string());
                                                            self.table_edit_validation = None;
                                                        }
                                                    }
                                                }
                                                Some(SortKey::Float) => {
                                                    ui.add_sized(
                                                        [widths[col], row_height],
                                                        egui::Label::new(
                                                            egui::RichText::new(
                                                                result.total_float.to_string(),
                                                            )
                                                            .monospace(),
                                                        ),
                                                    );
                                                }
                                                Some(SortKey::Critical) => {
                                                    ui.add_sized(
                                                        [widths[col], row_height],
                                                        egui::Label::new(if result.critical {
                                                            "Yes"
                                                        } else {
                                                            "No"
                                                        }),
                                                    );
                                                }
                                            }
                                        }
                                        if row_clicked {
                                            clicked_activity = Some(activity.id);
                                        }
                                    });
                                }
                            });
                        }
                    }
                });
                if let Some(node) = toggle_wbs {
                    self.toggle_wbs_collapse(node);
                }
                if clear_filter_requested {
                    self.table_filter_buffer.clear();
                    self.table_critical_only = false;
                    self.refresh_table_rows("", false);
                }
                if create_activity_requested {
                    // F-03: apply the name typed into the empty-state card
                    // before the first activity is created, so the document
                    // the user saves carries the name they chose.
                    let draft = std::mem::take(&mut self.empty_project_name_buffer);
                    self.rename_project(draft);
                    self.create_activity();
                }
                if import_requested {
                    self.show_import_dialog = true;
                }
                if demo_requested {
                    self.empty_project_name_buffer.clear();
                    self.open_demo_project();
                }
                // Apply the inline-edit commits collected by the table closure.
                if let Some((id, name)) = pending_rename {
                    let _ = self.stack.execute(
                        &mut self.project,
                        Box::new(cadence_commands::RenameActivity { id, name }),
                    );
                    self.recompute();
                }
                if let Some((id, duration)) = pending_duration {
                    let _ = self.stack.execute(
                        &mut self.project,
                        Box::new(cadence_commands::SetActivityDuration { id, duration }),
                    );
                    self.recompute();
                }
                if let Some((id, percent)) = pending_progress {
                    let _ = self.stack.execute(
                        &mut self.project,
                        Box::new(cadence_commands::SetActivityProgress {
                            id,
                            percent_complete: Some(percent * 100), // basis points
                        }),
                    );
                    self.recompute();
                }
                if let Some((id, remaining_duration)) = pending_remaining_duration {
                    let _ = self.stack.execute(
                        &mut self.project,
                        Box::new(cadence_commands::SetActivityRemainingDuration {
                            id,
                            remaining_duration,
                        }),
                    );
                    self.recompute();
                }
                if let Some((id, date)) = pending_actual_start {
                    let _ = self.stack.execute(
                        &mut self.project,
                        Box::new(cadence_commands::SetActivityActualDates {
                            id,
                            actual_start: Some(date),
                            actual_finish: None,
                        }),
                    );
                    self.recompute();
                }
                if let Some((id, date)) = pending_actual_finish {
                    let _ = self.stack.execute(
                        &mut self.project,
                        Box::new(cadence_commands::SetActivityActualDates {
                            id,
                            actual_start: None,
                            actual_finish: Some(date),
                        }),
                    );
                    self.recompute();
                }
                if let Some(key) = header_clicked {
                    if self.sort_key == key {
                        self.sort_ascending = !self.sort_ascending;
                    } else {
                        self.sort_key = key;
                        self.sort_ascending = true;
                    }
                    self.refresh_sorted();
                    self.refresh_table_rows(&filter_text, critical_only);
                }
                if return_to_wbs_requested {
                    self.return_to_wbs_order();
                    self.refresh_table_rows(&filter_text, critical_only);
                }
                if let Some(id) = clicked_activity {
                    // S2-5: plain click selects one row (and drops the extra
                    // selection); ctrl/cmd-click toggles a row; shift-click
                    // selects the range from the anchor row. The modifiers are
                    // frame state, so they are read here once, not per row.
                    let (command_held, shift_held) = ui
                        .ctx()
                        .input(|input| (input.modifiers.command, input.modifiers.shift));
                    if shift_held {
                        self.select_range(id);
                    } else if command_held {
                        self.toggle_multi_select(id);
                    } else {
                        self.multi_selected.clear();
                        self.select(id);
                    }
                }
                if let Some((id, action)) = context_menu_activity {
                    match action {
                        "new_below" => {
                            let new_id = self.project.next_activity_id();
                            let command =
                                cadence_commands::CreateActivity::new(new_id, "New activity", 1);
                            if self
                                .stack
                                .execute(&mut self.project, Box::new(command))
                                .is_ok()
                            {
                                self.recompute();
                                self.select(new_id);
                                self.scroll_to_selection = true;
                                self.set_status("Activity created.");
                            }
                        }
                        "duplicate" => {
                            if let Some(original) = self.project.activity(id).cloned() {
                                let new_id = self.project.next_activity_id();
                                let command = cadence_commands::CreateActivity::new(
                                    new_id,
                                    format!("{} (copy)", original.name),
                                    original.original_duration,
                                );
                                if self
                                    .stack
                                    .execute(&mut self.project, Box::new(command))
                                    .is_ok()
                                {
                                    self.recompute();
                                    self.select(new_id);
                                    self.scroll_to_selection = true;
                                    self.set_status("Activity duplicated.");
                                }
                            }
                        }
                        "show_in_gantt" => {
                            self.select(id);
                            self.view_mode = ViewMode::Gantt;
                            self.scroll_to_selection = true;
                        }
                        "add_to_selection" => {
                            // Grows the multi-selection without dropping the
                            // anchor row, the pointer-free twin of ctrl-click.
                            self.toggle_multi_select(id);
                        }
                        "delete" => {
                            self.select(id);
                            self.confirm_delete_activity = true;
                        }
                        _ => {}
                    }
                }
                self.scroll_to_selection = false;
            }
            ViewMode::Gantt => {
                let mut gantt_changed = false;
                let mut selected_id = self.selected;

                // ─── GANTT TOOLBAR ───
                // A view-scoped toolbar for Gantt-specific controls (GUI-007:
                // longest path / driving chain toggle). Rendered as a top panel
                // so it never borrows `self` inside the central Gantt panel.
                let palette = design::palette(self.variant);
                egui::Panel::top("gantt_toolbar")
                    .frame(
                        egui::Frame::new()
                            .fill(palette.panel)
                            .corner_radius(self.design_tokens().panel_radius),
                    )
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 12.0;
                            let driving_response = ui
                                .checkbox(
                                    &mut self.show_driving_chain,
                                    "Show driving chain (longest path)",
                                )
                                .on_hover_text(
                                    "Highlight the driving chain from project start to finish.\n\
                                     The driving chain is the sequence of activities that determines\n\
                                     the project duration — distinct from the critical path (zero float).",
                                );
                            if driving_response.changed() {
                                // Persist the preference to global settings.
                                self.settings.global.show_driving_chain =
                                    self.show_driving_chain;
                                let _ =
                                    cadence_core::settings::save_global_settings(
                                        &self.settings.global,
                                    );
                                self.set_status(if self.show_driving_chain {
                                    "Driving chain shown."
                                } else {
                                    "Driving chain hidden."
                                });
                            }
                            // Show whether critical path is also visible (driving
                            // chain activities that are also on the critical path
                            // are highlighted with the critical colour).
                            if self.show_driving_chain {
                                ui.label(
                                    egui::RichText::new("Critical path activities are red; driving chain uses the accent.")
                                        .small()
                                        .weak(),
                                );
                            }
                            ui.separator();
                            // Zoom readout (moved from the old toolbar).
                            let zoom_pct = (self.pixels_per_day / 14.0 * 100.0).round() as i32;
                            ui.label(
                                egui::RichText::new(format!("Zoom: {zoom_pct}%"))
                                    .small()
                                    .weak(),
                            );
                        });
                    });

                egui::Panel::right("gantt_inspector")
                    .default_size(260.0)
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.heading("Inspector");
                                if let Some(id) = selected_id {
                                    if let Some(activity) = self.project.activity(id) {
                                        ui.label(
                                            egui::RichText::new(format!("Activity {}", id))
                                                .monospace(),
                                        );
                                        ui.label("Name");
                                        ui.label(&activity.name);
                                        ui.label(format!(
                                            "Duration: {} days",
                                            activity.original_duration
                                        ));
                                        let start = self
                                            .schedule
                                            .as_ref()
                                            .ok()
                                            .and_then(|s| s.activity(id))
                                            .map(|r| r.scheduled_start.to_string())
                                            .unwrap_or_else(|| "-".to_string());
                                        ui.label(format!("Start: {}", start));
                                        let finish = self
                                            .schedule
                                            .as_ref()
                                            .ok()
                                            .and_then(|s| s.activity(id))
                                            .map(|r| r.scheduled_finish.to_string())
                                            .unwrap_or_else(|| "-".to_string());
                                        ui.label(format!("Finish: {}", finish));
                                        let critical = self
                                            .schedule
                                            .as_ref()
                                            .ok()
                                            .and_then(|s| s.activity(id))
                                            .map(|r| r.critical)
                                            .unwrap_or(false);
                                        ui.label(if critical {
                                            "Critical: Yes"
                                        } else {
                                            "Critical: No"
                                        });
                                        if ui.button("Delete activity").clicked() {
                                            self.confirm_delete_activity = true;
                                        }
                                    }
                                } else {
                                    ui.label(
                                        egui::RichText::new(
                                            "No activity selected. Click a bar, or choose a \
                                             row in the Table view.",
                                        )
                                        .weak()
                                        .small(),
                                    );
                                }
                            });
                    });
                let gantt_activities: Vec<Activity> = self
                    .sorted_cache
                    .iter()
                    .filter(|activity| self.wbs_visible(activity))
                    .cloned()
                    .collect();
                let gantt_status_date =
                    parse_optional_date(self.status_date_buffer.trim()).flatten();
                egui::CentralPanel::default().show(ui, |ui| {
                    if gantt_activities.is_empty() {
                        ui.add_space(8.0);
                        ui.vertical_centered(|ui| {
                            ui.add_space(16.0);
                            ui.label(
                                egui::RichText::new("No activities yet.")
                                    .heading()
                                    .color(design::palette(self.variant).text_muted),
                            );
                            ui.add_space(8.0);
                            ui.label(
                                egui::RichText::new(
                                    "Create your first activity to start planning.",
                                )
                                .weak()
                                .small(),
                            );
                            ui.add_space(16.0);
                            if ui
                                .button(egui::RichText::new("+  Create activity").size(14.0))
                                .clicked()
                            {
                                self.create_activity();
                            }
                        });
                    } else {
                        let px = self.pixels_per_day;
                        gantt_changed = render_gantt(
                            ui,
                            &mut self.project,
                            &mut self.schedule,
                            &mut self.stack,
                            &mut self.drag_start,
                            &mut self.status_message,
                            &gantt_activities,
                            px,
                            &mut self.pixels_per_day,
                            &mut self.drag_link_type_index,
                            &mut self.gantt_drag,
                            gantt_status_date,
                            self.variant,
                            selected_id,
                            &mut selected_id,
                            self.show_driving_chain,
                        );
                    }
                });
                if selected_id != self.selected {
                    if let Some(id) = selected_id {
                        self.select(id);
                    }
                }
                if gantt_changed {
                    self.recompute();
                }
            }
            ViewMode::Resources => {
                egui::Panel::right("resource_inspector")
                    .default_size(300.0)
                    .show(ui, |ui| {
                        ui.heading("Resource");
                        let resource_name_label = ui.label("Name");
                        ui.text_edit_singleline(&mut self.resource_name_buffer)
                            .labelled_by(resource_name_label.id);
                        let resource_kind_label = ui.label("Kind");
                        ComboBox::from_id_salt("resource_kind")
                            .selected_text(RESOURCE_KIND_LABELS[self.resource_kind_index])
                            .show_ui(ui, |ui| {
                                for (index, label) in RESOURCE_KIND_LABELS.iter().enumerate() {
                                    ui.selectable_value(
                                        &mut self.resource_kind_index,
                                        index,
                                        *label,
                                    );
                                }
                            })
                            .response
                            .labelled_by(resource_kind_label.id);
                        let cap_label = ui.label("Capacity (units per working day)");
                        ui.text_edit_singleline(&mut self.resource_capacity_buffer)
                            .labelled_by(cap_label.id);
                        let rate_label = ui.label("Cost rate per unit (per working day)");
                        ui.text_edit_singleline(&mut self.resource_cost_rate_buffer)
                            .labelled_by(rate_label.id);

                        // Time-phased rate table: dated rows billed from each
                        // effective date; the flat rate above covers earlier
                        // days. Committed as one undoable command.
                        ui.separator();
                        ui.heading("Rate table (time-phased)");
                        let mut remove_period: Option<usize> = None;
                        for (index, (date_text, rate_text)) in
                            self.rate_period_buffers.iter_mut().enumerate()
                        {
                            ui.horizontal(|ui| {
                                ui.label(format!("{}. ", index + 1));
                                let date_label = ui.label("From");
                                ui.text_edit_singleline(date_text)
                                    .labelled_by(date_label.id);
                                ui.label("Rate");
                                ui.text_edit_singleline(rate_text)
                                    .labelled_by(rate_label.id);
                                if ui
                                    .button(egui_phosphor::regular::TRASH.to_string())
                                    .on_hover_text(format!("Remove rate period {}", index + 1))
                                    .clicked()
                                {
                                    remove_period = Some(index);
                                }
                            });
                        }
                        if let Some(index) = remove_period {
                            self.rate_period_buffers.remove(index);
                        }
                        if ui.button("Add rate period").clicked() {
                            self.rate_period_buffers
                                .push((String::new(), "0".to_string()));
                        }
                        if self.selected_resource.is_some()
                            && ui.button("Apply rate table").clicked()
                        {
                            self.apply_rate_periods();
                        }

                        if ui.button("Add resource").clicked() {
                            self.create_resource();
                        }
                        if self.selected_resource.is_some() {
                            if ui.button("Apply changes").clicked() {
                                self.apply_resource_edits();
                            }
                            if ui.button("Delete resource").clicked() {
                                self.pending_delete_resource_id = self.selected_resource;
                                self.confirm_delete_resource = true;
                            }
                        }

                        ui.separator();
                        ui.heading("Leveling");
                        if ui.button("Preview leveling").clicked() {
                            self.preview_leveling();
                        }
                        if ui.button("Apply leveled dates").clicked() {
                            self.confirm_leveling = true;
                        }
                        if let Some(report) = &self.leveling_report {
                            ui.label(report);
                        }
                    });

                let schedule = self.schedule.clone();
                // S2-11: the conflicts and the day histogram are cached against
                // the edit version in `recompute`; the view only clones the
                // shared handles here, so a 10,000-activity programme does not
                // rescan its assignments every frame.
                let conflicts = self.conflicts_cache.clone();
                let histogram = self.histogram_cache.clone();
                let resources = self.project.resources.clone();
                let activities = self.sorted().to_vec();
                let selected_resource = self.selected_resource;

                egui::CentralPanel::default().show(ui, |ui| match schedule {
                    Err(error) => {
                        ui.colored_label(
                            design::palette(self.variant).critical,
                            format!("Schedule error: {error}"),
                        );
                    }
                    Ok(schedule) => {
                        ui.heading("Resource dictionary");
                        if resources.is_empty() {
                            ui.vertical_centered(|ui| {
                                ui.add_space(16.0);
                                ui.label(
                                    egui::RichText::new("No resources yet.")
                                        .heading()
                                        .color(design::palette(self.variant).text_muted),
                                );
                                ui.add_space(8.0);
                                ui.label(
                                    egui::RichText::new("Create a resource to assign work.")
                                        .weak()
                                        .small(),
                                );
                                ui.add_space(16.0);
                                if ui
                                    .button(egui::RichText::new("+  Create resource").size(14.0))
                                    .clicked()
                                {
                                    self.create_resource();
                                }
                            });
                        } else {
                            ui.label("Add resources in the panel on the right.");
                        }
                        Grid::new("resource_rows")
                            .striped(true)
                            .spacing([12.0, 4.0])
                            .show(ui, |ui| {
                                ui.label("Name");
                                ui.label("Kind");
                                ui.label("Capacity");
                                ui.label("Assigned");
                                ui.label("Over-allocated days");
                                ui.end_row();

                                for resource in &resources {
                                    let selected = selected_resource == Some(resource.id);
                                    if ui.selectable_label(selected, &resource.name).clicked() {
                                        self.select_resource(resource.id);
                                    }
                                    ui.label(
                                        RESOURCE_KIND_LABELS[resource_kind_index(resource.kind)],
                                    );
                                    ui.label(
                                        egui::RichText::new(resource.capacity.to_string())
                                            .monospace(),
                                    );
                                    let assigned = activities
                                        .iter()
                                        .filter(|activity| {
                                            activity.resources.contains(&resource.id)
                                        })
                                        .count();
                                    ui.label(egui::RichText::new(assigned.to_string()).monospace());
                                    let over = conflicts
                                        .iter()
                                        .filter(|conflict| conflict.resource_id == resource.id)
                                        .count();
                                    if over == 0 {
                                        ui.label(egui::RichText::new("0").monospace());
                                    } else {
                                        ui.colored_label(
                                            design::palette(self.variant).critical,
                                            egui::RichText::new(over.to_string()).monospace(),
                                        );
                                    }
                                    ui.end_row();
                                }
                            });

                        ui.separator();
                        ui.heading("Usage");
                        if let Some(id) = selected_resource {
                            let usage = resource_day_usage(&histogram, id);
                            if usage.is_empty() {
                                ui.label(
                                    "This resource is not assigned to any scheduled activity.",
                                );
                            } else {
                                let capacity = self
                                    .project
                                    .resource(id)
                                    .map(|resource| resource.capacity)
                                    .unwrap_or(1);
                                let capacity_units = capacity.saturating_mul(FULL_UNITS);
                                ScrollArea::vertical()
                                    .id_salt("resource_usage")
                                    .max_height(160.0)
                                    .show(ui, |ui| {
                                        Grid::new("resource_usage_rows")
                                            .striped(true)
                                            .spacing([12.0, 4.0])
                                            .show(ui, |ui| {
                                                for (date, units) in usage {
                                                    ui.label(
                                                        egui::RichText::new(date.to_string())
                                                            .monospace(),
                                                    );
                                                    let text_str = format!(
                                                        "{:.2} / {capacity}",
                                                        units as f64 / FULL_UNITS as f64
                                                    );
                                                    let text =
                                                        egui::RichText::new(text_str).monospace();
                                                    if units > capacity_units {
                                                        ui.colored_label(
                                                            design::palette(self.variant).critical,
                                                            text,
                                                        );
                                                    } else {
                                                        ui.label(text);
                                                    }
                                                    ui.end_row();
                                                }
                                            });
                                    });
                            }
                        } else {
                            ui.label("Select a resource to see its daily usage.");
                        }

                        ui.separator();
                        ui.heading("Assignments");
                        if let Some(id) = selected_resource {
                            ui.label(format!(
                                "Toggle '{}' on an activity to assign or remove it.",
                                self.project
                                    .resource(id)
                                    .map(|resource| resource.name.clone())
                                    .unwrap_or_default()
                            ));
                            Grid::new("assignment_rows")
                                .striped(true)
                                .spacing([12.0, 4.0])
                                .show(ui, |ui| {
                                    for activity in &activities {
                                        let assigned = activity.resources.contains(&id);
                                        if ui.selectable_label(assigned, &activity.name).clicked() {
                                            self.selected = Some(activity.id);
                                            self.select(activity.id);
                                            self.toggle_assignment(id);
                                        }
                                        ui.label(
                                            egui::RichText::new(
                                                activity.original_duration.to_string(),
                                            )
                                            .monospace(),
                                        );
                                        ui.label(
                                            egui::RichText::new(
                                                activity.original_duration.to_string(),
                                            )
                                            .monospace(),
                                        );
                                        let current_units = activity.units_for(id);
                                        let current_text =
                                            format!("{:.2}", current_units as f64 / 100.0);
                                        let mut pending_units = None;
                                        let mut bad_units = false;
                                        // Assigned unconditionally inside the
                                        // block below, so it is declared
                                        // without an initializer.
                                        let field_focused;
                                        {
                                            let entry = self
                                                .assignment_units_buffers
                                                .entry((activity.id, id))
                                                .or_insert_with(|| current_text.clone());
                                            let response = ui.add(
                                                egui::TextEdit::singleline(entry)
                                                    .desired_width(56.0)
                                                    .hint_text("100.00"),
                                            );
                                            field_focused = response.has_focus();
                                            if response.lost_focus() {
                                                if let Ok(percent) = entry.trim().parse::<f64>() {
                                                    let units = ((percent * 100.0).round() as i64)
                                                        .max(1)
                                                        as u32;
                                                    if assigned && units != current_units {
                                                        pending_units =
                                                            Some((activity.id, id, units));
                                                    }
                                                } else {
                                                    bad_units = true;
                                                }
                                            }
                                        }
                                        if bad_units {
                                            self.set_status("Assignment units must be a number.");
                                        }
                                        // Inline validation error below the field (GUI-008).
                                        if bad_units {
                                            let palette = design::palette(self.variant);
                                            ui.label(
                                                egui::RichText::new(
                                                    "Must be a number (e.g. 100.00)",
                                                )
                                                .small()
                                                .color(palette.critical),
                                            );
                                        }
                                        // The buffer borrow has ended, so the
                                        // project may be mutated and repainted.
                                        if let Some((activity_id, resource_id, units)) =
                                            pending_units
                                        {
                                            match self.stack.execute(
                                                &mut self.project,
                                                Box::new(SetAssignmentUnits {
                                                    activity_id,
                                                    resource_id,
                                                    units,
                                                }),
                                            ) {
                                                Ok(()) => {
                                                    self.status_message = None;
                                                    self.recompute();
                                                }
                                                Err(error) => {
                                                    self.set_status(error);
                                                }
                                            }
                                        }
                                        // Only resync the buffer from the model
                                        // when the field is not being edited, so
                                        // the value the user types survives to the
                                        // next frame and the command can fire.
                                        if !field_focused {
                                            let shown_units = self
                                                .project
                                                .activity(activity.id)
                                                .map(|activity| activity.units_for(id))
                                                .unwrap_or(FULL_UNITS);
                                            if let Some(entry) = self
                                                .assignment_units_buffers
                                                .get_mut(&(activity.id, id))
                                            {
                                                let model_text =
                                                    format!("{:.2}", shown_units as f64 / 100.0);
                                                if *entry != model_text {
                                                    *entry = model_text;
                                                }
                                            }
                                        }
                                        if let Some(result) = schedule.activity(activity.id) {
                                            ui.label(
                                                egui::RichText::new(
                                                    result.scheduled_start.to_string(),
                                                )
                                                .monospace(),
                                            );
                                            ui.label(
                                                egui::RichText::new(
                                                    result.scheduled_finish.to_string(),
                                                )
                                                .monospace(),
                                            );
                                        } else {
                                            ui.label("-");
                                            ui.label("-");
                                        }
                                        ui.end_row();
                                    }
                                });
                        } else {
                            ui.label("Select a resource to assign it to activities.");
                        }
                    }
                });
            }
            ViewMode::Baselines => {
                let mut status_date: Option<Date> = None;
                egui::Panel::right("baseline_inspector")
                    .default_size(300.0)
                    .show(ui, |ui| {
                        ui.heading("Baselines");
                        let baseline_label = ui.label("Name for the new baseline");
                        ui.text_edit_singleline(&mut self.baseline_name_buffer)
                            .labelled_by(baseline_label.id);
                        if ui.button("Capture baseline").clicked() {
                            self.capture_baseline_now();
                        }

                        ui.separator();
                        let baselines = self.project.baselines.clone();
                        if baselines.is_empty() {
                            ui.add_space(8.0);
                            ui.vertical_centered(|ui| {
                                ui.add_space(16.0);
                                ui.label(
                                    egui::RichText::new("No baselines captured yet.")
                                        .heading()
                                        .color(design::palette(self.variant).text_muted),
                                );
                                ui.add_space(8.0);
                                ui.label(
                                    egui::RichText::new(
                                        "Capture the current schedule as a baseline to compare against.",
                                    )
                                    .weak()
                                    .small(),
                                );
                                ui.add_space(16.0);
                                if ui
                                    .button(egui::RichText::new("Capture baseline").size(14.0))
                                    .clicked()
                                {
                                    self.capture_baseline_now();
                                }
                            });
                        }
                        for baseline in &baselines {
                            let selected = self.selected_baseline == Some(baseline.id);
                            let label = format!("{} — {}", baseline.name, baseline.created_at);
                            if ui
                                .selectable_label(selected, egui::RichText::new(label).monospace())
                                .clicked()
                            {
                                self.selected_baseline = Some(baseline.id);
                            }
                        }
                        let has_selection = self.selected_baseline.is_some();
                        if ui
                            .add_enabled(has_selection, egui::Button::new("Delete baseline"))
                            .clicked()
                        {
                            self.pending_delete_baseline_id = self.selected_baseline;
                            self.confirm_delete_baseline = true;
                        }

                        ui.separator();
                        ui.heading("Earned value");
                        status_date = date_field(
                            ui,
                            self.variant,
                            "Status date (YYYY-MM-DD)",
                            &mut self.status_date_buffer,
                        );
                    });

                let baselines = self.project.baselines.clone();
                let selected_baseline = self
                    .selected_baseline
                    .and_then(|id| baselines.iter().find(|baseline| baseline.id == id).cloned());
                let metrics = status_date.map(|status_date| {
                    evm_metrics(&self.project, selected_baseline.as_ref(), status_date)
                });
                let variance = match (&self.schedule, &selected_baseline) {
                    (Ok(schedule), Some(baseline)) => {
                        Some(variance_rows(&self.project, schedule, baseline))
                    }
                    _ => None,
                };

                egui::CentralPanel::default().show(ui, |ui| {
                    ui.heading("Earned value");
                    match &metrics {
                        None => {
                            ui.colored_label(
                                design::palette(self.variant).critical,
                                "Status date must be written as YYYY-MM-DD",
                            );
                        }
                        Some(metrics) => {
                            Grid::new("evm_rows")
                                .striped(true)
                                .spacing([16.0, 4.0])
                                .show(ui, |ui| {
                                    for (label, value) in [
                                        (
                                            "Budget at completion",
                                            format_money(metrics.budget_at_completion),
                                        ),
                                        ("Planned value", format_money(metrics.planned_value)),
                                        ("Earned value", format_money(metrics.earned_value)),
                                        ("Actual cost", format_money(metrics.actual_cost)),
                                        (
                                            "Schedule variance",
                                            format_money(metrics.schedule_variance),
                                        ),
                                        ("Cost variance", format_money(metrics.cost_variance)),
                                        (
                                            "Schedule performance index",
                                            format_index(metrics.schedule_performance_index),
                                        ),
                                        (
                                            "Cost performance index",
                                            format_index(metrics.cost_performance_index),
                                        ),
                                    ] {
                                        ui.label(label);
                                        ui.label(egui::RichText::new(value).monospace());
                                        ui.end_row();
                                    }
                                });
                        }
                    }

                    ui.separator();
                    ui.heading("Variance against the selected baseline");
                    match &variance {
                        None => {
                            ui.label("Capture or select a baseline to compare against.");
                        }
                        Some(rows) => {
                            ui.label(
                                "Variances are whole calendar days; a positive value is later or longer than planned.",
                            );
                            ScrollArea::vertical()
                                .id_salt("variance_rows")
                                .show(ui, |ui| {
                                    Grid::new("variance_grid")
                                        .striped(true)
                                        .spacing([12.0, 4.0])
                                        .show(ui, |ui| {
                                            for header in [
                                                "Activity", "Start", "Base start", "ΔStart",
                                                "Finish", "Base finish", "ΔFinish", "Dur",
                                                "Base dur", "ΔDur",
                                            ] {
                                                ui.label(header);
                                            }
                                            ui.end_row();

                                            for row in rows {
                                                let selected = self.selected == Some(row.activity);
                                                let name = format!("{}  {}", row.activity, row.name);
                                                if ui.selectable_label(selected, name).clicked() {
                                                    self.selected = Some(row.activity);
                                                }
                                                ui.label(egui::RichText::new(date_text(row.current_start)).monospace());
                                                ui.label(egui::RichText::new(date_text(row.baseline_start)).monospace());
                                                ui.colored_label(
                                                    design::variance_color(row.start_variance(), self.variant),
                                                    egui::RichText::new(variance_text(row.start_variance())).monospace(),
                                                );
                                                ui.label(egui::RichText::new(date_text(row.current_finish)).monospace());
                                                ui.label(egui::RichText::new(date_text(row.baseline_finish)).monospace());
                                                ui.colored_label(
                                                    design::variance_color(row.finish_variance(), self.variant),
                                                    egui::RichText::new(variance_text(row.finish_variance())).monospace(),
                                                );
                                                let duration_variance = row.duration_variance();
                                                ui.label(egui::RichText::new(row.current_duration.to_string()).monospace());
                                                ui.label(egui::RichText::new(row.baseline_duration.to_string()).monospace());
                                                ui.colored_label(
                                                    design::variance_color(
                                                        Some(duration_variance),
                                                        self.variant,
                                                    ),
                                                    egui::RichText::new(variance_text(Some(duration_variance))).monospace(),
                                                );
                                                ui.end_row();
                                            }
                                        });
                                });
                        }
                    }
                });
            }
            ViewMode::Calendars => {
                egui::Panel::right("calendar_inspector")
                    .default_size(300.0)
                    .show(ui, |ui| {
                        ui.heading("Calendars");
                        let cal_name_label = ui.label("Name");
                        ui.text_edit_singleline(&mut self.calendar_name_buffer)
                            .labelled_by(cal_name_label.id);
                        ui.label("Working days");
                        ui.horizontal_wrapped(|ui| {
                            for (index, label) in ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
                                .iter()
                                .enumerate()
                            {
                                ui.checkbox(&mut self.calendar_weekdays[index], *label);
                            }
                        });
                        let hol_label = ui.label("Holidays (comma-separated YYYY-MM-DD)");
                        ui.text_edit_singleline(&mut self.calendar_holidays_buffer)
                            .labelled_by(hol_label.id);

                        if ui.button("Add calendar").clicked() {
                            self.create_calendar();
                        }
                        if self.selected_calendar.is_some() {
                            if ui.button("Apply changes").clicked() {
                                self.apply_calendar_edits();
                            }
                            if ui.button("Delete calendar").clicked() {
                                self.confirm_delete_calendar = true;
                            }
                        }
                        ui.label(
                            "A calendar cannot be deleted while an activity uses it; \
                             holidays and working days can be changed at any time.",
                        );
                    });

                let calendars = self.project.calendars.calendars().to_vec();
                let selected = self.selected_calendar;
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.heading("Named calendars");
                    if calendars.is_empty() {
                        ui.vertical_centered(|ui| {
                            ui.add_space(16.0);
                            ui.label(
                                egui::RichText::new("No named calendars yet.")
                                    .heading()
                                    .color(design::palette(self.variant).text_muted),
                            );
                            ui.add_space(8.0);
                            ui.label(
                                egui::RichText::new("Add a calendar to customise working days for specific activities.")
                                    .weak()
                                    .small(),
                            );
                            ui.add_space(16.0);
                            if ui
                                .button(egui::RichText::new("+  Add calendar").size(14.0))
                                .clicked()
                            {
                                self.create_calendar();
                            }
                        });
                    }
                    Grid::new("calendar_rows")
                        .striped(true)
                        .spacing([12.0, 4.0])
                        .show(ui, |ui| {
                            for header in ["Calendar", "Working days", "Holidays", "Activities"] {
                                ui.label(header);
                            }
                            ui.end_row();

                            for named in &calendars {
                                if ui
                                    .selectable_label(selected == Some(named.id), &named.name)
                                    .clicked()
                                {
                                    self.select_calendar(named.id);
                                }
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{}/7",
                                        named.calendar.working_days_per_week()
                                    ))
                                    .monospace(),
                                );
                                ui.label(
                                    egui::RichText::new(
                                        named.calendar.holidays().len().to_string(),
                                    )
                                    .monospace(),
                                );
                                let users = self
                                    .project
                                    .activities
                                    .iter()
                                    .filter(|activity| activity.calendar == Some(named.id))
                                    .count();
                                ui.label(egui::RichText::new(users.to_string()).monospace());
                                ui.end_row();
                            }
                        });

                    ui.separator();
                    if let Some(id) = selected {
                        if let Some(named) = self.project.calendars.named(id) {
                            ui.heading(&named.name);
                            ui.label(format!("Calendar {}", named.id));
                            let holidays = named.calendar.holidays();
                            if holidays.is_empty() {
                                ui.label("No holiday exceptions.");
                            } else {
                                for holiday in holidays {
                                    ui.label(egui::RichText::new(holiday.to_string()).monospace());
                                }
                            }
                        }
                    } else {
                        ui.label("Select a calendar to see its holidays.");
                    }
                });
            }
            ViewMode::Audit => {
                egui::CentralPanel::default().show(ui, |ui| {
                    if self.audit_report.is_none() || self.audit_version != self.edit_version {
                        self.run_audit();
                    }
                    ui.heading("Audit");
                    ui.label(
                        "Schedule-quality checks over the current programme, following \
                         public DCMA and GAO practice. Findings are data, not errors: \
                         fix what matters and re-run.",
                    );
                    ui.add_space(4.0);
                    let mut audit_date: Option<Date> = None;
                    ui.horizontal_wrapped(|ui| {
                        audit_date = date_field(
                            ui,
                            self.variant,
                            "Status date (YYYY-MM-DD, optional)",
                            &mut self.audit_status_buffer,
                        );
                        if ui.button("Run audit").clicked() {
                            match audit_date {
                                Some(status) => {
                                    self.audit_status_applied = Some(status);
                                    self.run_audit();
                                }
                                None => {
                                    if self.audit_status_buffer.trim().is_empty() {
                                        self.audit_status_applied = None;
                                        self.run_audit();
                                    }
                                    // Invalid dates show the inline hint from
                                    // `date_field`; nothing more to do here.
                                }
                            }
                        }
                    });
                    let Some(report) = self.audit_report.clone() else {
                        ui.label(
                            "The programme cannot be scheduled, so there is nothing \
                             to audit; fix the scheduling error shown in the table.",
                        );
                        return;
                    };
                    let mut pass = 0;
                    let mut fail = 0;
                    let mut not_applicable = 0;
                    for check in &report.checks {
                        match check.outcome {
                            CheckOutcome::Pass => pass += 1,
                            CheckOutcome::Fail => fail += 1,
                            CheckOutcome::NotApplicable => not_applicable += 1,
                        }
                    }
                    ui.label(format!(
                        "{pass} pass, {fail} fail, {not_applicable} not applicable"
                    ));
                    ui.separator();
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            for check in &report.checks {
                                let word = match check.outcome {
                                    CheckOutcome::Pass => "pass",
                                    CheckOutcome::Fail => "FAIL",
                                    CheckOutcome::NotApplicable => "not applicable",
                                };
                                ui.horizontal_wrapped(|ui| {
                                    ui.monospace(check.id.code());
                                    ui.label(format!("[{word}]"));
                                    if let Some(measured) = &check.measured {
                                        ui.label(measured);
                                    }
                                });
                                ui.label(&check.summary);
                                if let Some(threshold) = &check.threshold {
                                    ui.label(format!("Threshold: {threshold}"));
                                }
                                for finding in &check.findings {
                                    match finding {
                                        Finding::Activity { id, name, detail } => {
                                            ui.horizontal_wrapped(|ui| {
                                                let label = format!("{name} ({id})");
                                                if ui.selectable_label(false, &label).clicked() {
                                                    self.select(*id);
                                                    self.scroll_to_selection = true;
                                                    self.view_mode = ViewMode::Table;
                                                }
                                                ui.label(detail);
                                            });
                                        }
                                        Finding::Relationship { id, detail } => {
                                            ui.label(format!("Relationship {id}: {detail}"));
                                        }
                                    }
                                }
                                ui.separator();
                            }
                        });
                });
            }
            ViewMode::Lookahead => {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.heading("Lookahead");
                    ui.label(
                        "The rolling short-interval window over the master schedule: \
                         everything scheduled to work in the next few weeks, in start \
                         order. It is a view of the same schedule, never a second \
                         plan.",
                    );
                    ui.add_space(4.0);
                    let mut lookahead_from: Option<Date> = None;
                    ui.horizontal_wrapped(|ui| {
                        lookahead_from = date_field(
                            ui,
                            self.variant,
                            "Window starts (YYYY-MM-DD)",
                            &mut self.lookahead_start_buffer,
                        );
                        ui.label("Length");
                        for (index, weeks) in [2usize, 4, 6, 12].iter().enumerate() {
                            ui.selectable_value(
                                &mut self.lookahead_weeks,
                                index,
                                format!("{weeks} w"),
                            );
                        }
                    });
                    ui.add_space(4.0);
                    let weeks = [2usize, 4, 6, 12][self.lookahead_weeks.min(3)];
                    let Some(from) = lookahead_from else {
                        return;
                    };
                    let Ok(schedule) = self.schedule.clone() else {
                        ui.label(
                            "The programme cannot be scheduled, so there is no \
                             lookahead; fix the scheduling error shown in the table.",
                        );
                        return;
                    };
                    // S2-12: the window is cached against the edit version and
                    // the chosen (start, weeks) pair, so re-rendering the view
                    // — or the O(n²) snapshot comparison below — does not
                    // recompute the window every frame.
                    let entries = if self.lookahead_version == self.edit_version
                        && self.lookahead_window == Some((from, weeks))
                    {
                        self.lookahead_cache.clone().unwrap_or_default()
                    } else {
                        let window = lookahead(&self.project, &schedule, from, weeks as u32);
                        let computed = Arc::new(window);
                        self.lookahead_cache = Some(computed.clone());
                        self.lookahead_version = self.edit_version;
                        self.lookahead_window = Some((from, weeks));
                        computed
                    };
                    let window_end = from
                        .checked_add(time::Duration::weeks(weeks as i64))
                        .unwrap_or(from);
                    ui.label(format!(
                        "{} activities between {from} and {window_end}",
                        entries.len()
                    ));
                    ui.separator();
                    if entries.is_empty() {
                        ui.vertical_centered(|ui| {
                            ui.add_space(16.0);
                            ui.label(
                                egui::RichText::new("Nothing scheduled in this window.")
                                    .heading()
                                    .color(design::palette(self.variant).text_muted),
                            );
                            ui.add_space(8.0);
                            ui.label(
                                egui::RichText::new(
                                    "Move the window or add activities in the Table view.",
                                )
                                .weak()
                                .small(),
                            );
                        });
                        return;
                    }
                    Grid::new("lookahead_rows")
                        .striped(true)
                        .spacing([12.0, 4.0])
                        .show(ui, |ui| {
                            for header in [
                                "Activity", "Start", "Finish", "State", "Owner", "Promised",
                                "Critical",
                            ] {
                                ui.label(header);
                            }
                            ui.end_row();
                            for entry in entries.iter() {
                                let label = format!("{} ({})", entry.name, entry.id);
                                if ui.selectable_label(false, &label).clicked() {
                                    self.select(entry.id);
                                    self.view_mode = ViewMode::Table;
                                }
                                ui.label(entry.scheduled_start.to_string());
                                ui.label(entry.scheduled_finish.to_string());
                                ui.label(if entry.in_progress {
                                    "In progress"
                                } else {
                                    "Upcoming"
                                });
                                ui.label(entry.owner.clone().unwrap_or_else(|| "-".to_string()));
                                let promise = if entry.promised { "Promised" } else { "-" };
                                ui.label(promise);
                                ui.label(if entry.critical { "Yes" } else { "No" });
                                ui.end_row();
                            }
                        });
                    ui.separator();

                    // Publish the current window as a named snapshot so it can
                    // be compared against later windows.
                    ui.heading("Publish snapshot");
                    ui.horizontal_wrapped(|ui| {
                        let snap_label = ui.label("Name");
                        ui.text_edit_singleline(&mut self.lookahead_snapshot_name_buffer)
                            .labelled_by(snap_label.id);
                        if ui.button("Publish").clicked() {
                            let name = self.lookahead_snapshot_name_buffer.trim();
                            if name.is_empty() {
                                self.set_status("Snapshot name must not be empty.");
                            } else {
                                let weeks = [2usize, 4, 6, 12][self.lookahead_weeks.min(3)];
                                let from = parse_date(self.lookahead_start_buffer.trim())
                                    .expect("start date already validated");
                                let command = cadence_commands::CaptureLookaheadSnapshot {
                                    name: name.to_string(),
                                    created_at: today(),
                                    window_start: from,
                                    window_weeks: weeks as u32,
                                };
                                if self
                                    .stack
                                    .execute(&mut self.project, Box::new(command))
                                    .is_ok()
                                {
                                    self.recompute();
                                    self.lookahead_snapshot_name_buffer.clear();
                                    self.set_status("Lookahead snapshot published.");
                                } else {
                                    self.set_status("Cannot publish snapshot.");
                                }
                            }
                        }
                    });

                    ui.separator();
                    ui.heading("Published snapshots");
                    if self.project.lookahead_snapshots.is_empty() {
                        ui.add_space(8.0);
                        ui.label(
                            egui::RichText::new(
                                "No snapshots published yet. Publish the current window above \
                                 to compare it against a later one.",
                            )
                            .weak()
                            .small(),
                        );
                    } else {
                        for snapshot in &self.project.lookahead_snapshots {
                            let selected = self.selected_lookahead_snapshot == Some(snapshot.id);
                            ui.horizontal(|ui| {
                                if ui.selectable_label(selected, &snapshot.name).clicked() {
                                    self.selected_lookahead_snapshot = Some(snapshot.id);
                                }
                                ui.label(format!(
                                    "{} weeks from {}",
                                    snapshot.window_weeks, snapshot.window_start
                                ));
                                ui.label(format!("captured {}", snapshot.created_at));
                            });
                        }
                        let has_snapshot_selection = self.selected_lookahead_snapshot.is_some();
                        if ui
                            .add_enabled(
                                has_snapshot_selection,
                                egui::Button::new("Delete snapshot"),
                            )
                            .clicked()
                        {
                            self.pending_delete_snapshot_id = self.selected_lookahead_snapshot;
                            self.confirm_delete_snapshot = true;
                        }
                        if let Some(snapshot_id) = self.selected_lookahead_snapshot {
                            if let Some(snapshot) = self
                                .project
                                .lookahead_snapshots
                                .iter()
                                .find(|s| s.id == snapshot_id)
                            {
                                ui.separator();
                                ui.heading("Compare with snapshot");
                                ui.label(format!(
                                    "Snapshot '{}' captured {} ({} weeks from {})",
                                    snapshot.name,
                                    snapshot.created_at,
                                    snapshot.window_weeks,
                                    snapshot.window_start,
                                ));
                                let snapshot_entries: Vec<&LookaheadSnapshotEntry> =
                                    snapshot.entries.iter().collect();
                                // Index the current window by activity id, so
                                // the comparison is linear in the snapshot
                                // size rather than O(n²) per frame (S2-12).
                                let current_by_id: BTreeMap<ActivityId, &LookaheadEntry> =
                                    entries.iter().map(|entry| (entry.id, entry)).collect();
                                // Compare by activity id.
                                for entry in &snapshot_entries {
                                    let current = current_by_id.get(&entry.activity_id);
                                    match current {
                                        Some(current) => {
                                            let start_days = (current.scheduled_start
                                                - entry.scheduled_start)
                                                .whole_days();
                                            let finish_days = (current.scheduled_finish
                                                - entry.scheduled_finish)
                                                .whole_days();
                                            ui.horizontal(|ui| {
                                                ui.label(format!(
                                                    "{} ({})",
                                                    entry.name, entry.activity_id
                                                ));
                                                // Each variance carries the shared
                                                // variance colour (delays red,
                                                // recovery green); the signed text
                                                // stays so colour is never the only
                                                // signal.
                                                ui.label(
                                                    egui::RichText::new(format!(
                                                        "start {}d",
                                                        variance_text(Some(start_days))
                                                    ))
                                                    .monospace()
                                                    .color(design::variance_color(
                                                        Some(start_days),
                                                        self.variant,
                                                    )),
                                                );
                                                ui.label(
                                                    egui::RichText::new(format!(
                                                        "finish {}d",
                                                        variance_text(Some(finish_days))
                                                    ))
                                                    .monospace()
                                                    .color(design::variance_color(
                                                        Some(finish_days),
                                                        self.variant,
                                                    )),
                                                );
                                            });
                                        }
                                        None => {
                                            ui.horizontal(|ui| {
                                                ui.label(format!(
                                                    "{} ({}) — no longer in window",
                                                    entry.name, entry.activity_id
                                                ));
                                                ui.label(
                                                    egui::RichText::new("removed")
                                                        .color(design::palette(self.variant).warn),
                                                );
                                            });
                                        }
                                    }
                                }
                                // Precompute the snapshot's activity ids once so the
                                // "new in window" check is O(1) per entry (S2-12).
                                let snapshot_ids: BTreeSet<ActivityId> =
                                    snapshot_entries.iter().map(|s| s.activity_id).collect();
                                for entry in entries.iter() {
                                    let in_snapshot = snapshot_ids.contains(&entry.id);
                                    if !in_snapshot {
                                        ui.horizontal(|ui| {
                                            ui.label(format!(
                                                "{} ({}) — new in window",
                                                entry.name, entry.id
                                            ));
                                            ui.label(
                                                egui::RichText::new("added")
                                                    .color(design::palette(self.variant).ok),
                                            );
                                        });
                                    }
                                }
                                ui.separator();
                                if ui.button("Clear comparison").clicked() {
                                    self.selected_lookahead_snapshot = None;
                                }
                            }
                        }
                    }
                    ui.separator();
                    ui.heading("Location clashes");
                    let clashes = location_clashes(&self.project, &schedule);
                    if clashes.is_empty() {
                        ui.label(
                            "No activities share a location on overlapping days. \
                             Set a location in the inspector to include an activity \
                             in the check.",
                        );
                    } else {
                        let mut jump_to = None;
                        for clash in &clashes {
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new(&clash.location).strong());
                                ui.label(format!("{}", clash.date));
                                if ui
                                    .link(format!("{} ({})", clash.first_name, clash.first))
                                    .clicked()
                                {
                                    jump_to = Some(clash.first);
                                }
                                ui.label("clashes with");
                                if ui
                                    .link(format!("{} ({})", clash.second_name, clash.second))
                                    .clicked()
                                {
                                    jump_to = Some(clash.second);
                                }
                            });
                        }
                        if let Some(id) = jump_to {
                            self.select(id);
                            self.view_mode = ViewMode::Table;
                        }
                    }
                    ui.separator();
                    ui.label(
                        "Select an entry to open the activity in the table. The \
                         window comes from the master schedule, so editing dates \
                         there moves the lookahead too.",
                    );
                });
            }
            ViewMode::Diary => {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.heading("Daily diary");
                    ui.label(
                        "Dated site records linked to the plan: what happened, what \
                         slipped, what needs escalating. Attach a note to an activity \
                         or to a lookahead window so it sits against the work it \
                         concerns.",
                    );
                    let mut diary_date: Option<Date> = None;
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        diary_date = date_field(
                            ui,
                            self.variant,
                            "Date (YYYY-MM-DD)",
                            &mut self.diary_date_buffer,
                        );
                        let diary_activity_label = ui.label("Activity (optional)");
                        let selected_text = if self.diary_activity_buffer.is_empty() {
                            "None".to_string()
                        } else if let Ok(id) = self.diary_activity_buffer.parse::<u64>() {
                            self.project
                                .activity(ActivityId::new(id))
                                .map(|a| format!("{} — {}", id, a.name))
                                .unwrap_or_else(|| self.diary_activity_buffer.clone())
                        } else {
                            self.diary_activity_buffer.clone()
                        };
                        egui::ComboBox::from_id_salt("diary_activity")
                            .selected_text(selected_text)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut self.diary_activity_buffer,
                                    String::new(),
                                    "None",
                                );
                                for activity in &self.project.activities {
                                    ui.selectable_value(
                                        &mut self.diary_activity_buffer,
                                        activity.id.0.to_string(),
                                        format!("{} — {}", activity.id.0, activity.name),
                                    );
                                }
                            })
                            .response
                            .labelled_by(diary_activity_label.id);
                        let diary_window_label = ui.label("Window start (optional)");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.diary_window_buffer)
                                .desired_width(96.0),
                        )
                        .labelled_by(diary_window_label.id);
                    });
                    let diary_note_label = ui.label("Note");
                    ui.add(
                        egui::TextEdit::multiline(&mut self.diary_content_buffer).desired_rows(3),
                    )
                    .labelled_by(diary_note_label.id);
                    if ui.button("Add note").clicked() {
                        let date = diary_date;
                        let activity = if self.diary_activity_buffer.trim().is_empty() {
                            Ok(None)
                        } else {
                            match self.diary_activity_buffer.trim().parse::<u64>() {
                                Ok(id) => {
                                    let id = ActivityId::new(id);
                                    if self.project.activity(id).is_some() {
                                        Ok(Some(id))
                                    } else {
                                        Err(format!(
                                            "Activity {id} no longer exists; pick it again."
                                        ))
                                    }
                                }
                                Err(_) => {
                                    Err("Activity id must be a number, or empty.".to_string())
                                }
                            }
                        };
                        let window = if self.diary_window_buffer.trim().is_empty() {
                            Some(None)
                        } else {
                            parse_date(self.diary_window_buffer.trim()).map(Some)
                        };
                        match (date, activity, window) {
                            (_, Err(message), _) => self.set_status(message),
                            (Some(date), Ok(activity), Some(lookahead_window_start)) => {
                                let command = cadence_commands::CreateDailyNote {
                                    date,
                                    content: self.diary_content_buffer.clone(),
                                    activity_id: activity,
                                    lookahead_window_start,
                                };
                                match self.stack.execute(&mut self.project, Box::new(command)) {
                                    Ok(()) => {
                                        self.recompute();
                                        self.diary_content_buffer.clear();
                                        self.set_status("Diary note added.");
                                    }
                                    Err(error) => self.set_status(error),
                                }
                            }
                            _ => {
                                self.set_status(
                                    "The date (and window start, if given) must be YYYY-MM-DD.",
                                );
                            }
                        }
                    }
                    ui.separator();
                    ui.heading("Notes");
                    // Copy the note fields so the list does not borrow the project
                    // while a delete command mutates it.
                    let mut notes: Vec<DiaryRow> = self
                        .project
                        .daily_notes
                        .iter()
                        .map(|note| {
                            (
                                note.id,
                                note.date,
                                note.content.clone(),
                                note.activity_id,
                                note.lookahead_window_start,
                            )
                        })
                        .collect();
                    notes.sort_by(|a, b| b.1.cmp(&a.1).then(b.0.cmp(&a.0)));
                    if notes.is_empty() {
                        ui.add_space(8.0);
                        ui.vertical_centered(|ui| {
                            ui.add_space(16.0);
                            ui.label(
                                egui::RichText::new("No diary notes yet.")
                                    .heading()
                                    .color(design::palette(self.variant).text_muted),
                            );
                            ui.add_space(8.0);
                            ui.label(
                                egui::RichText::new(
                                    "Add a dated note above to record what happened on site.",
                                )
                                .weak()
                                .small(),
                            );
                        });
                    }
                    let mut jump_to_activity: Option<ActivityId> = None;
                    for (id, date, content, activity_id, window) in &notes {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(date.to_string()).monospace());
                            ui.label(content);
                            if let Some(activity_id) = activity_id {
                                let name = self
                                    .project
                                    .activity(*activity_id)
                                    .map(|activity| activity.name.clone())
                                    .unwrap_or_else(|| activity_id.to_string());
                                if ui.link(format!("→ {name}")).clicked() {
                                    jump_to_activity = Some(*activity_id);
                                }
                            }
                            if let Some(window) = window {
                                ui.label(
                                    egui::RichText::new(format!("→ window from {window}"))
                                        .monospace(),
                                );
                            }
                            // S2-10: a note can be corrected after it was
                            // written, through the undoable UpdateDailyNote.
                            if ui.button("Edit").clicked() {
                                self.editing_note = Some(*id);
                                self.diary_edit_buffer = content.clone();
                            }
                            if ui.button("Delete").clicked() {
                                self.pending_delete_note_id = Some(*id);
                                self.confirm_delete_note = true;
                            }
                        });
                        if self.editing_note == Some(*id) {
                            ui.horizontal(|ui| {
                                let edit_label = ui.label("Edited note");
                                ui.text_edit_singleline(&mut self.diary_edit_buffer)
                                    .labelled_by(edit_label.id);
                                if ui.button("Save note").clicked() {
                                    let command = cadence_commands::UpdateDailyNote {
                                        id: *id,
                                        content: self.diary_edit_buffer.clone(),
                                    };
                                    if self
                                        .stack
                                        .execute(&mut self.project, Box::new(command))
                                        .is_ok()
                                    {
                                        self.recompute();
                                        self.editing_note = None;
                                        self.set_status("Diary note updated.");
                                    } else {
                                        self.set_status("The note content must not be empty.");
                                    }
                                }
                                if ui.button("Cancel").clicked() {
                                    self.editing_note = None;
                                }
                            });
                        }
                    }
                    if let Some(id) = jump_to_activity {
                        self.select(id);
                        self.view_mode = ViewMode::Table;
                        self.scroll_to_selection = true;
                    }
                });
            }
            ViewMode::Production => {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.heading("Production tracking");
                    ui.label("Record daily actual progress against the schedule.");
                    ui.separator();
                    ui.horizontal(|ui| {
                        let production_activity_label = ui.label("Activity");
                        egui::ComboBox::from_id_salt("prod_activity")
                            .selected_text(if self.production_activity_buffer.is_empty() {
                                "Select activity".to_string()
                            } else {
                                self.production_activity_buffer.clone()
                            })
                            .show_ui(ui, |ui| {
                                for activity in &self.project.activities {
                                    ui.selectable_value(
                                        &mut self.production_activity_buffer,
                                        activity.id.0.to_string(),
                                        &activity.name,
                                    );
                                }
                            })
                            .response
                            .labelled_by(production_activity_label.id);
                        let production_date = date_field(
                            ui,
                            self.variant,
                            "Date (YYYY-MM-DD)",
                            &mut self.production_date_buffer,
                        );
                        let prod_percent_label = ui.label("Percent");
                        let percent_response = ui.text_edit_singleline(&mut self.production_percent_buffer)
                            .labelled_by(prod_percent_label.id);
                        // Inline validation for percent field (GUI-008).
                        let bad_percent = percent_response.lost_focus()
                            && self.production_percent_buffer.trim().parse::<i64>().is_err();
                        if bad_percent {
                            let palette = design::palette(self.variant);
                            ui.label(
                                egui::RichText::new("Must be a whole number (0–100)")
                                    .small()
                                    .color(palette.critical),
                            );
                        }
                        if ui.button("Record").clicked() {
                            if let Ok(activity_id) = self.production_activity_buffer.parse::<u64>()
                            {
                                if let Some(date) = production_date {
                                    if let Ok(percent) =
                                        self.production_percent_buffer.parse::<i64>()
                                    {
                                        match percent.checked_mul(100) {
                                            Some(percent_complete) => {
                                                let command = cadence_commands::RecordProduction {
                                                    activity_id: ActivityId(activity_id),
                                                    date,
                                                    percent_complete,
                                                };
                                                match self
                                                    .stack
                                                    .execute(&mut self.project, Box::new(command))
                                                {
                                                    Ok(()) => {
                                                        self.recompute();
                                                        self.set_status("Production recorded.");
                                                    }
                                                    Err(error) => self.set_status(error),
                                                }
                                            }
                                            None => self.set_status("Percent out of range."),
                                        }
                                    } else {
                                        self.set_status("Percent must be a number.");
                                    }
                                } else {
                                    // Invalid date is shown inline by `date_field`.
                                }
                            } else {
                                self.set_status("Select an activity first.");
                            }
                        }
                    });
                    ui.separator();
                    if self.project.activities.is_empty() {
                        ui.vertical_centered(|ui| {
                            ui.add_space(16.0);
                            ui.label(
                                egui::RichText::new("No activities yet.")
                                    .heading()
                                    .color(design::palette(self.variant).text_muted),
                            );
                            ui.add_space(8.0);
                            ui.label(
                                egui::RichText::new("Add an activity in the Table view before recording production.")
                                    .weak()
                                    .small(),
                            );
                            ui.add_space(16.0);
                            if ui
                                .button(egui::RichText::new("+  Create activity").size(14.0))
                                .clicked()
                            {
                                self.create_activity();
                            }
                        });
                    }
                    ui.separator();
                    ui.heading("Entries");
                    if self.project.production_entries.is_empty() {
                        ui.vertical_centered(|ui| {
                            ui.add_space(16.0);
                            ui.label(
                                egui::RichText::new("No production recorded yet.")
                                    .heading()
                                    .color(design::palette(self.variant).text_muted),
                            );
                            ui.add_space(8.0);
                            ui.label(
                                egui::RichText::new("Pick an activity above and add the first entry.")
                                    .weak()
                                    .small(),
                            );
                        });
                    }
                    for entry in &self.project.production_entries {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(format!(
                                    "Activity {} — {} — {} bp",
                                    entry.activity_id, entry.date, entry.percent_complete
                                ))
                                .monospace(),
                            );
                            if ui.button("Delete").clicked() {
                                self.pending_delete_production_id = Some(entry.id);
                                self.confirm_delete_production = true;
                            }
                        });
                    }
                    ui.separator();
                    ui.collapsing("Reschedule from progress", |ui| {
                        ui.label(
                            "Preview how the schedule moves when remaining work is \
                             rescheduled from a status date. The plan is not changed \
                             until you apply the result (a later slice).",
                        );
                        ui.horizontal(|ui| {
                            date_field(
                                ui,
                                self.variant,
                                "Status date",
                                &mut self.reschedule_date_buffer,
                            );
                            if ui.button("Preview").clicked() {
                                if let Some(date) = parse_date(self.reschedule_date_buffer.trim()) {
                                    match ReschedulePreview::build(
                                        &self.project,
                                        self.schedule.as_ref().ok(),
                                        date,
                                    ) {
                                        Ok(preview) => {
                                            self.set_status(format!(
                                                "Reschedule preview: the project finishes {}.",
                                                preview.project_finish
                                            ));
                                            self.reschedule_preview = Some(preview);
                                        }
                                        Err(message) => self.set_status(message),
                                    }
                                } else {
                                    self.set_status("Status date must be YYYY-MM-DD.");
                                }
                            }
                            if self.reschedule_preview.is_some() && ui.button("Clear").clicked() {
                                self.reschedule_preview = None;
                            }
                        });
                        if let Some(preview) = &self.reschedule_preview {
                            ui.label(format!(
                                "As of {}: project finish {}. {} complete, {} in progress, \
                                 {} not started.",
                                preview.data_date,
                                preview.project_finish,
                                preview.complete,
                                preview.in_progress,
                                preview.not_started
                            ));
                            egui::Grid::new("reschedule_preview_grid")
                                .striped(true)
                                .show(ui, |ui| {
                                    ui.strong("Activity");
                                    ui.strong("Planned finish");
                                    ui.strong("Rescheduled finish");
                                    ui.strong("Variance (days)");
                                    ui.end_row();
                                    for row in &preview.rows {
                                        ui.label(&row.name);
                                        ui.label(
                                            egui::RichText::new(row.planned_finish.map_or_else(
                                                || "—".to_string(),
                                                |date| date.to_string(),
                                            ))
                                            .monospace(),
                                        );
                                        ui.label(
                                            egui::RichText::new(row.progress_finish.to_string())
                                                .monospace(),
                                        );
                                        ui.label(
                                            egui::RichText::new(match row.variance_days {
                                                Some(days) => format!("{days:+}"),
                                                None => "—".to_string(),
                                            })
                                            .monospace(),
                                        );
                                        ui.end_row();
                                    }
                                });
                        }
                    });
                });
            }
            ViewMode::Assistant => {
                egui::CentralPanel::default().show(ui, |ui| {
                    // Sync edit buffers to config fields before checking configured state
                    self.assistant_config.enabled = self.assistant_enabled_edit;
                    self.assistant_config.provider_name = if self.assistant_provider_edit.is_empty() { None } else { Some(self.assistant_provider_edit.clone()) };
                    self.assistant_config.model = Some(self.assistant_model_edit.clone());
                    self.assistant_config.base_url = if self.assistant_base_url_edit.is_empty() { None } else { Some(self.assistant_base_url_edit.clone()) };
                    self.assistant_config.temperature = self.assistant_temperature_edit.parse().unwrap_or(0.2);
                    self.assistant_config.max_tokens = self.assistant_max_tokens_edit.parse().unwrap_or(2000);
                    self.assistant_config.api_key = {
                        let key = &self.assistant_api_key_edit;
                        if key.is_empty() {
                            None
                        } else {
                            Some(cadence_assistant::SecretKey::new(key.clone()))
                        }
                    };
                    // Persist assistant config to global settings
                    self.settings.global.assistant = cadence_core::settings::AssistantConfig {
                        enabled: self.assistant_config.enabled,
                        provider_name: self.assistant_config.provider_name.clone(),
                        model: self.assistant_config.model.clone().unwrap_or_default(),
                        base_url: self.assistant_config.base_url.clone().unwrap_or_default(),
                        api_key: self.assistant_config.api_key.as_ref().map(|k| k.as_str().to_owned()),
                        temperature: self.assistant_config.temperature,
                        max_tokens: self.assistant_config.max_tokens,
                    };
                    let _ = cadence_core::settings::save_global_settings(&self.settings.global);
                    // Unconfigured state: show explanation + config form
                    if !self.assistant_config.is_configured() {
                        ui.heading("Assistant");
                        ui.label("An optional AI assistant that can propose project changes");
                        ui.label("for your review before applying. No network call happens");
                        ui.label("until you configure a provider and press Request proposal");
                        ui.separator();
                        ui.group(|ui| {
                            ui.checkbox(&mut self.assistant_enabled_edit, "Enable assistant");
                            ui.add_space(4.0);
                            let provider_label = ui.label("Provider:");
                            egui::ComboBox::from_id_salt("assistant_provider")
                                .selected_text(
                                    self.assistant_provider_edit.clone(),
                                )
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(
                                        &mut self.assistant_provider_edit,
                                        "openai".to_owned(),
                                        "OpenAI",
                                    );
                                    ui.selectable_value(
                                        &mut self.assistant_provider_edit,
                                        "anthropic".to_owned(),
                                        "Anthropic",
                                    );
                                    ui.selectable_value(
                                        &mut self.assistant_provider_edit,
                                        "ollama".to_owned(),
                                        "Ollama",
                                    );
                                    ui.selectable_value(
                                        &mut self.assistant_provider_edit,
                                        "gemini".to_owned(),
                                        "Gemini",
                                    );
                                })
                                .response
                                .labelled_by(provider_label.id);
                            ui.add_space(4.0);
                            ui.label("Model:");
                            let model_label = ui.label("Model");
                            ui.text_edit_singleline(&mut self.assistant_model_edit)
                                .labelled_by(model_label.id);
                            ui.add_space(4.0);
                            ui.label("Base URL (optional):");
                            let base_url_label = ui.label("Base URL");
                            ui.text_edit_singleline(&mut self.assistant_base_url_edit)
                                .labelled_by(base_url_label.id);
                            // Warning: http:// is refused for keyed providers (VC-AI-HTTP-KEY).
                            // Local hosts (localhost, 127.0.0.1, *.local) are allowed.
                            let palette = design::palette(self.variant);
                            ui.label(
                                egui::RichText::new(
                                    "Plain http:// is refused when an API key is set; use https://.\n\
                                     Local hosts (localhost, 127.0.0.1, *.local) are allowed."
                                )
                                .small()
                                .weak()
                                .color(palette.warn),
                            );
                            ui.add_space(4.0);
                            ui.label("API key:");
                            let api_key_label = ui.label("API key");
                            ui.text_edit_singleline(&mut self.assistant_api_key_edit)
                                .labelled_by(api_key_label.id);
                            ui.hyperlink("(stored session-only; never persisted)");
                            ui.add_space(4.0);
                            ui.label("Temperature (0.0-1.0):");
                            let temp_label = ui.label("Temperature");
                            ui.text_edit_singleline(&mut self.assistant_temperature_edit)
                                .labelled_by(temp_label.id);
                            ui.add_space(4.0);
                            ui.label("Max tokens:");
                            let tokens_label = ui.label("Max tokens");
                            ui.text_edit_singleline(&mut self.assistant_max_tokens_edit)
                                .labelled_by(tokens_label.id);
                        });
                        ui.separator();
                        ui.label("Configure a provider and model above, then press ");
                        ui.label("the request will be available once a provider is configured");
                        return;
                    }

                    // Configured state
                    ui.heading("Assistant");
                    ui.label("The assistant is configured and ready.");
                    ui.separator();

                    // If a proposal is being reviewed, show the review panel
                    if self.show_proposal_review {
                        self.show_proposal_review_panel(ui);
                        return;
                    }

                    // Show in-progress indicator
                    if self.assistant_request_in_progress {
                        ui.group(|ui| {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label("Requesting proposal…");
                            });
                        });
                        ui.separator();
                    }

                    // Request text field + request button
                    let request_label = ui.label("Request");
                    ui.text_edit_singleline(&mut self.assistant_request_buffer)
                        .labelled_by(request_label.id);
                    ui.separator();

                    let provider = HttpProvider::from_config(&self.assistant_config);
                    let request_button = ui.add_enabled_ui(
                        !self.assistant_request_buffer.trim().is_empty()
                            && !self.assistant_request_in_progress
                            && provider.is_ok(),
                        |ui| ui.button("Request proposal"),
                    );

                    if request_button.inner.clicked() {
                        self.request_proposal();
                    }

                    if let Err(e) = &provider {
                        ui.colored_label(
                            ui.visuals().error_fg_color,
                            format!("Configuration error: {e}"),
                        );
                    }

                    ui.separator();
                    ui.group(|ui| {
                        ui.label("Configuration:");
                        ui.checkbox(&mut self.assistant_enabled_edit, "Enable assistant");
                        ui.add_space(4.0);
                        ui.label("Temperature (0.0-1.0):");
                        let temp_label = ui.label("Temperature");
                        ui.text_edit_singleline(&mut self.assistant_temperature_edit)
                            .labelled_by(temp_label.id);
                        ui.add_space(4.0);
                        ui.label("Max tokens:");
                        let tokens_label = ui.label("Max tokens");
                        ui.text_edit_singleline(&mut self.assistant_max_tokens_edit)
                            .labelled_by(tokens_label.id);
                        ui.add_space(4.0);
                        if ui.button("Change provider").clicked() {
                            self.assistant_config.enabled = false;
                            self.assistant_config.provider_name = None;
                            self.assistant_config.model = None;
                            self.assistant_config.base_url = None;
                            self.assistant_config.api_key = None;
                            // Also reset edit buffers
                            self.assistant_enabled_edit = false;
                            self.assistant_provider_edit.clear();
                            self.assistant_model_edit.clear();
                            self.assistant_base_url_edit.clear();
                            // Persist assistant config to global settings
                            self.settings.global.assistant = cadence_core::settings::AssistantConfig {
                                enabled: self.assistant_config.enabled,
                                provider_name: self.assistant_config.provider_name.clone(),
                                model: self.assistant_config.model.clone().unwrap_or_default(),
                                base_url: self.assistant_config.base_url.clone().unwrap_or_default(),
                                api_key: self.assistant_config.api_key.as_ref().map(|k| k.as_str().to_owned()),
                                temperature: self.assistant_config.temperature,
                                max_tokens: self.assistant_config.max_tokens,
                            };
                            let _ = cadence_core::settings::save_global_settings(&self.settings.global);
                        }
                    });
                    ui.separator();
                    if ui.button("Return to unconfigured").clicked() {
                        self.assistant_config.enabled = false;
                        self.assistant_config.provider_name = None;
                        self.assistant_config.model = None;
                        self.assistant_config.base_url = None;
                        self.assistant_config.api_key = None;
                        // Also reset edit buffers
                        self.assistant_enabled_edit = false;
                        self.assistant_provider_edit.clear();
                        self.assistant_model_edit.clear();
                        self.assistant_base_url_edit.clear();
                        // Persist assistant config to global settings
                        self.settings.global.assistant = cadence_core::settings::AssistantConfig {
                            enabled: self.assistant_config.enabled,
                            provider_name: self.assistant_config.provider_name.clone(),
                            model: self.assistant_config.model.clone().unwrap_or_default(),
                            base_url: self.assistant_config.base_url.clone().unwrap_or_default(),
                            api_key: self.assistant_config.api_key.as_ref().map(|k| k.as_str().to_owned()),
                            temperature: self.assistant_config.temperature,
                            max_tokens: self.assistant_config.max_tokens,
                        };
                        let _ = cadence_core::settings::save_global_settings(&self.settings.global);
                    }
                });
            }
        }

        if self.confirm_delete_activity {
            let mut open = true;
            egui::Window::new("Delete activity?")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(&ctx, |ui| {
                    let enter_confirms = !ctx.text_edit_focused()
                        && ctx.input(|input| input.key_pressed(egui::Key::Enter));
                    ui.label("Delete the selected activity? This can be undone.");
                    ui.horizontal(|ui| {
                        let delete = ui.button("Delete").clicked();
                        let cancel = ui.button("Cancel").clicked();
                        if enter_confirms || delete {
                            if let Some(id) = self.selected {
                                let command = cadence_commands::DeleteActivity { id };
                                if self
                                    .stack
                                    .execute(&mut self.project, Box::new(command))
                                    .is_ok()
                                {
                                    self.recompute();
                                    self.selected = None;
                                    self.set_status("Activity deleted.");
                                    self.push_undo_toast(
                                        "Activity deleted",
                                        "Undo restores it in one step.",
                                    );
                                }
                            }
                            self.confirm_delete_activity = false;
                        }
                        if cancel {
                            self.confirm_delete_activity = false;
                        }
                    });
                });
            if !open {
                self.confirm_delete_activity = false;
            }
        }

        if self.confirm_delete_selection {
            let mut open = true;
            let count = self.confirm_delete_ids.len();
            egui::Window::new(format!("Delete {count} activities?"))
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(&ctx, |ui| {
                    let enter_confirms = !ctx.text_edit_focused()
                        && ctx.input(|input| input.key_pressed(egui::Key::Enter));
                    ui.label(
                        "Delete the selected activities? They go in one undo \
                         step, so undo brings the whole set back.",
                    );
                    ui.horizontal(|ui| {
                        let delete = ui.button("Delete").clicked();
                        let cancel = ui.button("Cancel").clicked();
                        if enter_confirms || delete {
                            let ids = std::mem::take(&mut self.confirm_delete_ids);
                            self.delete_activities(ids);
                            self.confirm_delete_selection = false;
                        }
                        if cancel {
                            self.confirm_delete_selection = false;
                        }
                    });
                });
            if !open {
                self.confirm_delete_selection = false;
            }
        }

        if self.confirm_leveling {
            let mut open = true;
            egui::Window::new("Apply leveled dates?")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(&ctx, |ui| {
                    let enter_confirms = !ctx.text_edit_focused()
                        && ctx.input(|input| input.key_pressed(egui::Key::Enter));
                    ui.label(
                        "Leveling reschedules delayed activities and sets constraints. \
                             This can be undone in one step.",
                    );
                    ui.horizontal(|ui| {
                        let apply = ui.button("Apply").clicked();
                        let cancel = ui.button("Cancel").clicked();
                        if enter_confirms || apply {
                            self.apply_leveling();
                            self.confirm_leveling = false;
                        }
                        if cancel {
                            self.confirm_leveling = false;
                        }
                    });
                });
            if !open {
                self.confirm_leveling = false;
            }
        }

        if self.confirm_delete_relationship {
            let mut open = true;
            egui::Window::new("Delete relationship?")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(&ctx, |ui| {
                    let enter_confirms = !ctx.text_edit_focused()
                        && ctx.input(|input| input.key_pressed(egui::Key::Enter));
                    ui.label("Delete the selected dependency link? This can be undone.");
                    ui.horizontal(|ui| {
                        let delete = ui.button("Delete").clicked();
                        let cancel = ui.button("Cancel").clicked();
                        if enter_confirms || delete {
                            if let Some(id) = self.selected_relationship {
                                if self
                                    .stack
                                    .execute(&mut self.project, Box::new(DeleteRelationship { id }))
                                    .is_ok()
                                {
                                    self.recompute();
                                    self.selected_relationship = None;
                                    self.set_status("Relationship deleted.");
                                }
                            }
                            self.confirm_delete_relationship = false;
                        }
                        if cancel {
                            self.confirm_delete_relationship = false;
                        }
                    });
                });
            if !open {
                self.confirm_delete_relationship = false;
            }
        }

        if self.confirm_delete_resource {
            let mut open = true;
            let id = self.pending_delete_resource_id;
            egui::Window::new("Delete resource?")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(&ctx, |ui| {
                    let enter_confirms = !ctx.text_edit_focused()
                        && ctx.input(|input| input.key_pressed(egui::Key::Enter));
                    ui.label("Delete the selected resource? This can be undone.");
                    ui.horizontal(|ui| {
                        let delete = ui.button("Delete").clicked();
                        let cancel = ui.button("Cancel").clicked();
                        if enter_confirms || delete {
                            if let Some(id) = id {
                                if self
                                    .stack
                                    .execute(&mut self.project, Box::new(DeleteResource { id }))
                                    .is_ok()
                                {
                                    self.selected_resource = None;
                                    self.recompute();
                                    self.set_status("Resource deleted.");
                                }
                            }
                            self.confirm_delete_resource = false;
                            self.pending_delete_resource_id = None;
                        }
                        if cancel {
                            self.confirm_delete_resource = false;
                            self.pending_delete_resource_id = None;
                        }
                    });
                });
            if !open {
                self.confirm_delete_resource = false;
                self.pending_delete_resource_id = None;
            }
        }

        if self.confirm_delete_calendar {
            let mut open = true;
            egui::Window::new("Delete calendar?")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(&ctx, |ui| {
                    let enter_confirms = !ctx.text_edit_focused()
                        && ctx.input(|input| input.key_pressed(egui::Key::Enter));
                    ui.label("Delete the selected calendar? This can be undone.");
                    ui.horizontal(|ui| {
                        let delete = ui.button("Delete").clicked();
                        let cancel = ui.button("Cancel").clicked();
                        if enter_confirms || delete {
                            self.delete_selected_calendar();
                            self.confirm_delete_calendar = false;
                        }
                        if cancel {
                            self.confirm_delete_calendar = false;
                        }
                    });
                });
            if !open {
                self.confirm_delete_calendar = false;
            }
        }

        if self.confirm_delete_baseline {
            let mut open = true;
            let id = self.pending_delete_baseline_id;
            egui::Window::new("Delete baseline?")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(&ctx, |ui| {
                    let enter_confirms = !ctx.text_edit_focused()
                        && ctx.input(|input| input.key_pressed(egui::Key::Enter));
                    ui.label("Delete the selected baseline? This can be undone.");
                    ui.horizontal(|ui| {
                        let delete = ui.button("Delete").clicked();
                        let cancel = ui.button("Cancel").clicked();
                        if enter_confirms || delete {
                            if let Some(id) = id {
                                if self
                                    .stack
                                    .execute(&mut self.project, Box::new(RemoveBaseline { id }))
                                    .is_ok()
                                {
                                    self.selected_baseline = None;
                                    self.recompute();
                                    self.set_status("Baseline deleted.");
                                }
                            }
                            self.confirm_delete_baseline = false;
                            self.pending_delete_baseline_id = None;
                        }
                        if cancel {
                            self.confirm_delete_baseline = false;
                            self.pending_delete_baseline_id = None;
                        }
                    });
                });
            if !open {
                self.confirm_delete_baseline = false;
                self.pending_delete_baseline_id = None;
            }
        }

        if self.confirm_delete_snapshot {
            let mut open = true;
            let id = self.pending_delete_snapshot_id;
            egui::Window::new("Delete snapshot?")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(&ctx, |ui| {
                    let enter_confirms = !ctx.text_edit_focused()
                        && ctx.input(|input| input.key_pressed(egui::Key::Enter));
                    ui.label("Delete the selected lookahead snapshot? This can be undone.");
                    ui.horizontal(|ui| {
                        let delete = ui.button("Delete").clicked();
                        let cancel = ui.button("Cancel").clicked();
                        if enter_confirms || delete {
                            if let Some(id) = id {
                                if self
                                    .stack
                                    .execute(
                                        &mut self.project,
                                        Box::new(RemoveLookaheadSnapshot { id }),
                                    )
                                    .is_ok()
                                {
                                    if self.selected_lookahead_snapshot == Some(id) {
                                        self.selected_lookahead_snapshot = None;
                                    }
                                    self.recompute();
                                    self.set_status("Snapshot deleted.");
                                }
                            }
                            self.confirm_delete_snapshot = false;
                            self.pending_delete_snapshot_id = None;
                        }
                        if cancel {
                            self.confirm_delete_snapshot = false;
                            self.pending_delete_snapshot_id = None;
                        }
                    });
                });
            if !open {
                self.confirm_delete_snapshot = false;
                self.pending_delete_snapshot_id = None;
            }
        }

        if self.confirm_delete_note {
            let mut open = true;
            let id = self.pending_delete_note_id;
            egui::Window::new("Delete diary note?")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(&ctx, |ui| {
                    let enter_confirms = !ctx.text_edit_focused()
                        && ctx.input(|input| input.key_pressed(egui::Key::Enter));
                    ui.label("Delete the selected diary note? This can be undone.");
                    ui.horizontal(|ui| {
                        let delete = ui.button("Delete").clicked();
                        let cancel = ui.button("Cancel").clicked();
                        if enter_confirms || delete {
                            if let Some(id) = id {
                                if self
                                    .stack
                                    .execute(&mut self.project, Box::new(DeleteDailyNote { id }))
                                    .is_ok()
                                {
                                    self.recompute();
                                    self.set_status("Diary note deleted.");
                                }
                            }
                            self.confirm_delete_note = false;
                            self.pending_delete_note_id = None;
                        }
                        if cancel {
                            self.confirm_delete_note = false;
                            self.pending_delete_note_id = None;
                        }
                    });
                });
            if !open {
                self.confirm_delete_note = false;
                self.pending_delete_note_id = None;
            }
        }

        if self.confirm_delete_production {
            let mut open = true;
            let id = self.pending_delete_production_id;
            egui::Window::new("Delete production entry?")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(&ctx, |ui| {
                    let enter_confirms = !ctx.text_edit_focused()
                        && ctx.input(|input| input.key_pressed(egui::Key::Enter));
                    ui.label("Delete the selected production entry? This can be undone.");
                    ui.horizontal(|ui| {
                        let delete = ui.button("Delete").clicked();
                        let cancel = ui.button("Cancel").clicked();
                        if enter_confirms || delete {
                            if let Some(id) = id {
                                if self
                                    .stack
                                    .execute(&mut self.project, Box::new(DeleteProduction { id }))
                                    .is_ok()
                                {
                                    self.recompute();
                                    self.set_status("Production entry deleted.");
                                }
                            }
                            self.confirm_delete_production = false;
                            self.pending_delete_production_id = None;
                        }
                        if cancel {
                            self.confirm_delete_production = false;
                            self.pending_delete_production_id = None;
                        }
                    });
                });
            if !open {
                self.confirm_delete_production = false;
                self.pending_delete_production_id = None;
            }
        }

        if let Some(action) = self.pending_file_action.clone() {
            let prompt = match &action {
                PendingFileAction::Close => {
                    format!("Save changes to {} before closing?", self.project.name)
                }
                PendingFileAction::Open(path) => format!(
                    "Save changes to {} before
opening {}?",
                    self.project.name,
                    path.display()
                ),
            };
            let mut open = true;
            egui::Window::new("Save changes?")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(&ctx, |ui| {
                    let enter_confirms = !ctx.text_edit_focused()
                        && ctx.input(|input| input.key_pressed(egui::Key::Enter));
                    ui.label(prompt);
                    ui.horizontal(|ui| {
                        let save = ui.button("Save").clicked();
                        let discard = ui.button("Discard").clicked();
                        let cancel = ui.button("Cancel").clicked();
                        if enter_confirms || save {
                            self.save_or_prompt();
                            if !self.dirty {
                                self.run_pending_file_action(&ctx);
                            }
                        } else if discard {
                            self.dirty = false;
                            self.run_pending_file_action(&ctx);
                        } else if cancel {
                            self.pending_file_action = None;
                        }
                    });
                });
            if !open {
                self.pending_file_action = None;
            }
        }

        if self.show_crash_dialog {
            let mut open = true;
            egui::Window::new("Crash report")
                .collapsible(false)
                .resizable(true)
                .open(&mut open)
                .show(&ctx, |ui| {
                    if self.crash_log.is_empty() {
                        ui.label("No crash log was found. Cadence could not detect a previous crash.\nYou can still open a bug report with notes.");
                    } else {
                        ui.label("Cadence found a crash log from a previous run. Nothing has been sent anywhere.");
                    }
                    ui.add_space(4.0);
                    ui.label("Preview");
                    egui::ScrollArea::vertical()
                        .max_height(220.0)
                        .show(ui, |ui| {
                            if self.crash_log.is_empty() {
                                ui.label("(empty)");
                            } else {
                                ui.monospace(self.crash_log.as_str());
                            }
                        });
                    ui.add_space(4.0);
                    let crash_label = ui.label("Optional notes (what were you doing?)");
                    ui.text_edit_multiline(&mut self.crash_notes)
                        .labelled_by(crash_label.id);
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if ui.button("Open GitHub issue").clicked() {
                            let url = crash::issue_url(&self.crash_log, &self.crash_notes);
                            ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                            self.show_crash_dialog = false;
                        }
                        if ui.button("Copy details").clicked() {
                            ui.ctx()
                                .copy_text(crash::issue_body(&self.crash_log, &self.crash_notes));
                        }
                        if ui.button("Dismiss").clicked() {
                            crash::clear_log();
                            self.crash_log.clear();
                            self.crash_notes.clear();
                            self.show_crash_dialog = false;
                        }
                    });
                });
            if !open {
                self.show_crash_dialog = false;
            }
            // Clear the stored log after the user has acted (dialog closed and log consumed
            // by the Open GitHub issue button) to avoid stale data on next launch.
            if !self.show_crash_dialog && !self.crash_log.is_empty() {
                crash::clear_log();
            }
        }

        if self.show_update_dialog {
            let mut open = true;
            egui::Window::new("Updates")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(&ctx, |ui| {
                    ui.label(format!("Cadence {}", update_check::current_version()));
                    ui.add_space(4.0);
                    match &self.update_status {
                        update_check::UpdateStatus::NotChecked => {
                            ui.label("No update check has run yet.");
                        }
                        update_check::UpdateStatus::Checking => {
                            // Skeleton loader while checking
                            design_tokens::skeleton_status_area(ui, self.design_tokens().density);
                        }
                        update_check::UpdateStatus::UpToDate => {
                            ui.label("You are running the latest release.");
                        }
                        update_check::UpdateStatus::UpdateAvailable { version, url } => {
                            ui.label(format!("Update available: {version}"));
                            ui.horizontal(|ui| {
                                if ui.button("Open release page").clicked() {
                                    ui.ctx().open_url(egui::OpenUrl::new_tab(url.clone()));
                                }
                            });
                        }
                        update_check::UpdateStatus::Unavailable(message) => {
                            ui.label(format!("Update check unavailable: {message}"));
                        }
                    }
                    ui.add_space(4.0);
                    if self.update_receiver.is_some() {
                        ui.label("Checking…");
                    } else if ui.button("Check now").clicked() {
                        self.start_update_check();
                        self.last_update_check = Some(Instant::now());
                    }
                    ui.add_space(4.0);
                    ui.label(
                        "The check sends one GET request to the public GitHub \
                         Releases API. It sends no project data, account or \
                         identifier; the answer is cached for a few hours.",
                    );
                });
            if !open {
                self.show_update_dialog = false;
            }
        }

        // Import dialog
        if self.show_import_dialog {
            let mut open = true;
            egui::Window::new("Import project")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(&ctx, |ui| {
                    ui.label("Import a project from a file.");
                    ui.add_space(8.0);
                    ui.label("Supported formats:");
                    ui.label("- Cadence JSON (.json)");
                    ui.label("- Microsoft Project XML (.xml, .mspdi)");
                    ui.label("- MPX (.mpx)");
                    ui.label("- CSV (.csv)");
                    ui.add_space(12.0);
                    if ui.button("Choose file...").clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("Project files", &["json", "xml", "mspdi", "mpx", "csv"])
                            .pick_file()
                        {
                            self.import_from_path(path);
                        }
                    }
                    ui.add_space(8.0);
                    if ui.button("Cancel").clicked() {
                        self.show_import_dialog = false;
                    }
                });
            if !open {
                self.show_import_dialog = false;
            }
        }

        // Import loss disclosure (v0.36.0, gate 5): shown once per import
        // action when the chosen format did not preserve every category of
        // project data. Acknowledging (button, Enter, or closing the window)
        // clears the disclosure and records the import; it never rolls the
        // import back. Lossless imports set no disclosure, so this stays quiet.
        if self.pending_import_loss.is_some() {
            let mut open = true;
            // Clone the disclosure so the display closure borrows a local, not
            // `self`; the acknowledge call below then takes the only mutable
            // borrow of `self` inside the window closure.
            let disclosure = self.pending_import_loss.clone();
            egui::Window::new("Import completed with data loss")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(&ctx, |ui| {
                    let enter_confirms = !ctx.text_edit_focused()
                        && ctx.input(|input| input.key_pressed(egui::Key::Enter));
                    if let Some((path, loss)) = &disclosure {
                        ui.label(format!("Imported {}.", path.display()));
                        ui.add_space(4.0);
                        // Reuse the interchange crate's plain-language wording
                        // (categories + format-specific notes), the same string
                        // the CLI prints to stderr.
                        ui.label(loss.summarize());
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if enter_confirms || ui.button("Acknowledge").clicked() {
                            self.acknowledge_import_loss();
                        }
                    });
                });
            if !open {
                self.acknowledge_import_loss();
            }
        }

        // Export dialog
        if self.show_export_dialog {
            let mut open = true;
            egui::Window::new("Export project")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(&ctx, |ui| {
                    ui.label("Export the current project to a file.");
                    ui.add_space(8.0);
                    ui.label("Export format:");
                    if ui.button("Cadence JSON").clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("JSON", &["json"])
                            .set_file_name(format!("{}.json", file_stem(&self.project.name)))
                            .save_file()
                        {
                            self.export_to_path(path, ExportFormat::Json);
                        }
                        self.show_export_dialog = false;
                    }
                    if ui.button("MSPDI (Microsoft Project XML)").clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("XML", &["xml"])
                            .set_file_name(format!("{}.xml", file_stem(&self.project.name)))
                            .save_file()
                        {
                            self.export_to_path(path, ExportFormat::Mspdi);
                        }
                        self.show_export_dialog = false;
                    }
                    if ui.button("CSV (activities only)").clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("CSV", &["csv"])
                            .set_file_name(format!("{}.csv", file_stem(&self.project.name)))
                            .save_file()
                        {
                            self.export_to_path(path, ExportFormat::Csv);
                        }
                        self.show_export_dialog = false;
                    }
                    ui.add_space(8.0);
                    if ui.button("Cancel").clicked() {
                        self.show_export_dialog = false;
                    }
                });
            if !open {
                self.show_export_dialog = false;
            }
        }

        if self.show_shortcuts_dialog {
            let mut open = true;
            egui::Window::new("Keyboard shortcuts")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(&ctx, |ui| {
                    egui::Grid::new("shortcut_grid")
                        .striped(true)
                        .spacing([16.0, 4.0])
                        .show(ui, |ui| {
                            for (keys, action) in [
                                ("Ctrl+Z", "Undo"),
                                ("Ctrl+Y or Ctrl+Shift+Z", "Redo"),
                                (
                                    "Ctrl+1 … Ctrl+9",
                                    "Switch view: Table, Gantt, Resources, Baselines, \
                                     Calendars, Audit, Lookahead, Diary, Production",
                                ),
                                ("Ctrl+S", "Save the project"),
                                ("Ctrl+O", "Open a project file"),
                                ("Ctrl+N", "Create a new activity"),
                                ("Ctrl+W", "Close the window (asks to save first)"),
                                ("Ctrl+D", "Toggle light/dark theme"),
                                (
                                    "Ctrl+Plus / Ctrl+Minus",
                                    "Zoom the Gantt timeline in or out",
                                ),
                                ("Ctrl+0", "Reset the Gantt zoom"),
                                ("Tab / Shift+Tab", "Move focus between controls"),
                                ("Space / Enter", "Activate the focused button or row"),
                                (
                                    "Up / Down",
                                    "Select the previous/next activity in the Table view",
                                ),
                                (
                                    "Ctrl/⌘-click, Shift-click",
                                    "Add one row, or a range, to the table selection",
                                ),
                                ("Escape", "Drop the extra table-selection rows"),
                                ("F1", "Open this window"),
                            ] {
                                ui.label(keys);
                                ui.label(action);
                                ui.end_row();
                            }
                        });
                    ui.add_space(4.0);
                    ui.label(
                        "Every task has a pointer-free path: choose an activity in the \
                         Table view, edit it in the inspector, and add dependency links \
                         with the form there.",
                    );
                });
            if !open {
                self.show_shortcuts_dialog = false;
            }
        }

        if self.show_release_notes {
            let mut open = true;
            egui::Window::new("Release notes")
                .collapsible(false)
                .resizable(true)
                .default_size([700.0, 550.0])
                .open(&mut open)
                .show(&ctx, |ui| {
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.heading(format!("Cadence — {}", update_check::current_version()));
                            ui.add_space(8.0);
                            ui.label(
                                "A clean-room construction scheduling application. No account, no cloud, no telemetry — just a SQLite file you own."
                            );
                            ui.add_space(16.0);
                            ui.separator();
                            ui.heading("What's new in this release");
                            ui.add_space(8.0);
                            ui.label(
                                "• Table multi-selection: ctrl/cmd-click toggles a row, shift-click \
                                 selects the range from the anchor, and Escape drops the extra rows. \
                                 Use the inspector's Delete N selected to remove the whole set in \
                                 one undoable step."
                            );
                            ui.add_space(8.0);
                            ui.label(
                                "• Calmer chrome: the menu bar keeps only the four global menus, \
                                 the view switcher shows the three core views plus a grouped \
                                 More-views menu, and view-scoped controls (filter, columns, \
                                 split Gantt) moved into the views that own them."
                            );
                            ui.add_space(8.0);
                            ui.label(
                                "• Quick access: New activity is the one primary button; Undo and \
                                 Redo sit beside it with their shortcuts in the tooltips. The \
                                 theme toggle lives in the View menu; the status bar now shows \
                                 the message, plain-language schedule facts and SPI/CPI only."
                            );
                            ui.add_space(16.0);
                            ui.separator();
                            ui.heading("Full release history");
                            ui.add_space(8.0);
                            ui.label(
                                "CHANGELOG.md in the repository.\n\
                                 All releases: https://github.com/Perchemop/cadence/releases"
                            );
                            ui.add_space(16.0);
                            // Verify-then-install updater (D37).
                            // Opens the GitHub release in the user's default browser; does NOT auto-restart.
                            if ui.button("Update & Open Installer").clicked() {
                                if let update_check::UpdateStatus::UpdateAvailable { version, url } = &self.update_status {
                                    ui.label(format!("Update available: {version}"));
                                    if let Some(open_url) = url.strip_prefix("https://") {
                                        let cmd = format!("https://{open_url}");
                                        #[cfg(target_os = "linux")]
                                        { std::process::Command::new("xdg-open").arg(&cmd).spawn().ok(); }
                                        #[cfg(target_os = "macos")]
                                        { std::process::Command::new("open").arg(&cmd).spawn().ok(); }
                                        #[cfg(target_os = "windows")]
                                        { std::process::Command::new("cmd").args(["/c", "start", cmd.as_str()]).spawn().ok(); }
                                    }
                                } else if self.update_status == update_check::UpdateStatus::UpToDate
                                    && ui.button("Check for update first").clicked()
                                {
                                    self.start_update_check();
                                }
                            }
                        });
                });
            if !open {
                self.show_release_notes = false;
            }
        }

        // ─── COMMAND PALETTE ───
        // Render the command palette (Ctrl+K) as a modal overlay on top of everything.
        // This must be called after all other UI so it appears on top.
        let ctx = ui.ctx().clone();
        // Take the palette out so the two `&mut self` borrows (state and app)
        // never overlap; put it back once the overlay has rendered.
        let mut palette = std::mem::take(&mut self.command_palette);
        palette.show(&ctx, self);
        self.command_palette = palette;

        // ─── TOAST STACK ───
        // Last in the frame, so the toasts float over every panel and view
        // and are never clipped by a view's own scroll area (GUI-006).
        self.render_toasts(&ctx);
    }

    /// Render the toast stack in the top-right corner (GUI-006). Drawn in an
    /// `Area` with `Order::Foreground` so it floats above every panel and
    /// view, and last in the frame so it is never clipped by a view's own
    /// scroll area. The toast types each have a semantic icon and colour so
    /// the state never rides on colour alone; the undo-offer toast carries an
    /// "Undo" button that reverts the most recent command.
    fn render_toasts(&mut self, ctx: &Context) {
        if self.toasts.is_empty() {
            return;
        }
        let palette = design::palette(self.variant);
        let mut undo_requested = false;
        let mut dismiss_id: Option<String> = None;

        egui::Area::new(egui::Id::unique("toast_stack"))
            .anchor(egui::Align2::RIGHT_TOP, egui::Vec2::new(-12.0, 12.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                ui.set_max_width(320.0);
                // Snapshot so we can mutate self after the Area closes.
                let toasts = self.toasts.clone();
                for toast in &toasts {
                    let (glyph, color) = match toast.spec.r#type {
                        design_tokens::ToastType::Success => {
                            (egui_phosphor::regular::CHECK_CIRCLE, palette.ok)
                        }
                        design_tokens::ToastType::Info => {
                            (egui_phosphor::regular::INFO, palette.text_muted)
                        }
                        design_tokens::ToastType::Warning => {
                            (egui_phosphor::regular::WARNING, palette.warn)
                        }
                        design_tokens::ToastType::Error => {
                            (egui_phosphor::regular::X_CIRCLE, palette.critical)
                        }
                        design_tokens::ToastType::Undo => (
                            egui_phosphor::regular::ARROW_COUNTER_CLOCKWISE,
                            design::ACCENT,
                        ),
                    };
                    let frame = egui::Frame::new()
                        .fill(palette.panel)
                        .stroke(egui::Stroke::new(1.0, palette.grid))
                        .inner_margin(10.0)
                        .corner_radius(self.design_tokens().panel_radius);
                    frame.show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            ui.label(egui::RichText::new(glyph).color(color).size(16.0));
                            ui.vertical(|ui| {
                                if !toast.spec.title.is_empty() {
                                    ui.label(
                                        egui::RichText::new(&toast.spec.title)
                                            .strong()
                                            .color(palette.text),
                                    );
                                }
                                if !toast.spec.message.is_empty() {
                                    ui.label(
                                        egui::RichText::new(&toast.spec.message)
                                            .small()
                                            .color(palette.text_muted),
                                    );
                                }
                                if toast.spec.show_undo {
                                    ui.add_space(4.0);
                                    if ui.button("Undo").clicked() {
                                        undo_requested = true;
                                    }
                                }
                            });
                            ui.with_layout(egui::Layout::top_down(egui::Align::RIGHT), |ui| {
                                if ui.small_button("✕").on_hover_text("Dismiss").clicked() {
                                    dismiss_id = Some(toast.spec.id.clone());
                                }
                            });
                        });
                    });
                    ui.add_space(6.0);
                }
            });

        if undo_requested {
            let _ = self.stack.undo(&mut self.project);
            self.recompute();
            self.refresh_selection();
            // Dismiss the undo toast after it's acted on.
            if let Some(id) = dismiss_id.as_ref() {
                self.dismiss_toast(id);
            }
        }
        if let Some(id) = dismiss_id {
            self.dismiss_toast(&id);
        }
    }
}

impl eframe::App for CadenceApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.render(ui);
    }
}

fn parse_date(value: &str) -> Option<Date> {
    let mut parts = value.split('-');
    let year = parts.next()?.parse::<i32>().ok()?;
    let month = parts.next()?.parse::<u8>().ok()?;
    let day = parts.next()?.parse::<u8>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    let month = Month::try_from(month).ok()?;
    Date::from_calendar_date(year, month, day).ok()
}

/// Draw a labelled date field: a label, a single-line text edit for `buffer`,
/// and — when `buffer` is non-empty but not a valid `YYYY-MM-DD` — an inline
/// hint beside the field so a parse failure shows next to its input instead
/// of in a distant status bar. Returns `Some(date)` when the buffer parses,
/// `None` when it is empty or invalid.
/// Convert a `time::Date` to the `jiff::civil::Date` the `egui_extras` date
/// picker works on. Both are proleptic Gregorian calendar dates, so the
/// conversion is exact for every year Cadence accepts; `None` only for a year
/// outside `i16` (unreachable from a real project).
fn to_jiff(date: Date) -> Option<jiff::civil::Date> {
    jiff::civil::Date::new(
        date.year() as i16,
        u8::from(date.month()) as i8,
        date.day() as i8,
    )
    .ok()
}

/// Convert a `jiff::civil::Date` chosen in the picker back to `time::Date`.
/// Falls back to `today()` only for a date Cadence cannot represent.
fn from_jiff(date: jiff::civil::Date) -> Date {
    let month = Month::try_from(date.month() as u8).unwrap_or(Month::January);
    Date::from_calendar_date(date.year() as i32, month, date.day() as u8)
        .unwrap_or_else(|_| today())
}

fn date_field(
    ui: &mut Ui,
    variant: ThemeVariant,
    label: &str,
    buffer: &mut String,
) -> Option<Date> {
    let label_response = ui.label(label);
    // The value is editable both ways: type `YYYY-MM-DD` directly, or use the
    // calendar button, which writes the chosen day back into the same buffer.
    ui.horizontal(|ui| {
        ui.text_edit_singleline(buffer)
            .labelled_by(label_response.id);
        if let Some(mut picked) = parse_date(buffer.trim())
            .and_then(to_jiff)
            .or_else(|| to_jiff(today()))
        {
            if ui
                .add(
                    DatePickerButton::new(&mut picked)
                        .id_salt(label)
                        .show_icon(false),
                )
                .labelled_by(label_response.id)
                .changed()
            {
                *buffer = from_jiff(picked).to_string();
            }
        }
    });
    let trimmed = buffer.trim();
    let date = parse_date(trimmed);
    if !trimmed.is_empty() && date.is_none() {
        let palette = design::palette(variant);
        ui.colored_label(palette.critical, "Invalid date (YYYY-MM-DD).");
    }
    date
}

/// Describe how one activity is delayed by resource leveling.
fn describe_delay(activity: &cadence_core::engine::LeveledActivity) -> String {
    format!(
        "activity {} by {} working days ({} to {})",
        activity.id, activity.delay, activity.original_start, activity.start
    )
}

/// Today, as a date, used as the default baseline capture and status date.
fn today() -> Date {
    time::OffsetDateTime::now_utc().date()
}

/// The built-in demo programme (F-03 empty-state card): the same three
/// linked activities the CLI's `cadence gui` opens with no file argument,
/// rebuilt here so the GUI can offer it without a persistence round-trip.
fn demo_project() -> Project {
    let start = Date::from_calendar_date(2026, time::Month::January, 5).expect("valid demo date");
    let mut project = Project::new("Cadence Demo Project", start);
    let site = cadence_core::model::ActivityId::new(1);
    let foundation = cadence_core::model::ActivityId::new(2);
    let frame = cadence_core::model::ActivityId::new(3);
    project.activities.push(cadence_core::model::Activity::new(
        site,
        "Site preparation",
        3,
    ));
    project.activities.push(cadence_core::model::Activity::new(
        foundation,
        "Foundation",
        5,
    ));
    project.activities.push(cadence_core::model::Activity::new(
        frame,
        "Frame erection",
        4,
    ));
    let relationship_id = project.next_relationship_id();
    project
        .relationships
        .push(cadence_core::model::Relationship::new(
            relationship_id,
            site,
            foundation,
            cadence_core::model::LinkType::Fs,
            0,
        ));
    let relationship_id = project.next_relationship_id();
    project
        .relationships
        .push(cadence_core::model::Relationship::new(
            relationship_id,
            foundation,
            frame,
            cadence_core::model::LinkType::Fs,
            0,
        ));
    project
}

/// Turn a project name into a safe file stem for exported reports.
fn file_stem(name: &str) -> String {
    let mut stem = String::new();
    for character in name.chars() {
        if character.is_alphanumeric() || matches!(character, '-' | '_') {
            stem.push(character);
        } else if !stem.ends_with('-') {
            stem.push('-');
        }
    }
    let trimmed = stem.trim_matches(['-', '_']).to_string();
    if trimmed.is_empty() {
        "cadence-project".to_string()
    } else {
        trimmed
    }
}

/// Render a date for a table cell, using `-` when it is not known.
fn date_text(date: Option<Date>) -> String {
    date.map_or_else(|| "-".to_string(), |date| date.to_string())
}

/// Signed whole-day difference between a baseline date and the current date.
///
/// A positive value means the current date is later than the baseline.
fn day_variance(baseline: Option<Date>, current: Option<Date>) -> Option<i64> {
    Some(i64::from(
        current?.to_julian_day() - baseline?.to_julian_day(),
    ))
}

/// Render a signed variance, prefixing positive values with `+`.
fn variance_text(value: Option<i64>) -> String {
    match value {
        None => "-".to_string(),
        Some(value) if value > 0 => format!("+{value}"),
        Some(value) => value.to_string(),
    }
}

#[cfg(test)]
mod gantt_print_tests {
    #[test]
    fn pdf_image_page_path_compiles() {
        let mut pdf = cadence_core::pdf::Pdf::new();
        pdf.image_page(2, 2, vec![0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        let bytes = pdf.to_bytes();
        assert!(!bytes.is_empty());
    }
}

/// Format money held in minor units as a decimal amount.
fn format_money(minor_units: i64) -> String {
    let units = minor_units as f64 / 100.0;
    format!("{units:.2}")
}

/// Parse a decimal amount into minor currency units.
///
/// An empty string means "not recorded", so it yields `None` rather than 0.
fn parse_money(text: &str) -> Option<i64> {
    let value: f64 = text.parse().ok()?;
    if !value.is_finite() {
        return None;
    }
    Some((value * 100.0).round() as i64)
}

/// Parse an optional money field: `Some(None)` for empty (clear the value),
/// `Some(Some(v))` for a value, `None` when text is present but not a number.
fn parse_optional_money(text: &str) -> Option<Option<i64>> {
    if text.is_empty() {
        Some(None)
    } else {
        parse_money(text).map(Some)
    }
}

/// Parse an optional date field: `Some(None)` for empty, `Some(Some(date))` for
/// a value, `None` when text is present but not a date.
fn parse_optional_date(text: &str) -> Option<Option<Date>> {
    if text.is_empty() {
        Some(None)
    } else {
        parse_date(text).map(Some)
    }
}

/// Parse a percentage into basis points (0 to 10000).
///
/// An empty string means "not recorded".
fn parse_percent(text: &str) -> Option<Option<i64>> {
    if text.is_empty() {
        return Some(None);
    }
    let value: f64 = text.parse().ok()?;
    if !value.is_finite() || !(0.0..=100.0).contains(&value) {
        return None;
    }
    Some(Some((value * 100.0).round() as i64))
}

/// Format a performance index, or `n/a` when it is undefined.
fn format_index(value: Option<f64>) -> String {
    match value {
        Some(value) => format!("{value:.3}"),
        None => "n/a".to_string(),
    }
}

/// One row of the baseline variance table.
struct VarianceRow {
    activity: ActivityId,
    name: String,
    current_duration: u32,
    baseline_duration: u32,
    baseline_start: Option<Date>,
    baseline_finish: Option<Date>,
    current_start: Option<Date>,
    current_finish: Option<Date>,
}

impl VarianceRow {
    fn duration_variance(&self) -> i64 {
        i64::from(self.current_duration) - i64::from(self.baseline_duration)
    }

    fn start_variance(&self) -> Option<i64> {
        day_variance(self.baseline_start, self.current_start)
    }

    fn finish_variance(&self) -> Option<i64> {
        day_variance(self.baseline_finish, self.current_finish)
    }
}

/// Build one variance row per activity, pairing the baseline with the schedule.
fn variance_rows(project: &Project, schedule: &Schedule, baseline: &Baseline) -> Vec<VarianceRow> {
    project
        .activities
        .iter()
        .map(|activity| {
            let snapshot = baseline
                .snapshots
                .iter()
                .find(|snapshot| snapshot.activity_id == activity.id);
            let result = schedule.activity(activity.id);
            VarianceRow {
                activity: activity.id,
                name: activity.name.clone(),
                current_duration: activity.original_duration,
                baseline_duration: snapshot.map_or(0, |snapshot| snapshot.baseline_duration),
                baseline_start: snapshot.and_then(|snapshot| snapshot.baseline_start),
                baseline_finish: snapshot.and_then(|snapshot| snapshot.baseline_finish),
                current_start: result.map(|result| result.scheduled_start),
                current_finish: result.map(|result| result.scheduled_finish),
            }
        })
        .collect()
}

/// Units of one resource that are committed on each day that uses it.
fn resource_day_usage(
    histogram: &ResourceHistogram,
    resource_id: ResourceId,
) -> BTreeMap<Date, u32> {
    // Units are returned in basis points, the same scale the engine's
    // histogram carries, so a half-unit assignment counts as half.
    let mut usage = BTreeMap::new();
    for (date, assignments) in &histogram.entries {
        let units = assignments
            .iter()
            .filter(|assignment| assignment.resource_id == resource_id)
            .fold(0u32, |sum, assignment| sum.saturating_add(assignment.units));
        if units > 0 {
            usage.insert(*date, units);
        }
    }
    usage
}

/// One-line description of the Gantt canvas for screen readers and sighted
/// users alike.
fn gantt_summary(schedule: &Schedule) -> String {
    let count = schedule.activities.len();
    let noun = if count == 1 { "activity" } else { "activities" };
    format!(
        "Gantt chart: {count} {noun}, {} critical, {} to {}. \
         Red bars (marked !) are critical; the accent fill is recorded progress. \
         The Table view lists the same data as text.",
        schedule.critical_path.len(),
        schedule.project_start,
        schedule.project_finish
    )
}

/// What a Gantt bar drag changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GanttDragKind {
    /// Move the whole bar, preserving its working-day duration.
    Move,
    /// Move the start edge.
    ResizeStart,
    /// Move the finish edge.
    ResizeFinish,
}

/// An in-flight Gantt bar move/resize, held in the app state across frames.
///
/// The `original_*` dates and `origin_x` are frozen when the drag begins;
/// `day_offset` is recomputed from the pointer each frame, so the offset never
/// accumulates rounding error.
#[derive(Debug, Clone)]
struct GanttDrag {
    /// Activity whose bar is being dragged.
    activity: ActivityId,
    /// Which edge(s) the drag moves.
    kind: GanttDragKind,
    /// Pointer x where the drag began, in screen coordinates.
    origin_x: f32,
    /// Whole-day offset from the frozen dates, recomputed each frame.
    day_offset: i64,
    /// Scheduled start when the drag began.
    original_start: Date,
    /// Scheduled finish when the drag began.
    original_finish: Date,
}

/// Pointer distance, in pixels, from a bar edge that begins a resize.
const GANTT_EDGE_GRAB_PX: f32 = 6.0;

/// Hit-test a pointer press against a bar.
///
/// A press inside the bar body and clear of both ends moves the bar; a press
/// within [`GANTT_EDGE_GRAB_PX`] of an end resizes that end. A press outside
/// the bar's row band or beyond the grab distance is not a hit.
fn gantt_hit_test(bar: Rect, pos: Pos2) -> Option<GanttDragKind> {
    if pos.y < bar.min.y || pos.y > bar.max.y {
        return None;
    }
    if pos.x < bar.min.x - GANTT_EDGE_GRAB_PX || pos.x > bar.max.x + GANTT_EDGE_GRAB_PX {
        return None;
    }
    let from_left = pos.x - bar.min.x;
    let from_right = bar.max.x - pos.x;
    let near_left = from_left.abs() <= GANTT_EDGE_GRAB_PX;
    let near_right = from_right.abs() <= GANTT_EDGE_GRAB_PX;
    if near_left && near_right {
        // A short bar whose two grab zones overlap: the nearer end wins.
        Some(if from_left <= from_right {
            GanttDragKind::ResizeStart
        } else {
            GanttDragKind::ResizeFinish
        })
    } else if near_left {
        Some(GanttDragKind::ResizeStart)
    } else if near_right {
        Some(GanttDragKind::ResizeFinish)
    } else if pos.x >= bar.min.x && pos.x <= bar.max.x {
        Some(GanttDragKind::Move)
    } else {
        None
    }
}

/// Convert a horizontal pointer delta into a whole-day offset.
///
/// The result counts calendar days; the reschedule command re-anchors the
/// activity on its own calendar, so a delta landing on a non-working day snaps
/// forward rather than being discarded.
fn gantt_drag_day_delta(pixel_delta: f32, pixels_per_day: f32) -> i64 {
    if pixels_per_day <= 0.0 {
        return 0;
    }
    (pixel_delta / pixels_per_day).round() as i64
}

/// The status-bar reason a drag must be refused, when the activity is pinned.
///
/// `MustStartOn`/`MustFinishOn` anchor an activity to an exact date regardless
/// of network logic, so a manual drag cannot move it and is rejected.
fn gantt_drag_blocked(constraint: Constraint) -> Option<&'static str> {
    match constraint {
        Constraint::MustStartOn(_) => Some("activity is pinned with a must-start-on constraint"),
        Constraint::MustFinishOn(_) => Some("activity is pinned with a must-finish-on constraint"),
        _ => None,
    }
}

/// Where a Gantt bar label goes, given its measured width (F-02).
///
/// Centred when it fits the bar with 8 px of clearance, outside right of the
/// bar when the row has room for it, and otherwise ellipsised so a long name
/// never spills across neighbouring bars. The full text stays reachable
/// through a tooltip in every outside case.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GanttLabelPlacement {
    Centered,
    Outside,
    Ellipsised,
}

fn gantt_label_placement(galley_width: f32, bar_width: f32, row_room: f32) -> GanttLabelPlacement {
    if galley_width <= bar_width - 8.0 {
        GanttLabelPlacement::Centered
    } else if galley_width <= row_room {
        GanttLabelPlacement::Outside
    } else {
        GanttLabelPlacement::Ellipsised
    }
}

/// Pixel rectangle of a draggable activity bar, or `None` when the bar has no
/// single movable start/finish edge (summary roll-up or milestone).
#[allow(clippy::too_many_arguments)]
fn gantt_draggable_bar(
    rect: Rect,
    row: usize,
    row_height: f32,
    header_height: f32,
    origin: Date,
    origin_x: f32,
    pixels_per_day: f32,
    schedule: &Schedule,
    project: &Project,
    activity: &Activity,
) -> Option<Rect> {
    let is_summary = activity
        .wbs
        .and_then(|node| project.wbs.node(node))
        .map(|node| !node.children.is_empty())
        .unwrap_or(false);
    if is_summary || activity.original_duration == 0 {
        return None;
    }
    let result = schedule.activity(activity.id)?;
    let start_days = (result.scheduled_start.to_julian_day() - origin.to_julian_day()) as f32;
    let finish_days = (result.scheduled_finish.to_julian_day() - origin.to_julian_day()) as f32;
    let x0 = origin_x + start_days * pixels_per_day;
    let width = ((finish_days - start_days + 1.0) * pixels_per_day).max(6.0);
    let y = rect.min.y + header_height + row as f32 * row_height;
    Some(Rect::from_min_max(
        Pos2::new(x0, y + 2.0),
        Pos2::new(x0 + width, y + row_height - 2.0),
    ))
}

#[cfg(test)]
mod gantt_bar_drag_tests {
    use super::*;

    fn bar() -> Rect {
        Rect::from_min_max(Pos2::new(100.0, 40.0), Pos2::new(200.0, 56.0))
    }

    #[test]
    fn pressing_the_bar_body_moves_it() {
        assert_eq!(
            gantt_hit_test(bar(), Pos2::new(150.0, 48.0)),
            Some(GanttDragKind::Move)
        );
    }

    #[test]
    fn pressing_within_six_pixels_of_an_end_resizes_that_end() {
        assert_eq!(
            gantt_hit_test(bar(), Pos2::new(103.0, 48.0)),
            Some(GanttDragKind::ResizeStart)
        );
        assert_eq!(
            gantt_hit_test(bar(), Pos2::new(197.0, 48.0)),
            Some(GanttDragKind::ResizeFinish)
        );
    }

    #[test]
    fn pressing_outside_the_bar_row_is_not_a_hit() {
        assert_eq!(gantt_hit_test(bar(), Pos2::new(150.0, 39.0)), None);
        assert_eq!(gantt_hit_test(bar(), Pos2::new(150.0, 57.0)), None);
    }

    #[test]
    fn pressing_beyond_the_grab_distance_is_not_a_hit() {
        assert_eq!(gantt_hit_test(bar(), Pos2::new(90.0, 48.0)), None);
        assert_eq!(gantt_hit_test(bar(), Pos2::new(210.0, 48.0)), None);
    }

    #[test]
    fn the_nearer_end_wins_on_a_short_bar() {
        let short = Rect::from_min_max(Pos2::new(100.0, 40.0), Pos2::new(110.0, 56.0));
        assert_eq!(
            gantt_hit_test(short, Pos2::new(101.0, 48.0)),
            Some(GanttDragKind::ResizeStart)
        );
        assert_eq!(
            gantt_hit_test(short, Pos2::new(109.0, 48.0)),
            Some(GanttDragKind::ResizeFinish)
        );
    }

    #[test]
    fn a_pixel_delta_rounds_to_whole_days() {
        assert_eq!(gantt_drag_day_delta(0.0, 10.0), 0);
        assert_eq!(gantt_drag_day_delta(9.0, 10.0), 1);
        assert_eq!(gantt_drag_day_delta(-14.0, 10.0), -1);
        assert_eq!(gantt_drag_day_delta(25.0, 10.0), 3);
        assert_eq!(gantt_drag_day_delta(5.0, 0.0), 0);
    }

    #[test]
    fn mandatory_constraints_block_a_drag() {
        let day = Date::from_calendar_date(2026, Month::January, 5).expect("date");
        assert!(gantt_drag_blocked(Constraint::AsSoonAsPossible).is_none());
        assert!(gantt_drag_blocked(Constraint::StartNoEarlierThan(day)).is_none());
        assert!(gantt_drag_blocked(Constraint::MustStartOn(day)).is_some());
        assert!(gantt_drag_blocked(Constraint::MustFinishOn(day)).is_some());
    }

    #[test]
    fn a_label_that_fits_the_bar_minus_eight_is_centred() {
        assert_eq!(
            gantt_label_placement(40.0, 100.0, 500.0),
            GanttLabelPlacement::Centered
        );
        // Exactly 8 px of clearance counts as fitting.
        assert_eq!(
            gantt_label_placement(92.0, 100.0, 500.0),
            GanttLabelPlacement::Centered
        );
    }

    #[test]
    fn a_label_too_wide_for_the_bar_moves_outside_right() {
        assert_eq!(
            gantt_label_placement(93.0, 100.0, 500.0),
            GanttLabelPlacement::Outside
        );
    }

    #[test]
    fn a_label_with_no_row_room_is_ellipsised() {
        assert_eq!(
            gantt_label_placement(93.0, 100.0, 50.0),
            GanttLabelPlacement::Ellipsised
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn render_gantt(
    ui: &mut Ui,
    project: &mut Project,
    schedule: &mut Result<Schedule, String>,
    stack: &mut CommandStack,
    drag_start: &mut Option<usize>,
    status_message: &mut Option<String>,
    activities: &[Activity],
    _pixels_per_day: f32,
    pixels_per_day_out: &mut f32,
    drag_link_type_index: &mut usize,
    drag: &mut Option<GanttDrag>,
    status_date: Option<Date>,
    variant: ThemeVariant,
    selected_id: Option<ActivityId>,
    selected_out: &mut Option<ActivityId>,
    // Whether to highlight the longest path / driving chain (GUI-007).
    show_driving_chain: bool,
) -> bool {
    let tokens = DesignTokens::for_variant(variant);
    let current_schedule = match schedule.as_ref() {
        Ok(schedule) => schedule,
        Err(error) => {
            ui.colored_label(tokens.critical, format!("Schedule error: {error}"));
            return false;
        }
    };

    // ─── DRIVING CHAIN COMPUTATION (GUI-007) ───
    // If the toggle is on, compute the set of activities on the longest
    // path / driving chain from project start to finish. This is the chain
    // of activities where each drives the next — distinct from the critical
    // path (zero total float). We find it by starting from terminal
    // activities (no successors) that finish at the project finish, then
    // walking backwards through "driving" relationships: a link drives its
    // successor when the successor's early date equals the predecessor's
    // early date for that link type (FS: succ.early_start == pred.early_finish;
    // SS: succ.early_start == pred.early_start; FF: succ.early_finish ==
    // pred.early_finish; SF: succ.early_finish == pred.early_start).
    let driving_chain: std::collections::HashSet<ActivityId> = if show_driving_chain {
        use std::collections::{HashMap, HashSet};
        let schedule_map: HashMap<ActivityId, &cadence_core::engine::ActivitySchedule> =
            current_schedule
                .activities
                .iter()
                .map(|a| (a.id, a))
                .collect();
        // Build successor map for each activity (from project relationships).
        let mut succ_map: HashMap<ActivityId, Vec<&cadence_core::model::Relationship>> =
            HashMap::new();
        for rel in &project.relationships {
            succ_map.entry(rel.predecessor).or_default().push(rel);
        }
        // Find terminal activities: those with no successors in the project,
        // or those that finish at the project finish (the "end" of the chain).
        let mut terminals: Vec<ActivityId> = current_schedule
            .activities
            .iter()
            .filter(|a| {
                !succ_map.contains_key(&a.id) || a.early_finish == current_schedule.project_finish
            })
            .map(|a| a.id)
            .collect();
        // If no terminals found (should not happen), fall back to all activities.
        if terminals.is_empty() {
            terminals = current_schedule.activities.iter().map(|a| a.id).collect();
        }
        let mut visited = HashSet::new();
        // Walk backwards from each terminal through driving predecessors.
        for terminal in terminals {
            let mut stack = vec![terminal];
            while let Some(current) = stack.pop() {
                if !visited.insert(current) {
                    continue;
                }
                // Look at all predecessors of this activity.
                for rel in &project.relationships {
                    if rel.successor == current {
                        if let (Some(pred_sched), Some(succ_sched)) = (
                            schedule_map.get(&rel.predecessor),
                            schedule_map.get(&rel.successor),
                        ) {
                            let drives = match rel.link_type {
                                cadence_core::model::LinkType::Fs => {
                                    succ_sched.early_start == pred_sched.early_finish
                                }
                                cadence_core::model::LinkType::Ss => {
                                    succ_sched.early_start == pred_sched.early_start
                                }
                                cadence_core::model::LinkType::Ff => {
                                    succ_sched.early_finish == pred_sched.early_finish
                                }
                                cadence_core::model::LinkType::Sf => {
                                    succ_sched.early_finish == pred_sched.early_start
                                }
                            };
                            if drives {
                                stack.push(rel.predecessor);
                            }
                        }
                    }
                }
            }
        }
        visited
    } else {
        HashSet::new()
    };

    let origin = project.start_date;
    let finish = current_schedule.project_finish;
    let row_height = 20.0;
    let header_height = 44.0;
    let total_height = activities.len() as f32 * row_height + header_height;
    let summary = gantt_summary(current_schedule);
    ui.label(&summary);
    ui.horizontal(|ui| {
        ui.label("Zoom");
        if ui
            .button("−")
            .on_hover_text("Zoom out (Ctrl+Minus)")
            .clicked()
        {
            *pixels_per_day_out = (*pixels_per_day_out / 1.25).clamp(2.0, 60.0);
        }
        if ui
            .button("+")
            .on_hover_text("Zoom in (Ctrl+Plus)")
            .clicked()
        {
            *pixels_per_day_out = (*pixels_per_day_out * 1.25).clamp(2.0, 60.0);
        }
        if ui
            .button("Reset")
            .on_hover_text("Reset zoom (Ctrl+0)")
            .clicked()
        {
            *pixels_per_day_out = 14.0;
        }
        ui.label(
            egui::RichText::new(format!("{:.0}%", *pixels_per_day_out / 14.0 * 100.0))
                .font(egui::FontId::monospace(11.0)),
        );
        ui.separator();
        let drag_link_label = ui.label("Drag new link as:");
        ComboBox::from_id_salt("drag_link_type")
            .selected_text(link_type_label(*drag_link_type_index))
            .show_ui(ui, |ui| {
                for (index, label) in LINK_TYPE_LABELS.iter().enumerate() {
                    ui.selectable_value(drag_link_type_index, index, *label);
                }
            })
            .response
            .labelled_by(drag_link_label.id);
    });

    // Apply the (possibly just-changed) zoom before drawing so a button press
    // takes effect in the same frame instead of the next.
    let pixels_per_day = *pixels_per_day_out;
    // Origin pad (F-02): the visible window starts max(14 days, 48 px) before
    // the project start date, so day-zero bars and the month band that
    // contains them are never clipped by the panel edge. The +1 day of slack
    // keeps the finish edge of the last scheduled day inside the width.
    let pad_days = (((48.0 / pixels_per_day.max(1.0)).ceil() as i64) + 1).max(14);
    let total_days =
        (finish.to_julian_day() - origin.to_julian_day()).max(1) as f32 + 2.0 + pad_days as f32;
    let timeline_width = total_days * pixels_per_day;

    let mut pending_link = None;
    let mut pending_reschedule = None;
    ScrollArea::both().show(ui, |ui| {
        let (rect, response) = ui.allocate_exact_size(
            Vec2::new(timeline_width, total_height),
            Sense::click_and_drag(),
        );
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Unknown, true, summary.as_str()));
        let mut painter = ui.painter_at(rect);
        let clip = ui.clip_rect().intersect(rect);
        painter.set_clip_rect(clip);
        // Day zero (the project start) sits this far right of the panel edge;
        // the strip left of it is the origin pad (F-02).
        let origin_x = rect.min.x + pad_days as f32 * pixels_per_day;

        // Two-tier timescale header (V6): coarse bands above fine bands
        let palette = design::palette(variant);

        // Fine timescale header (days/weeks) - weekly hairlines
        let grid_color = palette.grid;
        let mut week_origin = origin - time::Duration::days(pad_days);
        while week_origin < finish {
            if week_origin > origin {
                let x = origin_x
                    + (week_origin.to_julian_day() - origin.to_julian_day()) as f32
                        * pixels_per_day;
                if x >= rect.min.x && x <= rect.max.x {
                    painter.line_segment(
                        [Pos2::new(x, rect.min.y), Pos2::new(x, rect.max.y)],
                        egui::Stroke::new(1.0, grid_color),
                    );
                }
            }
            match project.calendar.add_working_days(week_origin, 5) {
                Ok(next) if next.to_julian_day() > week_origin.to_julian_day() => {
                    week_origin = next;
                }
                _ => break,
            }
        }
        let now = today();
        if now >= origin && now <= finish {
            let x =
                origin_x + (now.to_julian_day() - origin.to_julian_day()) as f32 * pixels_per_day;
            painter.line_segment(
                [Pos2::new(x, rect.min.y), Pos2::new(x, rect.max.y)],
                egui::Stroke::new(2.0, ACCENT),
            );
            // A downward marker at the top of the line, so the today stroke
            // reads as a shape cue and not by colour alone.
            let marker = vec![
                Pos2::new(x - 4.0, rect.min.y + 1.0),
                Pos2::new(x + 4.0, rect.min.y + 1.0),
                Pos2::new(x, rect.min.y + 7.0),
            ];
            painter.add(egui::Shape::convex_polygon(
                marker,
                ACCENT,
                egui::Stroke::NONE,
            ));
        }

        // Status date line: dotted indicator for EVM/earned value status
        // Different from today line - shows the date values are computed against
        if let Some(status) = status_date {
            if status >= origin && status <= finish {
                let x = origin_x
                    + (status.to_julian_day() - origin.to_julian_day()) as f32 * pixels_per_day;
                // Dotted line with small markers
                let stroke = egui::Stroke::new(1.0, palette.status_date);
                let dash_pattern = 4.0;
                let mut current_y = rect.min.y + header_height;
                while current_y < rect.max.y {
                    let y1 = current_y;
                    let y2 = (current_y + dash_pattern).min(rect.max.y);
                    painter.line_segment([Pos2::new(x, y1), Pos2::new(x, y2)], stroke);
                    current_y += dash_pattern * 2.0;
                }
            }
        }

        // Non-working day shading: tint columns for weekends/holidays so the
        // working calendar reads off the canvas without extra chrome. Drawn
        // before bars and arrows so it stays in the background.
        // Improved visibility: use 45% opacity for better contrast.
        let non_working_fill = design::translucent(palette.non_working, 45);
        for day in 0..=(total_days as i32) {
            let date = Date::from_julian_day(origin.to_julian_day() + day).unwrap_or(origin);
            if project.calendar.is_working_day(date) {
                continue;
            }
            let x = origin_x + day as f32 * pixels_per_day;
            let x_end = x + pixels_per_day;
            if x_end < clip.min.x || x > clip.max.x {
                continue;
            }
            let col = Rect::from_min_max(
                Pos2::new(x, rect.min.y + header_height),
                Pos2::new(x_end, rect.max.y),
            );
            painter.rect_filled(col, 0.0, non_working_fill);
        }
        // Shade the header band cells for non-working days (reinforces the
        // column tint in the date tick area).
        for day in 0..=(total_days as i32) {
            let date = Date::from_julian_day(origin.to_julian_day() + day).unwrap_or(origin);
            if project.calendar.is_working_day(date) {
                continue;
            }
            let x = origin_x + day as f32 * pixels_per_day;
            let x_end = x + pixels_per_day;
            if x_end < clip.min.x || x > clip.max.x {
                continue;
            }
            let cell = Rect::from_min_max(
                Pos2::new(x, rect.min.y),
                Pos2::new(x_end, rect.min.y + header_height),
            );
            painter.rect_filled(cell, 0.0, non_working_fill);
        }

        // Drag-to-create dependency links.
        if response.drag_started() {
            if let Some(pos) = ui.ctx().input(|i| i.pointer.interact_pos()) {
                let row = ((pos.y - rect.min.y - header_height) / row_height).floor() as usize;
                if row < activities.len() {
                    *drag_start = Some(row);
                }
            }
        }

        if let Some(start_row) = *drag_start {
            if start_row < activities.len() {
                if let Some(pos) = ui.ctx().input(|i| i.pointer.interact_pos()) {
                    let start_y = rect.min.y
                        + header_height
                        + start_row as f32 * row_height
                        + row_height / 2.0;
                    let start_activity = &activities[start_row];
                    if let Some(result) = current_schedule.activity(start_activity.id) {
                        let start_days = (result.scheduled_finish.to_julian_day()
                            - origin.to_julian_day())
                            as f32;
                        let start_x = origin_x + (start_days + 1.0) * pixels_per_day;
                        painter.line_segment(
                            [Pos2::new(start_x, start_y), pos],
                            egui::Stroke::new(1.5, palette.warn),
                        );
                    }
                }
            }
        }

        if response.drag_stopped() {
            if let Some(active) = drag.take() {
                if active.day_offset != 0 {
                    pending_reschedule = Some(active);
                }
            } else if let Some(start_row) = drag_start.take() {
                if let Some(pos) = ui.ctx().input(|i| i.pointer.interact_pos()) {
                    let end_row =
                        ((pos.y - rect.min.y - header_height) / row_height).floor() as usize;
                    if end_row < activities.len() && end_row != start_row {
                        pending_link = Some((start_row, end_row));
                    }
                }
            }
        }

        // Visible row window for virtualised drawing, computed before the drag
        // hit-test and the row loop so both share one range.
        let first_row = ((clip.min.y - rect.min.y - header_height) / row_height)
            .floor()
            .max(0.0) as usize;
        let last_row = ((clip.max.y - rect.min.y - header_height) / row_height)
            .ceil()
            .max(0.0) as usize
            + 1;
        let last_row = last_row.min(activities.len());

        // In-flight drag handling: hit-test on pointer down, update offset on
        // pointer move, preview the new bar position.
        if let Some(active) = drag.as_mut() {
            if let Some(pos) = ui.ctx().input(|i| i.pointer.interact_pos()) {
                active.day_offset = gantt_drag_day_delta(pos.x - active.origin_x, pixels_per_day);
            }
        }

        // Bar drag start: hit-test against existing bars when the user presses
        // on a bar (not on the row background). We only start a bar drag if
        // the pointer is over a draggable bar.
        if response.drag_started() && drag.is_none() {
            if let Some(pos) = ui.ctx().input(|i| i.pointer.interact_pos()) {
                for (row, activity) in activities.iter().enumerate() {
                    if row < first_row || row >= last_row {
                        continue;
                    }
                    if let Some(bar) = gantt_draggable_bar(
                        rect,
                        row,
                        row_height,
                        header_height,
                        origin,
                        origin_x,
                        pixels_per_day,
                        current_schedule,
                        project,
                        activity,
                    ) {
                        if let Some(kind) = gantt_hit_test(bar, pos) {
                            // Check for mandatory constraints that block manual drag
                            if let Some(reason) = gantt_drag_blocked(activity.constraint) {
                                *status_message = Some(reason.to_string());
                            } else if let Some(result) = current_schedule.activity(activity.id) {
                                *drag = Some(GanttDrag {
                                    activity: activity.id,
                                    kind,
                                    origin_x: pos.x,
                                    day_offset: 0,
                                    original_start: result.scheduled_start,
                                    original_finish: result.scheduled_finish,
                                });
                            }
                            break;
                        }
                    }
                }
            }
        }

        // Escape cancels an in-flight bar drag.
        if drag.is_some() && ui.ctx().input(|input| input.key_pressed(egui::Key::Escape)) {
            *drag = None;
        }

        // Zoom with Ctrl + wheel. Consume the scroll so the parent
        // ScrollArea does not also scroll the canvas while we zoom.
        if response.hovered() {
            let scroll = ui.ctx().input(|input| input.smooth_scroll_delta.y);
            if scroll != 0.0 && ui.ctx().input(|input| input.modifiers.ctrl) {
                *pixels_per_day_out =
                    (*pixels_per_day_out * (1.0 + scroll * 0.001)).clamp(2.0, 60.0);
                ui.ctx()
                    .input_mut(|input| input.smooth_scroll_delta = Vec2::ZERO);
            }
        }

        // Two-tier timescale driven by the zoom level, from the shared
        // `timescale_bands` helper: a coarse band (month/quarter/year) on the
        // top row and a fine band (day/week) below it. Tiers are chosen by the
        // helper; this draw code only maps bands to pixels.
        let (major_bands, minor_bands) = cadence_core::engine::timescale_bands(
            origin - time::Duration::days(pad_days),
            finish,
            f64::from(pixels_per_day),
        );
        let major_top = rect.min.y;
        let major_bottom = rect.min.y + header_height / 2.0;
        let minor_bottom = rect.min.y + header_height;
        for band in &major_bands {
            let x0 = origin_x
                + (band.start.to_julian_day() - origin.to_julian_day()) as f32 * pixels_per_day;
            let x1 = origin_x
                + (band.end.to_julian_day() + 1 - origin.to_julian_day()) as f32 * pixels_per_day;
            if x1 < clip.min.x || x0 > clip.max.x {
                continue;
            }
            if x1 - x0 >= 30.0 {
                painter.text(
                    Pos2::new((x0 + x1) / 2.0, (major_top + major_bottom) / 2.0),
                    Align2::CENTER_CENTER,
                    &band.label,
                    egui::FontId::proportional(10.0),
                    palette.text_muted,
                );
            }
            painter.line_segment(
                [Pos2::new(x0, major_top), Pos2::new(x0, minor_bottom)],
                egui::Stroke::new(1.0, palette.grid),
            );
        }
        painter.line_segment(
            [
                Pos2::new(rect.min.x, major_bottom),
                Pos2::new(rect.max.x, major_bottom),
            ],
            egui::Stroke::new(1.0, palette.grid),
        );
        for band in &minor_bands {
            let x0 = origin_x
                + (band.start.to_julian_day() - origin.to_julian_day()) as f32 * pixels_per_day;
            let x1 = origin_x
                + (band.end.to_julian_day() + 1 - origin.to_julian_day()) as f32 * pixels_per_day;
            if x1 < clip.min.x || x0 > clip.max.x {
                continue;
            }
            if x1 - x0 >= 26.0 {
                painter.text(
                    Pos2::new((x0 + x1) / 2.0, (major_bottom + minor_bottom) / 2.0),
                    Align2::CENTER_CENTER,
                    &band.label,
                    egui::FontId::monospace(9.0),
                    palette.text_muted,
                );
            }
            painter.line_segment(
                [Pos2::new(x0, major_bottom), Pos2::new(x0, minor_bottom)],
                egui::Stroke::new(1.0, palette.grid),
            );
        }

        for (row, activity) in activities.iter().enumerate().take(last_row).skip(first_row) {
            let y = rect.min.y + header_height + row as f32 * row_height;
            if let Some(result) = current_schedule.activity(activity.id) {
                // Baseline ghost bar behind the live bar when baselines exist.
                if let Some(baseline) = project.baselines.last() {
                    if let Some(snapshot) = baseline.snapshot(activity.id) {
                        if let (Some(bs), Some(bf)) =
                            (snapshot.baseline_start, snapshot.baseline_finish)
                        {
                            let b_start = (bs.to_julian_day() - origin.to_julian_day()) as f32;
                            let b_finish = (bf.to_julian_day() - origin.to_julian_day()) as f32;
                            let bx0 = origin_x + b_start * pixels_per_day;
                            let bwidth = ((b_finish - b_start + 1.0) * pixels_per_day).max(6.0);
                            let bx1 = bx0 + bwidth;
                            let ghost = Rect::from_min_max(
                                Pos2::new(bx0, y + 4.0),
                                Pos2::new(bx1, y + row_height - 4.0),
                            );
                            let variance_days =
                                result.scheduled_finish.to_julian_day() - bf.to_julian_day();
                            let tint = design::variance_color(Some(variance_days as i64), variant);
                            let ghost_color = design::translucent(tint, 90);
                            painter.rect_filled(ghost, 2.0, ghost_color);
                        }
                    }
                }
                let start_days =
                    (result.scheduled_start.to_julian_day() - origin.to_julian_day()) as f32;
                let finish_days =
                    (result.scheduled_finish.to_julian_day() - origin.to_julian_day()) as f32;
                let x0 = origin_x + start_days * pixels_per_day;
                let width = ((finish_days - start_days + 1.0) * pixels_per_day).max(6.0);
                let x1 = x0 + width;
                let bar =
                    Rect::from_min_max(Pos2::new(x0, y + 2.0), Pos2::new(x1, y + row_height - 2.0));
                let is_summary = activity
                    .wbs
                    .and_then(|node| project.wbs.node(node))
                    .map(|node| !node.children.is_empty())
                    .unwrap_or(false);
                let is_milestone = !is_summary && activity.original_duration == 0;
                let bar = if is_summary {
                    if let Some(node) = activity.wbs {
                        let mut min_start: Option<Date> = None;
                        let mut max_finish: Option<Date> = None;
                        for other in activities {
                            let in_subtree = other
                                .wbs
                                .map(|on| on == node || project.wbs.is_ancestor(node, on))
                                .unwrap_or(false);
                            if !in_subtree {
                                continue;
                            }
                            if let Some(res) = current_schedule.activity(other.id) {
                                let s = res.scheduled_start;
                                min_start =
                                    Some(
                                        min_start
                                            .map_or(s, |cur: Date| if s < cur { s } else { cur }),
                                    );
                                let f = res.scheduled_finish;
                                max_finish =
                                    Some(
                                        max_finish
                                            .map_or(f, |cur: Date| if f > cur { f } else { cur }),
                                    );
                            }
                        }
                        let s = min_start.unwrap_or(origin);
                        let f = max_finish.unwrap_or(origin);
                        let sx = origin_x
                            + (s.to_julian_day() - origin.to_julian_day()) as f32 * pixels_per_day;
                        let fx = origin_x
                            + (f.to_julian_day() - origin.to_julian_day()) as f32 * pixels_per_day
                            + pixels_per_day;
                        Rect::from_min_max(
                            Pos2::new(sx, y + 1.0),
                            Pos2::new(fx.max(sx + 6.0), y + row_height - 1.0),
                        )
                    } else {
                        bar
                    }
                } else {
                    bar
                };
                // Driving chain gets a distinct visual: accent fill with a
                // heavier chain stroke so it reads as one path. Critical
                // activities keep their red; non-critical driving-chain
                // activities get the accent fill.
                let on_driving_chain = driving_chain.contains(&activity.id);
                let color = if selected_id == Some(activity.id) {
                    tokens.accent
                } else if is_summary {
                    tokens.normal
                } else if result.critical {
                    tokens.critical
                } else if on_driving_chain {
                    tokens.accent
                } else {
                    tokens.normal
                };
                if is_milestone {
                    let cx = origin_x + (finish_days + 0.5) * pixels_per_day;
                    let cy = y + row_height / 2.0;
                    let size = row_height * 0.7;
                    let half = size / 2.0;
                    let points = vec![
                        Pos2::new(cx, cy - half),
                        Pos2::new(cx + half, cy),
                        Pos2::new(cx, cy + half),
                        Pos2::new(cx - half, cy),
                    ];
                    // Driving chain milestones get the accent colour so they join
                    // the visual chain.
                    let on_driving_chain = driving_chain.contains(&activity.id);
                    let milestone_color = if result.critical {
                        tokens.critical
                    } else if on_driving_chain {
                        tokens.accent
                    } else {
                        tokens.normal
                    };
                    let milestone_stroke = if on_driving_chain && !result.critical {
                        egui::Stroke::new(
                            design_tokens::PathStyle::DrivingChain.chain_stroke_width(),
                            tokens.accent,
                        )
                    } else {
                        egui::Stroke::new(2.0, palette.panel)
                    };
                    painter.add(egui::Shape::Path(egui::epaint::PathShape::convex_polygon(
                        points,
                        milestone_color,
                        egui::epaint::PathStroke::new(
                            milestone_stroke.width,
                            milestone_stroke.color,
                        ),
                    )));
                } else {
                    painter.rect_filled(bar, 2.0, color);
                    // Driving chain (non-critical): render a heavier accent
                    // border so the chain reads as one continuous path.
                    if on_driving_chain && !result.critical {
                        let chain_stroke = egui::Stroke::new(
                            design_tokens::PathStyle::DrivingChain.chain_stroke_width(),
                            tokens.accent,
                        );
                        painter.rect_stroke(bar, 2.0, chain_stroke, egui::StrokeKind::Inside);
                    }
                    if is_summary {
                        painter.line_segment(
                            [
                                Pos2::new(bar.min.x, bar.min.y),
                                Pos2::new(bar.min.x, bar.max.y),
                            ],
                            egui::Stroke::new(2.0, palette.panel),
                        );
                        painter.line_segment(
                            [
                                Pos2::new(bar.max.x, bar.min.y),
                                Pos2::new(bar.max.x, bar.max.y),
                            ],
                            egui::Stroke::new(2.0, palette.panel),
                        );
                    }

                    // Progress overlay: the completed share of the bar is drawn in
                    // the accent so recorded progress stays visible over either
                    // bar colour in both themes.
                    if let Some(percent) = activity.percent_complete {
                        if percent > 0 {
                            let fraction = percent.clamp(0, 10_000) as f32 / 10_000.0;
                            let progress = Rect::from_min_max(
                                bar.min,
                                Pos2::new(bar.min.x + bar.width() * fraction, bar.max.y),
                            );
                            painter.rect_filled(progress, 2.0, tokens.accent);
                        }
                    }

                    // Progress line: a vertical rule at the percent-complete
                    // position, with a tick at the recorded actual start, so
                    // in-progress work reads even where the accent fill is
                    // faint. Both are clipped to the bar's own extent.
                    if let Some(percent) = activity.percent_complete {
                        if percent > 0 && percent < 10_000 {
                            let fraction = percent.clamp(0, 10_000) as f32 / 10_000.0;
                            let progress_x = bar.min.x + bar.width() * fraction;
                            painter.line_segment(
                                [
                                    Pos2::new(progress_x, bar.min.y),
                                    Pos2::new(progress_x, bar.max.y),
                                ],
                                egui::Stroke::new(1.5, palette.panel),
                            );
                            if let Some(actual_start) = activity.actual_start {
                                let start_days =
                                    (actual_start.to_julian_day() - origin.to_julian_day()) as f32;
                                let actual_x = (origin_x + start_days * pixels_per_day)
                                    .clamp(bar.min.x, bar.max.x);
                                painter.line_segment(
                                    [
                                        Pos2::new(actual_x, bar.min.y),
                                        Pos2::new(actual_x, bar.max.y),
                                    ],
                                    egui::Stroke::new(1.0, palette.text_muted),
                                );
                            }
                        }
                    }

                    // Constraint markers: dashed lines at constrained edges for
                    // MustStartOn/MustFinishOn constraints. These visual markers help
                    // users understand when a task has a fixed-date constraint.
                    use cadence_core::model::Constraint;
                    if matches!(
                        activity.constraint,
                        Constraint::MustStartOn(_) | Constraint::MustFinishOn(_)
                    ) {
                        let constraint_date = activity
                            .constraint
                            .date()
                            .expect("MustStartOn/MustFinishOn always carry a date");
                        let constraint_x_start =
                            (constraint_date.to_julian_day() - origin.to_julian_day()) as f32
                                * pixels_per_day;
                        let constraint_x = origin_x + constraint_x_start;

                        // Only draw if the constraint date is within or adjacent to the bar
                        if constraint_x >= bar.min.x - pixels_per_day
                            && constraint_x <= bar.max.x + pixels_per_day
                        {
                            // Dashed line marker at the constraint
                            let stroke =
                                egui::Stroke::new(1.0, design::translucent(palette.critical, 180));
                            // Draw a small dashed marker with dots
                            let marker_length = 8.0;
                            let start_y = bar.min.y + 2.0;
                            let end_y = bar.max.y - 2.0;

                            // Draw short dashes
                            for offset in [0.0, marker_length / 2.0] {
                                painter.line_segment(
                                    [
                                        Pos2::new(constraint_x, start_y + offset),
                                        Pos2::new(constraint_x, end_y - offset),
                                    ],
                                    stroke,
                                );
                            }

                            // Add a small diamond marker at the start of the constraint
                            let diamond_size = 4.0;
                            let diamond_center = Pos2::new(constraint_x, (start_y + end_y) / 2.0);
                            let diamond_points = vec![
                                Pos2::new(diamond_center.x, diamond_center.y - diamond_size / 2.0),
                                Pos2::new(diamond_center.x + diamond_size / 2.0, diamond_center.y),
                                Pos2::new(diamond_center.x, diamond_center.y + diamond_size / 2.0),
                                Pos2::new(diamond_center.x - diamond_size / 2.0, diamond_center.y),
                            ];
                            painter.add(egui::Shape::Path(
                                egui::epaint::PathShape::convex_polygon(
                                    diamond_points,
                                    palette.critical,
                                    egui::epaint::PathStroke::new(1.0, palette.critical),
                                ),
                            ));
                        }
                    }
                }

                let depth = activity
                    .wbs
                    .and_then(|node| project.wbs.depth(node))
                    .unwrap_or(0);
                let indent = "  ".repeat(depth.saturating_sub(1));
                let bar_label = if is_summary {
                    format!("{}▸ {}", indent, activity.name)
                } else if result.critical {
                    format!("{}! {}", indent, activity.name)
                } else {
                    format!("{}{}", indent, activity.name)
                };
                // Label placement (F-02): measure the label first, then
                // centre it inside the bar when it fits with 8 px clearance,
                // place it outside right in text colour when the row has
                // room, or ellipsis it against the row. Outside placements
                // carry the full name on a tooltip; inside labels keep the
                // panel colour for contrast against the bar fill.
                let label_font = egui::FontId::proportional(10.0);
                let label_pos_y = y + row_height / 2.0;
                if is_milestone {
                    let cx = origin_x + (finish_days + 0.5) * pixels_per_day;
                    painter.text(
                        Pos2::new(cx + (row_height * 0.7) / 2.0 + 4.0, label_pos_y),
                        Align2::LEFT_CENTER,
                        &bar_label,
                        label_font,
                        palette.text,
                    );
                } else {
                    let galley =
                        painter.layout_no_wrap(bar_label.clone(), label_font.clone(), palette.text);
                    let row_room = rect.max.x - bar.max.x - 4.0;
                    let outside: Option<Arc<egui::Galley>> =
                        match gantt_label_placement(galley.size().x, bar.width(), row_room) {
                            GanttLabelPlacement::Centered => {
                                painter.text(
                                    bar.center(),
                                    Align2::CENTER_CENTER,
                                    &bar_label,
                                    label_font,
                                    palette.panel,
                                );
                                None
                            }
                            GanttLabelPlacement::Outside => Some(galley),
                            GanttLabelPlacement::Ellipsised => {
                                let mut job = egui::text::LayoutJob::simple(
                                    bar_label.clone(),
                                    label_font,
                                    palette.text,
                                    row_room,
                                );
                                job.wrap = egui::text::TextWrapping::truncate_at_width(row_room);
                                Some(painter.layout_job(job))
                            }
                        };
                    if let Some(galley) = outside {
                        let pos = Pos2::new(bar.max.x + 4.0, label_pos_y - galley.size().y / 2.0);
                        painter.galley(pos, galley.clone(), palette.text);
                        let label_rect = Rect::from_min_size(pos, galley.size());
                        ui.interact(
                            label_rect,
                            egui::Id::unique(("gantt_label", activity.id)),
                            Sense::hover(),
                        )
                        .on_hover_text(&bar_label);
                    }
                }

                // Click-to-select: clicking a bar selects its activity. A
                // drag on the bar is drag-to-link, so only a plain click (no
                // drag) selects.
                let bar_row = Rect::from_min_max(
                    Pos2::new(rect.min.x, y),
                    Pos2::new(rect.max.x, y + row_height),
                );
                let row_response = ui.interact(
                    bar_row,
                    egui::Id::unique(("gantt_row", activity.id)),
                    Sense::click(),
                );
                if row_response.clicked() && !response.drag_started() {
                    *selected_out = Some(activity.id);
                }
            }
        }

        // Drag preview: the bar's requested position while a move/resize is in
        // flight, in a warning-token colour so it never reads as a real bar.
        if let Some(active) = drag.as_ref() {
            if let Some(row) = activities.iter().position(|a| a.id == active.activity) {
                let delta = active.day_offset as f32;
                let orig_start =
                    (active.original_start.to_julian_day() - origin.to_julian_day()) as f32;
                let orig_finish =
                    (active.original_finish.to_julian_day() - origin.to_julian_day()) as f32;
                let (start_days, finish_days) = match active.kind {
                    GanttDragKind::Move => (orig_start + delta, orig_finish + delta),
                    GanttDragKind::ResizeStart => (orig_start + delta, orig_finish),
                    GanttDragKind::ResizeFinish => (orig_start, orig_finish + delta),
                };
                let finish_days = finish_days.max(start_days);
                let y = rect.min.y + header_height + row as f32 * row_height;
                let x0 = origin_x + start_days * pixels_per_day;
                let width = ((finish_days - start_days + 1.0) * pixels_per_day).max(6.0);
                let preview = Rect::from_min_max(
                    Pos2::new(x0, y + 2.0),
                    Pos2::new(x0 + width, y + row_height - 2.0),
                );
                let fill = design::translucent(palette.warn, 140);
                painter.rect_filled(preview, 2.0, fill);
                let edge = egui::Stroke::new(1.5, palette.warn);
                for (a, b) in [
                    (preview.left_top(), preview.right_top()),
                    (preview.left_bottom(), preview.right_bottom()),
                    (preview.left_top(), preview.left_bottom()),
                    (preview.right_top(), preview.right_bottom()),
                ] {
                    painter.line_segment([a, b], edge);
                }
            }
        }

        // Dependency arrows. Build the id→row index once per frame so the
        // relationship pass is O(relationships) instead of O(activities ×
        // relationships) — the latter froze the canvas on large programmes.
        let row_of: BTreeMap<ActivityId, usize> = activities
            .iter()
            .enumerate()
            .map(|(row, activity)| (activity.id, row))
            .collect();
        for relationship in &project.relationships {
            let (Some(&pred_row), Some(&succ_row)) = (
                row_of.get(&relationship.predecessor),
                row_of.get(&relationship.successor),
            ) else {
                continue;
            };
            let pred_visible = pred_row >= first_row && pred_row < last_row;
            let succ_visible = succ_row >= first_row && succ_row < last_row;
            if !pred_visible && !succ_visible {
                continue;
            }
            let Some(pred_result) = current_schedule.activity(relationship.predecessor) else {
                continue;
            };
            let Some(succ_result) = current_schedule.activity(relationship.successor) else {
                continue;
            };
            // Anchor the arrow at the dates the link drives: finish-to-start
            // and finish-to-finish leave the predecessor finish edge;
            // start-to-start and start-to-finish leave the predecessor start
            // edge. The successor end lands on its start or finish edge
            // respectively. Finish edges sit one day right of the date.
            let (pred_from_start, succ_at_finish) = match relationship.link_type {
                LinkType::Fs => (false, false),
                LinkType::Ss => (true, false),
                LinkType::Ff => (false, true),
                LinkType::Sf => (true, true),
            };
            let pred_date = if pred_from_start {
                pred_result.scheduled_start
            } else {
                pred_result.scheduled_finish
            };
            let succ_date = if succ_at_finish {
                succ_result.scheduled_finish
            } else {
                succ_result.scheduled_start
            };
            let pred_days = (pred_date.to_julian_day() - origin.to_julian_day()) as f32;
            let succ_days = (succ_date.to_julian_day() - origin.to_julian_day()) as f32;
            let pred_offset = if pred_from_start { 0.0 } else { 1.0 };
            let succ_offset = if succ_at_finish { 1.0 } else { 0.0 };
            let x0 = origin_x + (pred_days + pred_offset) * pixels_per_day;
            let x1 = origin_x + (succ_days + succ_offset) * pixels_per_day;
            let y0 = rect.min.y + header_height + pred_row as f32 * row_height + row_height / 2.0;
            let y1 = rect.min.y + header_height + succ_row as f32 * row_height + row_height / 2.0;
            let mid_x = (x0 + x1) / 2.0;
            let stroke = egui::Stroke::new(1.0, palette.grid);
            painter.line_segment([Pos2::new(x0, y0), Pos2::new(mid_x, y0)], stroke);
            painter.line_segment([Pos2::new(mid_x, y0), Pos2::new(mid_x, y1)], stroke);
            painter.line_segment([Pos2::new(mid_x, y1), Pos2::new(x1, y1)], stroke);
            // Arrowhead at successor end
            let arrow_size = 6.0;
            let direction = if x1 >= x0 { 1.0 } else { -1.0 };
            let arrow_points = vec![
                Pos2::new(x1, y1),
                Pos2::new(x1 - direction * arrow_size, y1 - arrow_size / 2.0),
                Pos2::new(x1 - direction * arrow_size, y1 + arrow_size / 2.0),
            ];
            painter.add(egui::Shape::Path(egui::epaint::PathShape::convex_polygon(
                arrow_points,
                palette.grid,
                egui::epaint::PathStroke::new(1.0, palette.grid),
            )));
            // Lag label: signed, and on a small badge so it stays legible
            // where it crosses the grid hairlines.
            if relationship.lag != 0 {
                let lag_text = if relationship.lag > 0 {
                    format!("+{}d", relationship.lag)
                } else {
                    format!("{}d", relationship.lag)
                };
                let galley =
                    painter.layout_no_wrap(lag_text, egui::FontId::proportional(8.0), palette.text);
                let centre = Pos2::new(mid_x, (y0 + y1) / 2.0);
                let badge = Rect::from_center_size(centre, galley.size() + Vec2::new(6.0, 2.0));
                painter.rect_filled(
                    badge,
                    DesignTokens::for_variant(variant).panel_radius,
                    palette.panel,
                );
                painter.galley(badge.left_top() + Vec2::new(3.0, 1.0), galley, palette.text);
            }
        }
    });

    let mut changed = false;
    if let Some((start_row, end_row)) = pending_link {
        if start_row < activities.len() && end_row < activities.len() {
            let predecessor = activities[start_row].id;
            let successor = activities[end_row].id;
            let id = project.next_relationship_id();
            let command = CreateRelationship::new(
                id,
                predecessor,
                successor,
                link_type_from_index(*drag_link_type_index),
                0,
            );
            if stack.execute(project, Box::new(command)).is_ok() {
                *schedule = cadence_core::engine::schedule(project).map_err(|e| e.to_string());
                if schedule.is_err() {
                    let _ = stack.undo(project);
                    *schedule = cadence_core::engine::schedule(project).map_err(|e| e.to_string());
                    *status_message = Some("Cannot add link: cycle detected".to_string());
                } else {
                    *status_message = None;
                    changed = true;
                }
            } else {
                *status_message = Some("Cannot add link".to_string());
            }
        }
    }
    if let Some(active) = pending_reschedule {
        let delta = time::Duration::days(active.day_offset);
        let new_start = active
            .original_start
            .checked_add(delta)
            .unwrap_or(active.original_start);
        let new_finish = active
            .original_finish
            .checked_add(delta)
            .unwrap_or(active.original_finish);
        let (mode, requested_start, requested_finish) = match active.kind {
            GanttDragKind::Move | GanttDragKind::ResizeStart => (
                cadence_commands::RescheduleMode::MoveStart,
                Some(new_start),
                None,
            ),
            GanttDragKind::ResizeFinish => (
                cadence_commands::RescheduleMode::MoveFinish,
                None,
                Some(new_finish),
            ),
        };
        let previous = project.activity(active.activity).map(|a| a.constraint);
        let command = cadence_commands::RescheduleActivity {
            activity_id: active.activity,
            new_start: requested_start,
            new_finish: requested_finish,
            mode,
        };
        if stack.execute(project, Box::new(command)).is_ok() {
            *schedule = cadence_core::engine::schedule(project).map_err(|e| e.to_string());
            let actual = schedule
                .as_ref()
                .ok()
                .and_then(|s| s.activity(active.activity));
            let moved_as_requested = match (active.kind, actual) {
                (GanttDragKind::ResizeFinish, Some(result)) => {
                    result.scheduled_finish == new_finish
                }
                (_, Some(result)) => result.scheduled_start == new_start,
                (_, None) => true,
            };
            let upper_bound = matches!(
                previous,
                Some(
                    Constraint::StartNoLaterThan(_)
                        | Constraint::FinishNoLaterThan(_)
                        | Constraint::MustStartOn(_)
                        | Constraint::MustFinishOn(_)
                )
            );
            if upper_bound && !moved_as_requested {
                *status_message = Some("Rescheduled up to the activity's constraint".to_string());
            } else {
                *status_message = None;
            }
            changed = true;
        } else {
            // The command mutates the constraint before it re-schedules, so
            // restore it when the schedule rejected the move.
            if let Some(previous) = previous {
                if let Some(activity) = project.activity_mut(active.activity) {
                    activity.constraint = previous;
                    activity.clear_schedule();
                }
            }
            *schedule = cadence_core::engine::schedule(project).map_err(|e| e.to_string());
            *status_message = Some("Cannot reschedule activity".to_string());
        }
    }
    changed
}

/// Run the Cadence GUI with the given project.
pub fn run(project: Project) -> Result<(), String> {
    run_with_path(project, None)
}

/// Run the Cadence GUI for a project loaded from `path` (if known).
pub fn run_with_path(project: Project, path: Option<PathBuf>) -> Result<(), String> {
    let mut options = eframe::NativeOptions::default();
    // Set initial size to avoid Wayland scaling issues where the window
    // starts too small and widgets render at incorrect sizes.
    options.viewport.inner_size = Some(egui::vec2(1200.0, 800.0));
    options.viewport.min_inner_size = Some(egui::vec2(1000.0, 700.0));
    eframe::run_native(
        "Cadence",
        options,
        Box::new(move |cc| {
            design::install_fonts(&cc.egui_ctx);
            let app = CadenceApp::with_path(project, path);
            apply_theme(&cc.egui_ctx, app.variant, app.density, app.high_contrast);
            Ok(Box::new(app))
        }),
    )
    .map_err(|error| error.to_string())
}

#[cfg(test)]
mod accessibility_tests {
    use super::*;

    /// Worst-case panel backgrounds the app renders text on: egui's light
    /// theme sits on white and its dark theme near black, so any pair that
    /// passes here passes with room to spare in the real themes.
    const LIGHT_TEXT_BACKGROUND: Color32 = Color32::WHITE;
    const DARK_TEXT_BACKGROUND: Color32 = Color32::from_rgb(0x12, 0x12, 0x12); // allow-raw-color: synthetic WCAG worst-case background

    fn relative_luminance(color: Color32) -> f64 {
        fn channel(value: u8) -> f64 {
            let scaled = f64::from(value) / 255.0;
            if scaled <= 0.039_28 {
                scaled / 12.92
            } else {
                ((scaled + 0.055) / 1.055).powf(2.4)
            }
        }
        0.212_6 * channel(color.r()) + 0.715_2 * channel(color.g()) + 0.072_2 * channel(color.b())
    }

    fn contrast_ratio(a: Color32, b: Color32) -> f64 {
        let (first, second) = (relative_luminance(a), relative_luminance(b));
        let (lighter, darker) = if first >= second {
            (first, second)
        } else {
            (second, first)
        };
        (lighter + 0.05) / (darker + 0.05)
    }

    #[test]
    fn variance_text_meets_wcag_aa_on_both_themes() {
        let light_red = design::variance_color(Some(1), ThemeVariant::Light);
        let light_green = design::variance_color(Some(-1), ThemeVariant::Light);
        let dark_red = design::variance_color(Some(1), ThemeVariant::Dark);
        let dark_green = design::variance_color(Some(-1), ThemeVariant::Dark);

        for (color, name) in [
            (light_red, "light-theme red"),
            (light_green, "light-theme green"),
        ] {
            let ratio = contrast_ratio(color, LIGHT_TEXT_BACKGROUND);
            assert!(
                ratio >= 4.5,
                "{name} contrast ratio {ratio:.2} is below the WCAG AA body-text minimum of 4.5"
            );
        }
        for (color, name) in [
            (dark_red, "dark-theme red"),
            (dark_green, "dark-theme green"),
        ] {
            let ratio = contrast_ratio(color, DARK_TEXT_BACKGROUND);
            assert!(
                ratio >= 4.5,
                "{name} contrast ratio {ratio:.2} is below the WCAG AA body-text minimum of 4.5"
            );
        }
    }

    #[test]
    fn white_text_on_the_selection_accent_is_readable() {
        // Selected rows and the leveling report draw white text on the accent.
        let ratio = contrast_ratio(Color32::WHITE, ACCENT);
        assert!(
            ratio >= 4.5,
            "white on accent contrast ratio {ratio:.2} is below 4.5"
        );
    }

    #[test]
    fn the_accent_is_distinguishable_on_both_themes() {
        // The accent carries selection and highlights rather than body text,
        // so WCAG 1.4.11's 3:1 non-text minimum applies.
        assert!(contrast_ratio(ACCENT, LIGHT_TEXT_BACKGROUND) >= 3.0);
        assert!(contrast_ratio(ACCENT, DARK_TEXT_BACKGROUND) >= 3.0);
    }

    #[test]
    fn focus_ring_meets_nontext_contrast_on_both_themes() {
        // Keyboard focus is shown with a visible ring whose colour must stay
        // distinguishable (≥ 3:1) from each theme's panel background.
        let light_panel = design::palette(ThemeVariant::Light).panel;
        let dark_panel = design::palette(ThemeVariant::Dark).panel;
        assert!(
            contrast_ratio(design::FOCUS_RING, light_panel) >= 3.0,
            "light-theme focus ring contrast ratio on panel is below 3.0"
        );
        assert!(
            contrast_ratio(design::FOCUS_RING, dark_panel) >= 3.0,
            "dark-theme focus ring contrast ratio on panel is below 3.0"
        );
    }

    #[test]
    fn link_types_round_trip_through_the_inspector_index() {
        for link_type in LinkType::ALL {
            let index = link_type_index(link_type);
            assert_eq!(link_type_from_index(index), link_type);
            assert!(LINK_TYPE_LABELS[index].contains(link_type.abbreviation()));
        }
    }

    #[test]
    fn link_endpoints_require_two_distinct_activities() {
        let first = ActivityId::new(1);
        let second = ActivityId::new(2);
        assert_eq!(
            link_endpoints(Some(first), Some(second)),
            Ok((first, second))
        );
        assert!(link_endpoints(Some(first), Some(first)).is_err());
        assert!(link_endpoints(None, Some(second)).is_err());
        assert!(link_endpoints(Some(first), None).is_err());
    }

    #[test]
    fn the_gantt_summary_names_the_text_alternative() {
        let mut project = Project::new(
            "Accessible",
            Date::from_calendar_date(2026, Month::January, 5).expect("date"),
        );
        project
            .activities
            .push(Activity::new(ActivityId::new(1), "Survey", 2));
        let schedule = schedule(&project).expect("schedule succeeds");
        let summary = gantt_summary(&schedule);
        assert!(summary.contains("1 activity"));
        assert!(summary.contains("critical"));
        assert!(summary.contains("Table view"));
    }
}

#[cfg(test)]
mod report_export_tests {
    use super::*;

    #[test]
    fn project_names_become_safe_file_stems() {
        assert_eq!(file_stem("Bridge & Road"), "Bridge-Road");
        assert_eq!(file_stem("Phase 2 / Phase 3"), "Phase-2-Phase-3");
        assert_eq!(file_stem("under_score"), "under_score");
        assert_eq!(file_stem("2026 — Q1"), "2026-Q1");
        assert_eq!(file_stem("   "), "cadence-project");
        assert_eq!(file_stem("###"), "cadence-project");
    }

    #[test]
    fn the_report_lands_in_a_markdown_file() {
        let project = Project::new(
            "Export me",
            Date::from_calendar_date(2026, Month::January, 5).expect("date"),
        );
        let report = cadence_core::report::project_report(&project, today());
        assert!(report.starts_with("# Export me"));
        assert_eq!(file_stem(&project.name), "Export-me");
    }
}

#[cfg(test)]
mod status_message_tests {
    use super::*;

    fn shown_plus(duration: Duration) -> (Instant, Instant) {
        let shown = Instant::now();
        (shown, shown + duration)
    }

    #[test]
    fn info_message_not_expired_is_not_cleared() {
        let (shown, later) = shown_plus(Duration::from_secs(1));
        let severity = StatusSeverity::Info;
        assert!(!should_auto_clear_status(severity, shown, later));
    }

    #[test]
    fn info_message_expired_is_cleared() {
        let (shown, later) = shown_plus(STATUS_MESSAGE_TTL + Duration::from_secs(1));
        let severity = StatusSeverity::Info;
        assert!(should_auto_clear_status(severity, shown, later));
    }

    #[test]
    fn success_message_expired_is_cleared() {
        let (shown, later) = shown_plus(STATUS_MESSAGE_TTL + Duration::from_secs(1));
        let severity = StatusSeverity::Success;
        assert!(should_auto_clear_status(severity, shown, later));
    }

    #[test]
    fn error_message_never_auto_clears() {
        let (shown, much_later) = shown_plus(Duration::from_secs(3600));
        let severity = StatusSeverity::Error;
        assert!(!should_auto_clear_status(severity, shown, much_later));
    }

    #[test]
    fn warning_message_never_auto_clears() {
        let (shown, much_later) = shown_plus(Duration::from_secs(3600));
        let severity = StatusSeverity::Warning;
        assert!(!should_auto_clear_status(severity, shown, much_later));
    }
}

#[cfg(test)]
mod headless_render_tests {
    use super::*;
    use egui::{Pos2, Rect, Vec2};

    fn build_project() -> Project {
        let mut project = Project::new(
            "Headless smoke",
            Date::from_calendar_date(2026, Month::January, 5).expect("date"),
        );
        let a = ActivityId::new(1);
        let b = ActivityId::new(2);
        let c = ActivityId::new(3);
        project.activities.push(Activity::new(a, "Survey", 2));
        project.activities.push(Activity::new(b, "Build", 3));
        project.activities.push(Activity::new(c, "Finish", 1));
        let rel_id = project.next_relationship_id();
        project
            .relationships
            .push(cadence_core::model::Relationship::new(
                rel_id,
                a,
                b,
                cadence_core::model::LinkType::Fs,
                0,
            ));
        let resource_id = project.next_resource_id();
        project
            .resources
            .push(cadence_core::model::Resource::new(resource_id, "Crew"));
        if let Some(activity) = project.activity_mut(a) {
            activity.resources.push(resource_id);
        }
        project
    }

    fn render_pass(ctx: &egui::Context, app: &mut CadenceApp, size: Vec2) {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| app.render(ui));
        // Headless: no painter consumes the texture deltas, and egui 0.36
        // panics when TexturesDelta is dropped unapplied (epaint #8356).
        // The font atlas has no destination here, so mark it handled.
        output.textures_delta.clear();
        assert!(!output.shapes.is_empty(), "the shell painted nothing");
    }

    #[test]
    fn the_shell_renders_headless_in_every_view() {
        let all_views = [
            ViewMode::Table,
            ViewMode::Gantt,
            ViewMode::Resources,
            ViewMode::Baselines,
            ViewMode::Calendars,
            ViewMode::Audit,
            ViewMode::Lookahead,
            ViewMode::Diary,
            ViewMode::Production,
        ];
        for variant in [
            ThemeVariant::Light,
            ThemeVariant::Dark,
            ThemeVariant::HighContrast,
        ] {
            let ctx = egui::Context::default();
            design::install_fonts(&ctx);
            design::apply(&ctx, variant);
            let mut app = CadenceApp::with_path(build_project(), None);
            // `cargo test` must not touch the network: the auto-update check
            // stays off for headless fixture apps.
            app.update_checks_enabled = false;
            app.variant = variant;
            for view in all_views {
                app.view_mode = view;
                // Two passes: egui often needs a second frame for layout.
                render_pass(&ctx, &mut app, Vec2::new(1024.0, 768.0));
                render_pass(&ctx, &mut app, Vec2::new(1024.0, 768.0));
            }
        }
    }
}

#[cfg(test)]
mod evidence_render_tests {
    use super::*;
    use egui_kittest::Harness;
    use time::{Date, Month};

    fn fixture_project() -> Project {
        let mut project = Project::new(
            "Evidence fixture",
            Date::from_calendar_date(2026, Month::January, 5).expect("date"),
        );
        let a = ActivityId::new(1);
        let b = ActivityId::new(2);
        let c = ActivityId::new(3);
        project.activities.push(Activity::new(a, "Survey", 2));
        project.activities.push(Activity::new(b, "Build", 3));
        project.activities.push(Activity::new(c, "Finish", 1));
        let rel_id = project.next_relationship_id();
        project
            .relationships
            .push(cadence_core::model::Relationship::new(
                rel_id,
                a,
                b,
                cadence_core::model::LinkType::Fs,
                0,
            ));
        let resource_id = project.next_resource_id();
        project
            .resources
            .push(cadence_core::model::Resource::new(resource_id, "Crew"));
        if let Some(activity) = project.activity_mut(a) {
            activity.resources.push(resource_id);
        }
        project
    }

    fn empty_project() -> Project {
        Project::new(
            "Empty project",
            Date::from_calendar_date(2026, Month::January, 5).expect("date"),
        )
    }

    fn error_project() -> Project {
        let mut project = Project::new(
            "Engine test",
            Date::from_calendar_date(2026, Month::January, 5).expect("date"),
        );
        let a = ActivityId::new(1);
        project.activities.push(Activity::new(a, "A", 5));
        if let Some(activity) = project.activity_mut(a) {
            activity.constraint = Constraint::FinishNoLaterThan(
                Date::from_calendar_date(2026, Month::January, 7).expect("date"),
            );
        }
        project
    }

    fn save_render(harness: &mut Harness, file_name: &str) {
        harness.remove_cursor();
        let image = harness.render().expect("wgpu render");
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/evidence");
        std::fs::create_dir_all(&dir).expect("evidence dir");
        image.save(dir.join(file_name)).expect("save png");
    }

    fn harness_for(
        app: &mut CadenceApp,
        variant: ThemeVariant,
        width: f32,
        height: f32,
    ) -> Harness<'_> {
        let mut harness = Harness::builder()
            .allow_missing_glyphs()
            .with_size(egui::Vec2::new(width, height))
            // Pin the scale explicitly: kittest defaults to 1.0, but the first
            // evidence renders (run 44967653103) truncated nearly all text to
            // its first glyph, so the previous implicit setting is recorded
            // rather than assumed.
            .with_pixels_per_point(1.0)
            // egui 0.38 lays out one bootstrap frame the moment the harness is
            // built, using whatever fonts are on the context. egui_kittest 0.38
            // also turns a missing glyph into a hard panic (it was silent tofu
            // before), and the shell's Phosphor PUA icon has no glyph in the
            // harness's default faces, so that first frame would panic. Install
            // Cadence's bundled fonts + theme on the context before the first
            // pass via `with_context_setup` (the documented seam for this).
            .with_context_setup(move |ctx| {
                design::install_fonts(ctx);
                design::apply(ctx, variant);
            })
            .build_ui(|ui| app.render(ui));
        design::install_fonts(&harness.ctx);
        design::apply(&harness.ctx, variant);
        // Two warm-up steps before saving: egui settles panel default sizes
        // and font atlases over the first frames, and a cold first-paint
        // snapshot can half-draw the shell.
        harness.step();
        harness.step();
        harness
    }

    #[test]
    #[ignore = "rendered evidence; run by the Evidence CI job (needs software Vulkan)"]
    fn evidence_normal_table() {
        for variant in [
            ThemeVariant::Light,
            ThemeVariant::Dark,
            ThemeVariant::HighContrast,
        ] {
            let theme = match variant {
                ThemeVariant::Light => "light",
                ThemeVariant::Dark => "dark",
                ThemeVariant::HighContrast => "high-contrast",
            };
            let mut app = CadenceApp::with_path(fixture_project(), None);
            app.set_update_checks_enabled(false);
            app.variant = variant;
            let mut harness = harness_for(&mut app, variant, 1200.0, 800.0);
            save_render(&mut harness, &format!("{theme}-table.png"));
        }
    }

    #[test]
    #[ignore = "rendered evidence; run by the Evidence CI job (needs software Vulkan)"]
    fn evidence_gantt_view() {
        for variant in [
            ThemeVariant::Light,
            ThemeVariant::Dark,
            ThemeVariant::HighContrast,
        ] {
            let theme = match variant {
                ThemeVariant::Light => "light",
                ThemeVariant::Dark => "dark",
                ThemeVariant::HighContrast => "high-contrast",
            };
            let mut app = CadenceApp::with_path(fixture_project(), None);
            app.set_update_checks_enabled(false);
            app.variant = variant;
            app.view_mode = ViewMode::Gantt;
            let mut harness = harness_for(&mut app, variant, 1200.0, 800.0);
            save_render(&mut harness, &format!("{theme}-gantt.png"));
        }
    }

    #[test]
    #[ignore = "rendered evidence; run by the Evidence CI job (needs software Vulkan)"]
    fn evidence_empty_project() {
        for variant in [
            ThemeVariant::Light,
            ThemeVariant::Dark,
            ThemeVariant::HighContrast,
        ] {
            let theme = match variant {
                ThemeVariant::Light => "light",
                ThemeVariant::Dark => "dark",
                ThemeVariant::HighContrast => "high-contrast",
            };
            let mut app = CadenceApp::with_path(empty_project(), None);
            app.set_update_checks_enabled(false);
            app.variant = variant;
            let mut harness = harness_for(&mut app, variant, 1200.0, 800.0);
            save_render(&mut harness, &format!("{theme}-empty.png"));
        }
    }

    #[test]
    #[ignore = "rendered evidence; run by the Evidence CI job (needs software Vulkan)"]
    fn evidence_schedule_error() {
        for variant in [
            ThemeVariant::Light,
            ThemeVariant::Dark,
            ThemeVariant::HighContrast,
        ] {
            let theme = match variant {
                ThemeVariant::Light => "light",
                ThemeVariant::Dark => "dark",
                ThemeVariant::HighContrast => "high-contrast",
            };
            let mut app = CadenceApp::with_path(error_project(), None);
            app.set_update_checks_enabled(false);
            app.variant = variant;
            assert!(app.schedule.is_err());
            let mut harness = harness_for(&mut app, variant, 1200.0, 800.0);
            save_render(&mut harness, &format!("{theme}-error.png"));
        }
    }

    #[test]
    #[ignore = "rendered evidence; run by the Evidence CI job (needs software Vulkan)"]
    fn evidence_dialog() {
        for variant in [
            ThemeVariant::Light,
            ThemeVariant::Dark,
            ThemeVariant::HighContrast,
        ] {
            let theme = match variant {
                ThemeVariant::Light => "light",
                ThemeVariant::Dark => "dark",
                ThemeVariant::HighContrast => "high-contrast",
            };
            let mut app = CadenceApp::with_path(fixture_project(), None);
            app.set_update_checks_enabled(false);
            app.variant = variant;
            app.show_release_notes = true;
            let mut harness = harness_for(&mut app, variant, 1200.0, 800.0);
            save_render(&mut harness, &format!("{theme}-dialog.png"));
        }
    }

    #[test]
    #[ignore = "rendered evidence; run by the Evidence CI job (needs software Vulkan)"]
    fn evidence_narrow_window() {
        for variant in [
            ThemeVariant::Light,
            ThemeVariant::Dark,
            ThemeVariant::HighContrast,
        ] {
            let theme = match variant {
                ThemeVariant::Light => "light",
                ThemeVariant::Dark => "dark",
                ThemeVariant::HighContrast => "high-contrast",
            };
            let mut app = CadenceApp::with_path(fixture_project(), None);
            app.set_update_checks_enabled(false);
            app.variant = variant;
            let mut harness = harness_for(&mut app, variant, 480.0, 800.0);
            save_render(&mut harness, &format!("{theme}-narrow.png"));
        }
    }

    /// Font probe: one plain egui label, no `CadenceApp` at all, drawn with
    /// Cadence's bundled Inter + Phosphor stack.
    ///
    /// This probe is the regression guard for the 2026-11-22 evidence defect,
    /// where every lowercase letter, hyphen and space resolved to a blank
    /// Phosphor placeholder glyph and vanished. `evidence_font_probe_default`
    /// draws the same labels with egui's own faces as a control.
    #[test]
    #[ignore = "rendered evidence; run by the Evidence CI job (needs software Vulkan)"]
    fn evidence_font_probe() {
        for variant in [
            ThemeVariant::Light,
            ThemeVariant::Dark,
            ThemeVariant::HighContrast,
        ] {
            font_probe_render(variant, "font-probe", true);
        }
    }

    /// Render the probe labels, with or without Cadence's bundled faces, so
    /// the pair answers one question: does the bundled face stack resolve and
    /// draw every character?
    fn font_probe_render(variant: ThemeVariant, stem: &str, bundled_fonts: bool) {
        let theme = if variant == ThemeVariant::Dark {
            "dark"
        } else {
            "light"
        };
        let mut harness = Harness::builder()
            .allow_missing_glyphs()
            .with_size(egui::Vec2::new(1200.0, 400.0))
            .with_pixels_per_point(1.0)
            // egui 0.38 lays out one bootstrap frame on build and panics on a
            // missing glyph (see `harness_for`). Install the bundled faces on
            // the context before that first pass when this probe uses them, so
            // the bootstrap frame does not render them with the default faces.
            .with_context_setup(move |ctx| {
                if bundled_fonts {
                    design::install_fonts(ctx);
                    design::apply(ctx, variant);
                }
            })
            .build_ui(|ui| {
                ui.label("Survey Build Finish — the quick brown fox 0123456789");
                ui.label(egui::RichText::new("Inter 11px body").small());
                ui.heading("Heading 16px");
            });
        if bundled_fonts {
            design::install_fonts(&harness.ctx);
            design::apply(&harness.ctx, variant);
        } else {
            // Palette visuals only: the type scale names the bundled weight
            // families, which are not bound here, and epaint panics on an
            // unbound family. The control keeps egui's own type.
            design::apply_visuals(&harness.ctx, variant);
        }
        harness.step();
        harness.step();
        save_render(&mut harness, &format!("{theme}-{stem}.png"));
    }

    /// The probe labels with egui's default faces instead of Cadence's bundled
    /// Inter + Phosphor stack: the control for `evidence_font_probe`.
    ///
    /// This control is what isolated the 2026-11-22 evidence defect. The
    /// truncation survived the egui 0.35 -> 0.36 migration, the vulkan -> gl
    /// backend swap and a static audit of the bundled TTFs, but these
    /// default-face labels rendered whole — so the fault was in Cadence's
    /// font install, not in the rendering pipeline. The cause was Phosphor's
    /// legacy ASCII placeholder mappings (a-z, space, hyphen) combined with
    /// the icon face leading the proportional family; see
    /// `scripts/patch-phosphor.py`.
    #[test]
    #[ignore = "rendered evidence; run by the Evidence CI job (needs software Vulkan)"]
    fn evidence_font_probe_default() {
        for variant in [
            ThemeVariant::Light,
            ThemeVariant::Dark,
            ThemeVariant::HighContrast,
        ] {
            font_probe_render(variant, "font-probe-default", false);
        }
    }

    /// The same labels with the bundled faces at a large text size. The loss
    /// pattern is case-shaped — capitals, digits and punctuation survive while
    /// lowercase letters vanish — and at 11 px the lowercase x-height is about
    /// 6 px against roughly 8 px for capitals and digits. A rasteriser that
    /// rounds a small glyph's cell to nothing would hide exactly the
    /// lowercase, so a larger size separates "size-dependent rasterisation"
    /// from "face-stack selection".
    #[test]
    #[ignore = "rendered evidence; run by the Evidence CI job (needs software Vulkan)"]
    fn evidence_font_probe_large() {
        for variant in [
            ThemeVariant::Light,
            ThemeVariant::Dark,
            ThemeVariant::HighContrast,
        ] {
            font_probe_render(variant, "font-probe-large", true);
        }
    }

    /// The large-size probe with egui's default faces: the fourth corner of
    /// the matrix (bundled/default faces x small/large size).
    #[test]
    #[ignore = "rendered evidence; run by the Evidence CI job (needs software Vulkan)"]
    fn evidence_font_probe_default_large() {
        for variant in [
            ThemeVariant::Light,
            ThemeVariant::Dark,
            ThemeVariant::HighContrast,
        ] {
            font_probe_render(variant, "font-probe-default-large", false);
        }
    }
}
