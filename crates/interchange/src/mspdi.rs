//! Microsoft Project XML (MSPDI) import and export.
//!
//! The reader accepts the subset of the MSPDI schema that Cadence models:
//!
//! | MSPDI element | Cadence field |
//! |---|---|
//! | `Project/Name` | [`Project::name`] |
//! | `Project/StartDate` | [`Project::start_date`] |
//! | `Task/UID` | [`Activity::id`] |
//! | `Task/Name` | [`Activity::name`] |
//! | `Task/Duration` | [`Activity::original_duration`] (8-hour days) |
//! | `Task/ConstraintType`, `Task/ConstraintDate` | [`Activity::constraint`] |
//! | `Task/PercentComplete` | [`Activity::percent_complete`] (basis points) |
//! | `Task/FixedCost` | [`Activity::budget_at_completion`] (minor units) |
//! | `Task/ActualCost` | [`Activity::actual_cost`] (minor units) |
//! | `Task/ActualStart`, `Task/ActualFinish` | [`Activity::actual_start`], [`Activity::actual_finish`] |
//! | `Task/PredecessorLink` | [`Relationship`] (type and lag) |
//! | `Task/CalendarUID` | [`Activity::calendar`] — named-calendar selection |
//! | `Resource/UID`, `Name`, `Type`, `MaxUnits` | [`Resource`] |
//! | `Assignment/TaskUID`, `ResourceUID`, `Units` | [`Activity::resources`], [`Activity::assignment_units`] |
//! | `Task/Baseline` | [`Baseline`] snapshots |
//! | `Project/Calendars/Calendar` | [`CalendarSet`] — named calendars with working-time |
//!
//! Durations are converted at eight working hours per day, matching the
//! default Microsoft Project calendar. Link lag is written in tenths of a
//! minute, which is the unit MSPDI uses, and converted to whole working days.
//! Percent complete is written as a whole percentage because that is what
//! MSPDI's `PercentComplete` holds, so sub-percent precision is rounded away
//! (149 basis points become 1%, 150 become 2%).
//!
//! `Assignment/Units` is a fraction of one whole unit, so `1` is 100% and
//! `0.5` is half an assignment. It is converted to and from Cadence's
//! basis-point assignment units; a missing or unreadable value means one whole
//! unit, the same default used for an ordinary assignment. Resource cost rates
//! are not carried: `Resource::cost_per_unit` imports as zero.
//!
//! Two MSPDI constraints have no exact Cadence equivalent: *must start on* is
//! read as *start no earlier than* and *must finish on* as *finish no earlier
//! than*. Named calendars are imported from `<Project><Calendars>` and added
//! to the project's calendar set. The writer emits standard `WeekDays` and
//! `Exceptions` elements, so weekly working patterns and non-working exception
//! dates survive a round trip. The reader also accepts the `WorkWeek` and flat
//! `Date` elements written by earlier Cadence builds. An activity's
//! named-calendar selection travels in `Task/CalendarUID`; a UID that matches
//! no imported calendar is ignored and the activity stays on the project
//! default calendar.
//!
//! Only single non-recurring `Exception/TimePeriod` ranges are expanded into
//! holidays. Exceptions with a recurrence `Type`, recurrence fields, or
//! multiple occurrences are ignored rather than turning their whole time
//! period into non-working days.
//!
//! `Task/WBS`, `Task/OutlineNumber` and `Task/OutlineLevel` are now imported
//! and exported. The reader rebuilds the outline hierarchy from `OutlineLevel`
//! (1 = top-level under the project root) and stores each task's `WBS` string
//! on the corresponding [`WbsNode`] as `external_code`. The writer emits all
//! three elements for every task, preferring the stored `external_code` for
//! `WBS` and computing `OutlineNumber`/`OutlineLevel` from the tree. A
//! Cadence → MSPDI → Cadence round trip preserves hierarchy and codes.
//! Everything the reader does not model (resource cost rates, custom fields)
//! is ignored rather than rejected.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use cadence_core::engine::schedule;
use cadence_core::model::{
    Activity, ActivityBaselineSnapshot, ActivityId, Baseline, BaselineId, Constraint, LinkType,
    Project, Relationship, RelationshipId, Resource, ResourceId, ResourceKind, FULL_UNITS,
};
use cadence_core::wbs::WbsId;
use cadence_core::{Calendar, CalendarId, CalendarSet};
use time::Date;

use crate::xml::{escape, parse_document, Element};
use crate::{format_money, parse_date_prefix, parse_money, InterchangeError, LossReport};

/// XML declaration written at the top of every exported document.
const XML_HEADER: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
/// Namespace of the MSPDI schema.
/// WBS export information for a single task.
#[derive(Debug, Clone)]
struct WbsExportInfo {
    /// Outline level (1 = top-level under project root, root = 0 not exported).
    outline_level: u32,
    /// Dotted outline number (e.g. "1.2.1").
    outline_number: String,
    /// WBS code: external_code if present, otherwise outline_number.
    wbs_code: String,
}

/// Build a map from activity ID to WBS export info by walking the WbsTree in
/// preorder. Nodes without assigned activities are skipped in the output but
/// contribute to the outline numbering of their descendants.
fn build_wbs_export_map(project: &Project) -> BTreeMap<ActivityId, WbsExportInfo> {
    let mut map = BTreeMap::new();
    let tree = &project.wbs;

    // Build a reverse index: WbsId -> list of ActivityIds assigned to this node.
    let mut activities_by_wbs: BTreeMap<WbsId, Vec<ActivityId>> = BTreeMap::new();
    for activity in &project.activities {
        if let Some(wbs_id) = activity.wbs {
            activities_by_wbs
                .entry(wbs_id)
                .or_default()
                .push(activity.id);
        }
    }

    // Walk the tree in preorder, computing depth and outline number for each node.
    // We use a stack of (WbsId, depth, outline_number_so_far, child_index).
    // child_index tracks which child we're on for outline numbering.
    struct StackEntry {
        wbs_id: WbsId,
        depth: usize,
        outline_parts: Vec<usize>,
        child_idx: usize,
    }

    let root = tree.root();
    let mut stack = vec![StackEntry {
        wbs_id: root,
        depth: 0,
        outline_parts: vec![1], // Root is implicitly OutlineNumber "1" in MSPDI convention
        child_idx: 0,
    }];

    while let Some(entry) = stack.last_mut() {
        let node = match tree.node(entry.wbs_id) {
            Some(n) => n,
            None => {
                stack.pop();
                continue;
            }
        };

        // If we've processed all children, pop and continue.
        if entry.child_idx >= node.children.len() {
            stack.pop();
            continue;
        }

        // Process the next child.
        let child_id = node.children[entry.child_idx];
        entry.child_idx += 1;

        let child_depth = entry.depth + 1;
        let mut child_outline_parts = entry.outline_parts.clone();
        child_outline_parts.push(entry.child_idx); // 1-based index

        // OutlineLevel = depth (root=0, so level-1 children = 1).
        let outline_level = child_depth as u32;
        // OutlineNumber = dotted path.
        let outline_number = child_outline_parts
            .iter()
            .map(|p| p.to_string())
            .collect::<Vec<_>>()
            .join(".");

        // Get the child node to check for external_code.
        if let Some(child_node) = tree.node(child_id) {
            let wbs_code = child_node
                .external_code
                .clone()
                .unwrap_or_else(|| outline_number.clone());

            // Assign this WBS info to all activities on this node.
            if let Some(activity_ids) = activities_by_wbs.get(&child_id) {
                for activity_id in activity_ids {
                    map.insert(
                        *activity_id,
                        WbsExportInfo {
                            outline_level,
                            outline_number: outline_number.clone(),
                            wbs_code: wbs_code.clone(),
                        },
                    );
                }
            }

            // Push child onto stack to process its children.
            stack.push(StackEntry {
                wbs_id: child_id,
                depth: child_depth,
                outline_parts: child_outline_parts,
                child_idx: 0,
            });
        }
    }

    map
}
/// Namespace of the MSPDI schema.
const NAMESPACE: &str = "http://schemas.microsoft.com/project";
/// Working hours in one day, used for duration and lag conversion.
const HOURS_PER_DAY: f64 = 8.0;
/// Tenths of a minute in one working day (eight hours).
const TENTHS_PER_DAY: f64 = HOURS_PER_DAY * 60.0 * 10.0;

/// Import a Microsoft Project XML document.
///
/// # Errors
///
/// Returns [`InterchangeError`] when the document is not well formed, is not
/// an MSPDI `<Project>`, is missing a required field, or carries a value the
/// format does not allow.
///
/// The returned `LossReport` indicates data that could not be represented in
/// the MSPDI format: resource cost rates.
pub fn import(text: &str) -> Result<(Project, LossReport), InterchangeError> {
    let root = parse_document(text)?;
    if root.name != "Project" {
        return Err(InterchangeError::Unsupported(format!(
            "expected a <Project> root element, found <{}>",
            root.name
        )));
    }

    let name = root
        .text_of("Name")
        .filter(|value| !value.is_empty())
        .unwrap_or("Imported project")
        .to_string();
    let start_text = root
        .text_of("StartDate")
        .ok_or_else(|| InterchangeError::MissingField("Project/StartDate".to_string()))?;
    let start_date =
        parse_date_prefix(start_text).ok_or_else(|| InterchangeError::InvalidField {
            field: "Project/StartDate".to_string(),
            value: start_text.to_string(),
        })?;

    let mut project = Project::new(name, start_date);
    let mut baselines: BTreeMap<i64, Vec<ActivityBaselineSnapshot>> = BTreeMap::new();

    // --- Named calendars from <Project><Calendars> ---------------------------
    let mut calendar_set = CalendarSet::new();
    if let Some(calendars) = root.child("Calendars") {
        for cal in calendars.children_named("Calendar") {
            let cal_id = cal
                .parse_of::<u64>("UID")
                .ok_or_else(|| InterchangeError::MissingField("Calendar/UID".to_string()))?;
            let cal_name = cal.text_of("Name").unwrap_or_default().to_string();
            let mut workweek = [true, true, true, true, true, true, false];
            if let Some(weekdays) = cal.child("WeekDays") {
                workweek = [false; 7];
                for day in weekdays.children_named("WeekDay") {
                    let day_type = day.parse_of::<usize>("DayType").unwrap_or(0);
                    if (1..=7).contains(&day_type) {
                        // MSPDI is Sunday-first (1..7); Cadence is Monday-first (0..6).
                        workweek[(day_type + 5) % 7] =
                            matches!(day.text_of("DayWorking"), Some("1" | "true"));
                    }
                }
            } else if let Some(workweek_raw) = cal.text_of("WorkWeek") {
                // Read the private shape emitted by earlier Cadence builds.
                workweek = workweek_raw
                    .chars()
                    .take(7)
                    .map(|c| c == '1')
                    .collect::<Vec<_>>()
                    .try_into()
                    .unwrap_or([false; 7]);
            }
            let mut calendar = Calendar::new(workweek).unwrap_or_else(|_| Calendar::weekend());
            let mut holidays = Vec::new();
            if let Some(exceptions) = cal.child("Exceptions") {
                for exception in exceptions.children_named("Exception") {
                    if matches!(exception.text_of("DayWorking"), Some("1" | "true")) {
                        continue;
                    }
                    // Expand only single, non-recurring ranges. Recurrence rules
                    // must not turn a multi-year TimePeriod into daily holidays.
                    let exception_type = exception.parse_of::<u32>("Type").unwrap_or(9);
                    let occurrences = exception.parse_of::<u32>("Occurrences").unwrap_or(1);
                    let entered_by_occurrences = matches!(
                        exception.text_of("EnteredByOccurrences"),
                        Some("1" | "true")
                    );
                    let has_recurrence_fields = [
                        "Period",
                        "DaysOfWeek",
                        "Month",
                        "MonthItem",
                        "MonthPosition",
                        "MonthDay",
                    ]
                    .iter()
                    .any(|name| exception.child(name).is_some());
                    if exception_type != 9
                        || occurrences > 1
                        || (entered_by_occurrences && exception.child("Occurrences").is_some())
                        || has_recurrence_fields
                    {
                        continue;
                    }
                    let period = exception.child("TimePeriod");
                    let from = period
                        .and_then(|value| value.text_of("FromDate"))
                        .and_then(parse_date_prefix);
                    if let Some(from) = from {
                        let to = period
                            .and_then(|value| value.text_of("ToDate"))
                            .and_then(parse_date_prefix)
                            .unwrap_or(from);
                        let days = (to - from).whole_days();
                        if (0..=100_000).contains(&days) {
                            for offset in 0..=days {
                                if let Some(day) = from.checked_add(time::Duration::days(offset)) {
                                    holidays.push(day);
                                }
                            }
                        }
                    }
                }
            } else {
                // Read flat holidays from earlier Cadence builds.
                for holiday in cal.children_named("Date") {
                    if let Some(day) = parse_date_prefix(holiday.text_trimmed()) {
                        holidays.push(day);
                    }
                }
            }
            calendar = calendar.with_holidays(holidays);
            let cid = CalendarId(cal_id);
            if calendar_set.named(cid).is_some() {
                continue;
            }
            // A duplicate or blank name gets one suffixed retry.
            let cal_name_for_fallback = cal_name.clone();
            let calendar_for_fallback = calendar.clone();
            calendar_set
                .add(cid, cal_name, calendar)
                .unwrap_or_else(|_| {
                    let alt_name = format!("{} (imported)", cal_name_for_fallback);
                    let _ = calendar_set.add(cid, alt_name, calendar_for_fallback);
                });
        }
    }
    project.calendars = calendar_set;

    // --- Import tasks -------------------------------------------------------
    // First pass: collect tasks with their WBS code and OutlineLevel.
    struct TaskWbsInfo {
        uid: u64,
        name: String,
        wbs_code: Option<String>,
        outline_level: Option<u32>,
    }

    let mut task_wbs_infos = Vec::new();

    if let Some(tasks) = root.child("Tasks") {
        for task in tasks.children_named("Task") {
            let uid = task_uid(task)?;
            if project.activities.iter().any(|a| a.id == ActivityId(uid)) {
                return Err(InterchangeError::InvalidField {
                    field: "Task/UID".to_string(),
                    value: uid.to_string(),
                });
            }
            let activity_name = task.text_of("Name").unwrap_or_default().to_string();
            let duration = match task.text_of("Duration") {
                Some(text) => parse_duration(text)?,
                None => 0,
            };

            // Parse WBS code and OutlineLevel for hierarchy reconstruction.
            let wbs_code = task
                .text_of("WBS")
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            let outline_level = task.parse_of::<u32>("OutlineLevel");

            let mut activity = Activity::new(ActivityId(uid), activity_name.clone(), duration);
            activity.constraint = import_constraint(task)?;
            activity.percent_complete = task
                .parse_of::<i64>("PercentComplete")
                .map(|percent| percent.clamp(0, 100) * 100);
            activity.budget_at_completion = task.text_of("FixedCost").and_then(parse_money);
            activity.actual_cost = task.text_of("ActualCost").and_then(parse_money);
            activity.actual_start = task.text_of("ActualStart").and_then(parse_date_prefix);
            activity.actual_finish = task.text_of("ActualFinish").and_then(parse_date_prefix);

            // Import the activity's named-calendar selection. A CalendarUID
            // that does not match an imported calendar is ignored so the
            // project stays schedulable on its default calendar.
            if let Some(cal_uid) = task.parse_of::<u64>("CalendarUID") {
                if let Some(text) = task.text_of("RemainingDuration") {
                    activity.remaining_duration = parse_duration(text).ok();
                }
                let cid = CalendarId(cal_uid);
                if let Some(text) = task.text_of("RemainingDuration") {
                    activity.remaining_duration = parse_duration(text).ok();
                }
                if project.calendars.named(cid).is_some() {
                    if let Some(text) = task.text_of("RemainingDuration") {
                        activity.remaining_duration = parse_duration(text).ok();
                    }
                    activity.calendar = Some(cid);
                    if let Some(text) = task.text_of("RemainingDuration") {
                        activity.remaining_duration = parse_duration(text).ok();
                    }
                }
                if let Some(text) = task.text_of("RemainingDuration") {
                    activity.remaining_duration = parse_duration(text).ok();
                }
            }

            for baseline in task.children_named("Baseline") {
                let number = baseline.parse_of::<i64>("Number").unwrap_or(0);
                let baseline_duration = match baseline.text_of("Duration") {
                    Some(text) => parse_duration(text)?,
                    None => 0,
                };
                baselines
                    .entry(number)
                    .or_default()
                    .push(ActivityBaselineSnapshot {
                        activity_id: ActivityId(uid),
                        baseline_duration,
                        baseline_start: baseline.text_of("Start").and_then(parse_date_prefix),
                        baseline_finish: baseline.text_of("Finish").and_then(parse_date_prefix),
                    });
            }

            task_wbs_infos.push(TaskWbsInfo {
                uid,
                name: activity_name,
                wbs_code,
                outline_level,
            });

            project.activities.push(activity);
        }
    }

    // Second pass: build WBS hierarchy from OutlineLevel and assign activities.
    if !task_wbs_infos.is_empty() {
        // Build a map from OutlineLevel to the most recent task at that level.
        let mut level_to_last_task: BTreeMap<u32, WbsId> = BTreeMap::new();
        let mut next_wbs_id: u64 = 2; // 1 is root

        // Root node already exists at WbsId(1) with name "Project".
        level_to_last_task.insert(0, WbsId(1));

        for info in &task_wbs_infos {
            let level = info.outline_level.unwrap_or(1).max(1);
            // Clamp level jump: if level > parent_level + 1, treat as parent_level + 1.
            let parent_level = level.saturating_sub(1);
            let effective_level = level.min(parent_level + 1);

            let parent_wbs_id = level_to_last_task
                .get(&effective_level.saturating_sub(1))
                .copied()
                .unwrap_or(WbsId(1));

            let wbs_id = WbsId(next_wbs_id);
            next_wbs_id = next_wbs_id.saturating_add(1);

            // Add node to WBS tree.
            project
                .wbs
                .add(wbs_id, &info.name, parent_wbs_id, info.wbs_code.clone())
                .map_err(|e| InterchangeError::Unsupported(format!("WBS add failed: {}", e)))?;

            // Update level map.
            level_to_last_task.insert(effective_level, wbs_id);

            // Assign WBS to activity.
            if let Some(activity) = project
                .activities
                .iter_mut()
                .find(|a| a.id == ActivityId(info.uid))
            {
                activity.wbs = Some(wbs_id);
            }
        }
    }

    // --- Relationships -----------------------------------------------------
    let mut next_relationship = 1u64;
    if let Some(tasks) = root.child("Tasks") {
        for task in tasks.children_named("Task") {
            let successor = task_uid(task)?;
            for link in task.children_named("PredecessorLink") {
                let predecessor = link.parse_of::<u64>("PredecessorUID").ok_or_else(|| {
                    InterchangeError::MissingField("PredecessorLink/PredecessorUID".to_string())
                })?;
                let link_type = match link.parse_of::<i64>("Type").unwrap_or(1) {
                    0 => LinkType::Ff,
                    1 => LinkType::Fs,
                    2 => LinkType::Sf,
                    3 => LinkType::Ss,
                    other => {
                        return Err(InterchangeError::InvalidField {
                            field: "PredecessorLink/Type".to_string(),
                            value: other.to_string(),
                        })
                    }
                };
                let lag = link
                    .parse_of::<i64>("LinkLag")
                    .map(|tenths| (tenths as f64 / TENTHS_PER_DAY).round() as i64)
                    .unwrap_or(0);
                project.relationships.push(Relationship {
                    id: RelationshipId(next_relationship),
                    predecessor: ActivityId(predecessor),
                    successor: ActivityId(successor),
                    link_type,
                    lag,
                });
                next_relationship = next_relationship.saturating_add(1);
            }
        }
    }

    // --- Resources -------------------------------------------------------
    if let Some(resources) = root.child("Resources") {
        for resource in resources.children_named("Resource") {
            let Some(uid) = resource.parse_of::<u64>("UID") else {
                continue;
            };
            let resource_name = resource.text_of("Name").unwrap_or_default().to_string();
            // Microsoft Project always writes an empty placeholder resource.
            if resource_name.is_empty() {
                continue;
            }
            let kind = match resource.parse_of::<i64>("Type").unwrap_or(1) {
                0 => ResourceKind::Material,
                1 => ResourceKind::Labour,
                2 => ResourceKind::Equipment,
                // MSPDI Type codes are 0=Material, 1=Work, 2=Cost. Cadence maps 2 to Equipment
                // as the closest available representation; this is a documented limitation.
                // Unknown codes are rejected rather than silently mislabelled.
                other => {
                    return Err(InterchangeError::InvalidField {
                        field: "Resource/Type".to_string(),
                        value: other.to_string(),
                    })
                }
            };
            let capacity = resource
                .parse_of::<f64>("MaxUnits")
                .map(|units| units.round().max(1.0) as u32)
                .unwrap_or(1);
            project.resources.push(Resource {
                id: ResourceId(uid),
                name: resource_name,
                kind,
                capacity,
                cost_per_unit: 0,
                rate_periods: Vec::new(),
            });
        }
    }

    let mut assignments = Vec::new();
    if let Some(section) = root.child("Assignments") {
        for assignment in section.children_named("Assignment") {
            collect_assignment(assignment, None, &mut assignments)?;
        }
    }
    if let Some(resources) = root.child("Resources") {
        for resource in resources.children_named("Resource") {
            let parent = resource.parse_of::<u64>("UID");
            for assignment in resource.children_named("Assignment") {
                collect_assignment(assignment, parent, &mut assignments)?;
            }
        }
    }
    for (task, resource, units) in assignments {
        if let Some(activity) = project
            .activities
            .iter_mut()
            .find(|activity| activity.id == ActivityId(task))
        {
            let resource = ResourceId(resource);
            if !activity.resources.contains(&resource) {
                activity.resources.push(resource);
            }
            activity.set_units_for(resource, units);
        }
    }

    for (number, snapshots) in baselines {
        project.baselines.push(Baseline {
            id: BaselineId(u64::try_from(number.saturating_add(1)).unwrap_or(1)),
            name: format!("Baseline {}", number.saturating_add(1)),
            created_at: start_date,
            snapshots,
        });
    }
    project.baselines.sort_by_key(|baseline| baseline.id);

    // MSPDI supports WBS, named calendars, per-assignment units, and baselines.
    // Resource cost rates are not carried in MSPDI.
    let loss_report = LossReport {
        wbs_codes: false,
        named_calendars: false,
        resource_cost_rates: true,
        assignment_units: false,
        baselines: false,
        notes: vec!["MSPDI has no resource cost rate concept".to_string()],
    };

    Ok((project, loss_report))
}

/// Export a project as Microsoft Project XML.
///
/// The project is scheduled first so that every task carries its start and
/// finish dates. An empty project has no scheduled dates and still exports.
///
/// # Errors
///
/// Returns [`InterchangeError::Schedule`] when the project cannot be scheduled,
/// because an MSPDI file without dates would be unreadable elsewhere.
pub fn export(project: &Project) -> Result<String, InterchangeError> {
    let schedule =
        schedule(project).map_err(|error| InterchangeError::Schedule(error.to_string()))?;
    let wbs_map = build_wbs_export_map(project);
    let mut output = String::new();

    output.push_str(XML_HEADER);
    output.push('\n');
    let _ = writeln!(output, "<Project xmlns=\"{NAMESPACE}\">");
    let _ = writeln!(output, "  <Name>{}</Name>", escape(&project.name));
    let _ = writeln!(
        output,
        "  <StartDate>{}</StartDate>",
        format_datetime(schedule.project_start, "08:00:00")
    );
    let _ = writeln!(
        output,
        "  <FinishDate>{}</FinishDate>",
        format_datetime(schedule.project_finish, "17:00:00")
    );
    output.push_str("  <ScheduleFromStart>1</ScheduleFromStart>\n");

    // Named calendars use the documented MSPDI WeekDays/Exceptions shape.
    // WorkingTimes are omitted because Cadence models whole working days.
    if !project.calendars.is_empty() {
        output.push_str("  <Calendars>\n");
        for named in project.calendars.calendars() {
            output.push_str("    <Calendar>\n");
            let _ = writeln!(output, "      <UID>{}</UID>", named.id.0);
            let _ = writeln!(output, "      <Name>{}</Name>", escape(&named.name));
            output.push_str("      <IsBaseCalendar>1</IsBaseCalendar>\n");
            output.push_str("      <WeekDays>\n");
            let workweek = named.calendar.working_weekdays();
            for day_type in 1..=7 {
                output.push_str("        <WeekDay>\n");
                let _ = writeln!(output, "          <DayType>{day_type}</DayType>");
                let working = u8::from(workweek[(day_type + 5) % 7]);
                let _ = writeln!(output, "          <DayWorking>{working}</DayWorking>");
                output.push_str("        </WeekDay>\n");
            }
            output.push_str("      </WeekDays>\n");
            if !named.calendar.holidays().is_empty() {
                output.push_str("      <Exceptions>\n");
                for holiday in named.calendar.holidays() {
                    let date = crate::format_date(*holiday);
                    output.push_str("        <Exception>\n");
                    output.push_str("          <EnteredByOccurrences>0</EnteredByOccurrences>\n");
                    output.push_str("          <TimePeriod>\n");
                    let _ = writeln!(output, "            <FromDate>{date}T00:00:00</FromDate>");
                    let _ = writeln!(output, "            <ToDate>{date}T23:59:00</ToDate>");
                    output.push_str("          </TimePeriod>\n");
                    output.push_str("          <Name>Holiday</Name>\n");
                    output.push_str("          <DayWorking>0</DayWorking>\n");
                    output.push_str("        </Exception>\n");
                }
                output.push_str("      </Exceptions>\n");
            }
            output.push_str("    </Calendar>\n");
        }
        output.push_str("  </Calendars>\n");
    }

    output.push_str("  <Tasks>\n");
    for (index, activity) in project.activities.iter().enumerate() {
        output.push_str("    <Task>\n");
        let _ = writeln!(output, "      <UID>{}</UID>", activity.id.0);
        let _ = writeln!(output, "      <ID>{}</ID>", index + 1);
        let _ = writeln!(output, "      <Name>{}</Name>", escape(&activity.name));
        let _ = writeln!(
            output,
            "      <Duration>{}</Duration>",
            format_duration(activity.original_duration)
        );
        let _ = writeln!(
            output,
            "      <Milestone>{}</Milestone>",
            u8::from(activity.original_duration == 0)
        );

        // WBS / OutlineNumber / OutlineLevel — always emitted for every task.
        if let Some(info) = wbs_map.get(&activity.id) {
            let _ = writeln!(
                output,
                "      <OutlineLevel>{}</OutlineLevel>",
                info.outline_level
            );
            let _ = writeln!(
                output,
                "      <OutlineNumber>{}</OutlineNumber>",
                escape(&info.outline_number)
            );
            let _ = writeln!(output, "      <WBS>{}</WBS>", escape(&info.wbs_code));
        } else {
            // Activity not in WBS tree (should not happen with default root), emit flat level 1.
            output.push_str("      <OutlineLevel>1</OutlineLevel>\n");
            output.push_str("      <OutlineNumber>1</OutlineNumber>\n");
            output.push_str("      <WBS>1</WBS>\n");
        }

        if let Some(result) = schedule.activity(activity.id) {
            let _ = writeln!(
                output,
                "      <Start>{}</Start>",
                format_datetime(result.scheduled_start, "08:00:00")
            );
            let _ = writeln!(
                output,
                "      <Finish>{}</Finish>",
                format_datetime(result.scheduled_finish, "17:00:00")
            );
        }

        let (constraint_type, constraint_date) = export_constraint(activity.constraint);
        let _ = writeln!(
            output,
            "      <ConstraintType>{constraint_type}</ConstraintType>"
        );
        match constraint_date {
            Some(date) => {
                let _ = writeln!(
                    output,
                    "      <ConstraintDate>{}</ConstraintDate>",
                    format_datetime(date, "08:00:00")
                );
            }
            None => output.push_str("      <ConstraintDate>NA</ConstraintDate>\n"),
        };

        if let Some(percent) = activity.percent_complete {
            let _ = writeln!(
                output,
                "      <PercentComplete>{}</PercentComplete>",
                round_to_whole_percent(percent)
            );
        }
        if let Some(cost) = activity.budget_at_completion {
            let _ = writeln!(
                output,
                "      <FixedCost>{}</FixedCost>",
                format_money(cost)
            );
        }
        if let Some(cost) = activity.actual_cost {
            let _ = writeln!(
                output,
                "      <ActualCost>{}</ActualCost>",
                format_money(cost)
            );
        }
        if let Some(start) = activity.actual_start {
            let _ = writeln!(
                output,
                "      <ActualStart>{}</ActualStart>",
                format_datetime(start, "08:00:00")
            );
        }
        if let Some(finish) = activity.actual_finish {
            let _ = writeln!(
                output,
                "      <ActualFinish>{}</ActualFinish>",
                format_datetime(finish, "17:00:00")
            );
        }

        if let Some(calendar) = activity.calendar {
            if let Some(rd) = activity.remaining_duration {
                let _ = writeln!(
                    output,
                    "      <RemainingDuration>{}</RemainingDuration>",
                    format_duration(rd)
                );
            }
            let _ = writeln!(output, "      <CalendarUID>{}</CalendarUID>", calendar.0);
            if let Some(rd) = activity.remaining_duration {
                let _ = writeln!(
                    output,
                    "      <RemainingDuration>{}</RemainingDuration>",
                    format_duration(rd)
                );
            }
        }

        for relationship in project
            .relationships
            .iter()
            .filter(|relationship| relationship.successor == activity.id)
        {
            output.push_str("      <PredecessorLink>\n");
            let _ = writeln!(
                output,
                "        <PredecessorUID>{}</PredecessorUID>",
                relationship.predecessor.0
            );
            let _ = writeln!(
                output,
                "        <Type>{}</Type>",
                export_link_type(relationship.link_type)
            );
            let _ = writeln!(
                output,
                "        <LinkLag>{}</LinkLag>",
                (relationship.lag as f64 * TENTHS_PER_DAY).round() as i64
            );
            output.push_str("        <LagFormat>7</LagFormat>\n");
            output.push_str("      </PredecessorLink>\n");
        }

        for baseline in &project.baselines {
            let Some(snapshot) = baseline
                .snapshots
                .iter()
                .find(|snapshot| snapshot.activity_id == activity.id)
            else {
                continue;
            };
            output.push_str("      <Baseline>\n");
            let _ = writeln!(
                output,
                "        <Number>{}</Number>",
                baseline.id.0.saturating_sub(1)
            );
            if let Some(start) = snapshot.baseline_start {
                let _ = writeln!(
                    output,
                    "        <Start>{}</Start>",
                    format_datetime(start, "08:00:00")
                );
            }
            if let Some(finish) = snapshot.baseline_finish {
                let _ = writeln!(
                    output,
                    "        <Finish>{}</Finish>",
                    format_datetime(finish, "17:00:00")
                );
            }
            let _ = writeln!(
                output,
                "        <Duration>{}</Duration>",
                format_duration(snapshot.baseline_duration)
            );
            output.push_str("      </Baseline>\n");
        }

        output.push_str("    </Task>\n");
    }
    output.push_str("  </Tasks>\n");

    output.push_str("  <Resources>\n");
    for (index, resource) in project.resources.iter().enumerate() {
        output.push_str("    <Resource>\n");
        let _ = writeln!(output, "      <UID>{}</UID>", resource.id.0);
        let _ = writeln!(output, "      <ID>{}</ID>", index + 1);
        let _ = writeln!(output, "      <Name>{}</Name>", escape(&resource.name));
        let _ = writeln!(
            output,
            "      <Type>{}</Type>",
            export_resource_kind(resource.kind)
        );
        let _ = writeln!(
            output,
            "      <MaxUnits>{}</MaxUnits>",
            f64::from(resource.capacity)
        );
        output.push_str("    </Resource>\n");
    }
    output.push_str("  </Resources>\n");

    output.push_str("  <Assignments>\n");
    for activity in &project.activities {
        for resource in &activity.resources {
            output.push_str("    <Assignment>\n");
            let _ = writeln!(output, "      <TaskUID>{}</TaskUID>", activity.id.0);
            let _ = writeln!(output, "      <ResourceUID>{}</ResourceUID>", resource.0);
            let _ = writeln!(
                output,
                "      <Units>{}</Units>",
                format_assignment_units(activity.units_for(*resource))
            );
            output.push_str("    </Assignment>\n");
        }
    }
    output.push_str("  </Assignments>\n");

    output.push_str("</Project>\n");
    Ok(output)
}

fn task_uid(task: &Element) -> Result<u64, InterchangeError> {
    task.parse_of::<u64>("UID")
        .or_else(|| task.parse_of::<u64>("ID"))
        .ok_or_else(|| InterchangeError::MissingField("Task/UID".to_string()))
}

fn collect_assignment(
    element: &Element,
    parent_resource: Option<u64>,
    out: &mut Vec<(u64, u64, u32)>,
) -> Result<(), InterchangeError> {
    let task = element
        .parse_of::<u64>("TaskUID")
        .ok_or_else(|| InterchangeError::MissingField("Assignment/TaskUID".to_string()))?;
    let resource = element
        .parse_of::<u64>("ResourceUID")
        .or(parent_resource)
        .ok_or_else(|| InterchangeError::MissingField("Assignment/ResourceUID".to_string()))?;
    out.push((task, resource, import_assignment_units(element)));
    Ok(())
}

/// Read an assignment's `Units` fraction (1 = one whole unit) as basis points.
///
/// A missing or unreadable value means one whole unit, and a non-positive value
/// is raised to one basis point so the model never receives an assignment that
/// consumes nothing.
fn import_assignment_units(element: &Element) -> u32 {
    let Some(fraction) = element.parse_of::<f64>("Units") else {
        return FULL_UNITS;
    };
    if !fraction.is_finite() {
        return FULL_UNITS;
    }
    let units = (fraction * 10_000.0)
        .round()
        .clamp(1.0, f64::from(u32::MAX));
    units as u32
}

/// Write basis points as an MSPDI `Units` fraction (1 = one whole unit).
fn format_assignment_units(basis_points: u32) -> String {
    format!("{}", f64::from(basis_points) / 10_000.0)
}

fn import_constraint(task: &Element) -> Result<Constraint, InterchangeError> {
    let kind = task.parse_of::<i64>("ConstraintType").unwrap_or(0);
    if kind == 0 {
        return Ok(Constraint::AsSoonAsPossible);
    }
    if kind == 1 {
        return Ok(Constraint::AsLateAsPossible);
    }
    let date = task
        .text_of("ConstraintDate")
        .and_then(parse_date_prefix)
        .ok_or_else(|| InterchangeError::MissingField("Task/ConstraintDate".to_string()))?;
    Ok(match kind {
        2 | 4 => Constraint::StartNoEarlierThan(date),
        3 | 6 => Constraint::FinishNoEarlierThan(date),
        5 => Constraint::StartNoLaterThan(date),
        7 => Constraint::FinishNoLaterThan(date),
        8 => Constraint::MustStartOn(date),
        9 => Constraint::MustFinishOn(date),
        other => {
            return Err(InterchangeError::InvalidField {
                field: "Task/ConstraintType".to_string(),
                value: other.to_string(),
            })
        }
    })
}

fn export_constraint(constraint: Constraint) -> (i64, Option<Date>) {
    match constraint {
        Constraint::AsSoonAsPossible => (0, None),
        Constraint::AsLateAsPossible => (1, None),
        Constraint::StartNoEarlierThan(date) => (4, Some(date)),
        Constraint::StartNoLaterThan(date) => (5, Some(date)),
        Constraint::FinishNoEarlierThan(date) => (6, Some(date)),
        Constraint::FinishNoLaterThan(date) => (7, Some(date)),
        Constraint::MustStartOn(date) => (8, Some(date)),
        Constraint::MustFinishOn(date) => (9, Some(date)),
        _ => unreachable!(),
    }
}

fn export_link_type(link_type: LinkType) -> i64 {
    match link_type {
        LinkType::Ff => 0,
        LinkType::Fs => 1,
        LinkType::Sf => 2,
        LinkType::Ss => 3,
    }
}

fn export_resource_kind(kind: ResourceKind) -> i64 {
    match kind {
        ResourceKind::Material => 0,
        ResourceKind::Labour => 1,
        ResourceKind::Equipment => 2,
    }
}

/// MSPDI stores percent complete as a whole percentage, so basis points are
/// rounded to the nearest one (149 → 1%, 150 → 2%).
fn round_to_whole_percent(basis_points: i64) -> i64 {
    (basis_points.saturating_add(50) / 100).clamp(0, 100)
}

fn format_datetime(date: Date, time: &str) -> String {
    format!("{date}T{time}")
}

fn format_duration(days: u32) -> String {
    let hours = u64::from(days) * 8;
    format!("PT{hours}H0M0S")
}

fn parse_duration(text: &str) -> Result<u32, InterchangeError> {
    let trimmed = text.trim();
    if trimmed.eq_ignore_ascii_case("NA") {
        return Ok(0);
    }
    let body = trimmed
        .strip_prefix('P')
        .ok_or_else(|| invalid_duration(trimmed))?;
    let (date_part, time_part) = match body.find('T') {
        Some(index) => (&body[..index], &body[index + 1..]),
        None => (body, ""),
    };
    let days = scalar_sum(date_part, &[('D', 1.0)]);
    let hours = scalar_sum(
        time_part,
        &[('H', 1.0), ('M', 1.0 / 60.0), ('S', 1.0 / 3600.0)],
    );
    let total_days = days + hours / HOURS_PER_DAY;
    if !total_days.is_finite() || total_days < 0.0 {
        return Err(invalid_duration(trimmed));
    }
    Ok(total_days.round() as u32)
}

fn scalar_sum(part: &str, units: &[(char, f64)]) -> f64 {
    let mut total = 0.0;
    let mut number = String::new();
    for character in part.chars() {
        if character.is_ascii_digit() || character == '.' {
            number.push(character);
            continue;
        }
        let value = number.parse::<f64>().unwrap_or(0.0);
        number.clear();
        if let Some((_, factor)) = units.iter().find(|(unit, _)| *unit == character) {
            total += value * factor;
        }
    }
    total
}

fn invalid_duration(value: &str) -> InterchangeError {
    InterchangeError::InvalidField {
        field: "Duration".to_string(),
        value: value.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadence_core::wbs::WbsTree;
    use time::Month;

    fn date(year: i32, month: Month, day: u8) -> Date {
        Date::from_calendar_date(year, month, day).expect("valid date")
    }

    fn sample() -> Project {
        let start = date(2026, Month::January, 5);
        let mut project = Project::new("Bridge & Road", start);

        let mut survey = Activity::new(ActivityId(1), "Survey", 2);
        survey.percent_complete = Some(5000);
        survey.budget_at_completion = Some(150_000);
        survey.actual_cost = Some(75_050);
        survey.actual_start = Some(start);
        survey.actual_finish = Some(date(2026, Month::January, 6));
        project.activities.push(survey);

        let mut excavate = Activity::new(ActivityId(2), "Excavate", 3);
        excavate.constraint = Constraint::StartNoEarlierThan(date(2026, Month::January, 8));
        project.activities.push(excavate);

        project.relationships.push(Relationship {
            id: RelationshipId(1),
            predecessor: ActivityId(1),
            successor: ActivityId(2),
            link_type: LinkType::Fs,
            lag: 1,
        });

        project
            .resources
            .push(Resource::new(ResourceId(1), "Crew A"));
        let mut crane = Resource::with_capacity(ResourceId(2), "Crane", 2);
        crane.kind = ResourceKind::Equipment;
        project.resources.push(crane);

        project.activities[0].resources = vec![ResourceId(1)];
        project.activities[1].resources = vec![ResourceId(1), ResourceId(2)];

        project.baselines.push(Baseline {
            id: BaselineId(1),
            name: "Baseline 1".to_string(),
            created_at: start,
            snapshots: vec![
                ActivityBaselineSnapshot {
                    activity_id: ActivityId(1),
                    baseline_duration: 2,
                    baseline_start: Some(start),
                    baseline_finish: Some(date(2026, Month::January, 6)),
                },
                ActivityBaselineSnapshot {
                    activity_id: ActivityId(2),
                    baseline_duration: 3,
                    baseline_start: Some(date(2026, Month::January, 7)),
                    baseline_finish: Some(date(2026, Month::January, 9)),
                },
            ],
        });

        project
    }

    #[test]
    fn exporting_and_importing_preserves_the_project() {
        let project = sample();
        let document = export(&project).expect("export");
        let (loaded, _) = import(&document).expect("import");

        assert_eq!(loaded.name, project.name);
        assert_eq!(loaded.start_date, project.start_date);
        assert_eq!(loaded.activities.len(), 2);
        assert_eq!(loaded.activities[0].id, ActivityId(1));
        assert_eq!(loaded.activities[0].name, "Survey");
        assert_eq!(loaded.activities[0].original_duration, 2);
        assert_eq!(loaded.activities[1].original_duration, 3);
        assert_eq!(
            loaded.activities[1].constraint,
            Constraint::StartNoEarlierThan(date(2026, Month::January, 8))
        );
        assert_eq!(loaded.activities[0].percent_complete, Some(5000));
        assert_eq!(loaded.activities[0].budget_at_completion, Some(150_000));
        assert_eq!(loaded.activities[0].actual_cost, Some(75_050));
        assert_eq!(
            loaded.activities[0].actual_start,
            Some(date(2026, Month::January, 5))
        );
        assert_eq!(
            loaded.activities[0].actual_finish,
            Some(date(2026, Month::January, 6))
        );

        assert_eq!(loaded.relationships.len(), 1);
        assert_eq!(loaded.relationships[0].predecessor, ActivityId(1));
        assert_eq!(loaded.relationships[0].successor, ActivityId(2));
        assert_eq!(loaded.relationships[0].link_type, LinkType::Fs);
        assert_eq!(loaded.relationships[0].lag, 1);

        assert_eq!(loaded.resources.len(), 2);
        assert_eq!(loaded.resources[0].name, "Crew A");
        assert_eq!(loaded.resources[0].kind, ResourceKind::Labour);
        assert_eq!(loaded.resources[0].capacity, 1);
        assert_eq!(loaded.resources[1].name, "Crane");
        assert_eq!(loaded.resources[1].kind, ResourceKind::Equipment);
        assert_eq!(loaded.resources[1].capacity, 2);

        assert_eq!(loaded.activities[0].resources, vec![ResourceId(1)]);
        assert_eq!(
            loaded.activities[1].resources,
            vec![ResourceId(1), ResourceId(2)]
        );

        assert_eq!(loaded.baselines.len(), 1);
        assert_eq!(loaded.baselines[0].snapshots.len(), 2);
        assert_eq!(loaded.baselines[0].snapshots[0].baseline_duration, 2);
        assert_eq!(
            loaded.baselines[0].snapshots[0].baseline_start,
            Some(date(2026, Month::January, 5))
        );
    }

    // MSPDI WBS codes and OutlineLevel are now imported. The reader
    // rebuilds the hierarchy from OutlineLevel (1 = top-level under the
    // project root) and stores each task's WBS string on the corresponding
    // WbsNode as external_code. Export (WBS-3) will emit all three elements.
    #[test]
    fn wbs_hierarchy_and_codes_on_import() {
        let mspdi = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Project xmlns="http://schemas.microsoft.com/project">
  <Name>WBS Import</Name>
  <StartDate>2026-01-05T08:00:00</StartDate>
  <Tasks>
    <Task>
      <UID>1</UID>
      <Name>Survey</Name>
      <Duration>PT8H0M0S</Duration>
      <WBS>42</WBS>
      <OutlineNumber>1.1</OutlineNumber>
      <OutlineLevel>1</OutlineLevel>
      <ConstraintType>0</ConstraintType>
    </Task>
    <Task>
      <UID>2</UID>
      <Name>Excavate</Name>
      <Duration>PT16H0M0S</Duration>
      <WBS>A.01.03</WBS>
      <OutlineNumber>1.2</OutlineNumber>
      <OutlineLevel>1</OutlineLevel>
      <ConstraintType>0</ConstraintType>
    </Task>
  </Tasks>
</Project>"#;

        let (loaded, _) = import(mspdi).expect("import");
        // Root + 2 task nodes = 3 nodes total.
        assert_eq!(loaded.wbs.nodes().len(), 3);
        // Both activities should have WBS assigned.
        assert!(loaded
            .activities
            .iter()
            .all(|activity| activity.wbs.is_some()));
        schedule(&loaded).expect("WBS must not block scheduling");
        // Verify codes are stored on nodes.
        let survey_wbs = loaded
            .activities
            .iter()
            .find(|a| a.name == "Survey")
            .and_then(|a| a.wbs)
            .and_then(|id| loaded.wbs.node(id))
            .and_then(|n| n.external_code.clone());
        assert_eq!(survey_wbs, Some("42".to_string()));
        let excavate_wbs = loaded
            .activities
            .iter()
            .find(|a| a.name == "Excavate")
            .and_then(|a| a.wbs)
            .and_then(|id| loaded.wbs.node(id))
            .and_then(|n| n.external_code.clone());
        assert_eq!(excavate_wbs, Some("A.01.03".to_string()));
    }

    // Round-trip: WBS codes and hierarchy must survive import → export → import
    // preserving every WBS string byte-identically, hierarchy depth, and order.
    #[test]
    fn wbs_codes_and_hierarchy_round_trip_through_mspdi() {
        let mspdi = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Project xmlns="http://schemas.microsoft.com/project">
  <Name>WBS Round Trip</Name>
  <StartDate>2026-01-05T08:00:00</StartDate>
  <Tasks>
    <Task>
      <UID>1</UID>
      <Name>Survey</Name>
      <Duration>PT8H0M0S</Duration>
      <WBS>42</WBS>
      <OutlineNumber>1.1</OutlineNumber>
      <OutlineLevel>1</OutlineLevel>
      <ConstraintType>0</ConstraintType>
    </Task>
    <Task>
      <UID>2</UID>
      <Name>Excavate</Name>
      <Duration>PT16H0M0S</Duration>
      <WBS>A.01.03</WBS>
      <OutlineNumber>1.2</OutlineNumber>
      <OutlineLevel>1</OutlineLevel>
      <ConstraintType>0</ConstraintType>
    </Task>
    <Task>
      <UID>3</UID>
      <Name>Piling</Name>
      <Duration>PT24H0M0S</Duration>
      <WBS>A.01.03.1</WBS>
      <OutlineNumber>1.2.1</OutlineNumber>
      <OutlineLevel>2</OutlineLevel>
      <ConstraintType>0</ConstraintType>
    </Task>
    <Task>
      <UID>4</UID>
      <Name>Pouring</Name>
      <Duration>PT16H0M0S</Duration>
      <WBS>A.01.03.2</WBS>
      <OutlineNumber>1.2.2</OutlineNumber>
      <OutlineLevel>2</OutlineLevel>
      <ConstraintType>0</ConstraintType>
    </Task>
  </Tasks>
</Project>"#;

        // First import
        let (loaded, _) = import(mspdi).expect("first import");
        schedule(&loaded).expect("WBS must not block scheduling");

        // Verify initial codes
        let survey_wbs_1 = loaded
            .activities
            .iter()
            .find(|a| a.name == "Survey")
            .and_then(|a| a.wbs)
            .and_then(|id| loaded.wbs.node(id))
            .and_then(|n| n.external_code.clone());
        assert_eq!(survey_wbs_1, Some("42".to_string()));

        let excavate_wbs_1 = loaded
            .activities
            .iter()
            .find(|a| a.name == "Excavate")
            .and_then(|a| a.wbs)
            .and_then(|id| loaded.wbs.node(id))
            .and_then(|n| n.external_code.clone());
        assert_eq!(excavate_wbs_1, Some("A.01.03".to_string()));

        let piling_wbs_1 = loaded
            .activities
            .iter()
            .find(|a| a.name == "Piling")
            .and_then(|a| a.wbs)
            .and_then(|id| loaded.wbs.node(id))
            .and_then(|n| n.external_code.clone());
        assert_eq!(piling_wbs_1, Some("A.01.03.1".to_string()));

        let pouring_wbs_1 = loaded
            .activities
            .iter()
            .find(|a| a.name == "Pouring")
            .and_then(|a| a.wbs)
            .and_then(|id| loaded.wbs.node(id))
            .and_then(|n| n.external_code.clone());
        assert_eq!(pouring_wbs_1, Some("A.01.03.2".to_string()));

        // Export
        let document = export(&loaded).expect("export");

        // Verify export contains all three WBS elements for each task
        assert!(
            document.contains("<OutlineLevel>1</OutlineLevel>"),
            "missing OutlineLevel 1"
        );
        assert!(
            document.contains("<OutlineLevel>2</OutlineLevel>"),
            "missing OutlineLevel 2"
        );
        assert!(
            document.contains("<OutlineNumber>1.1</OutlineNumber>"),
            "missing OutlineNumber 1.1"
        );
        assert!(
            document.contains("<OutlineNumber>1.2</OutlineNumber>"),
            "missing OutlineNumber 1.2"
        );
        assert!(
            document.contains("<OutlineNumber>1.2.1</OutlineNumber>"),
            "missing OutlineNumber 1.2.1"
        );
        assert!(
            document.contains("<OutlineNumber>1.2.2</OutlineNumber>"),
            "missing OutlineNumber 1.2.2"
        );
        assert!(document.contains("<WBS>42</WBS>"), "missing WBS 42");
        assert!(
            document.contains("<WBS>A.01.03</WBS>"),
            "missing WBS A.01.03"
        );
        assert!(
            document.contains("<WBS>A.01.03.1</WBS>"),
            "missing WBS A.01.03.1"
        );
        assert!(
            document.contains("<WBS>A.01.03.2</WBS>"),
            "missing WBS A.01.03.2"
        );

        // Re-import
        let (reloaded, _) = import(&document).expect("second import");
        schedule(&reloaded).expect("WBS must not block scheduling");

        // Verify hierarchy preserved: root + 4 task nodes = 5 nodes total
        assert_eq!(reloaded.wbs.nodes().len(), 5);

        // Verify all activities have WBS assigned
        assert!(reloaded
            .activities
            .iter()
            .all(|activity| activity.wbs.is_some()));

        // Verify WBS codes preserved byte-identically
        let survey_wbs_2 = reloaded
            .activities
            .iter()
            .find(|a| a.name == "Survey")
            .and_then(|a| a.wbs)
            .and_then(|id| reloaded.wbs.node(id))
            .and_then(|n| n.external_code.clone());
        assert_eq!(
            survey_wbs_2,
            Some("42".to_string()),
            "Survey WBS not preserved"
        );

        let excavate_wbs_2 = reloaded
            .activities
            .iter()
            .find(|a| a.name == "Excavate")
            .and_then(|a| a.wbs)
            .and_then(|id| reloaded.wbs.node(id))
            .and_then(|n| n.external_code.clone());
        assert_eq!(
            excavate_wbs_2,
            Some("A.01.03".to_string()),
            "Excavate WBS not preserved"
        );

        let piling_wbs_2 = reloaded
            .activities
            .iter()
            .find(|a| a.name == "Piling")
            .and_then(|a| a.wbs)
            .and_then(|id| reloaded.wbs.node(id))
            .and_then(|n| n.external_code.clone());
        assert_eq!(
            piling_wbs_2,
            Some("A.01.03.1".to_string()),
            "Piling WBS not preserved"
        );

        let pouring_wbs_2 = reloaded
            .activities
            .iter()
            .find(|a| a.name == "Pouring")
            .and_then(|a| a.wbs)
            .and_then(|id| reloaded.wbs.node(id))
            .and_then(|n| n.external_code.clone());
        assert_eq!(
            pouring_wbs_2,
            Some("A.01.03.2".to_string()),
            "Pouring WBS not preserved"
        );

        // Verify OutlineLevel preserved
        // Survey is level 1 (child of root)
        // Excavate is level 1 (child of root)
        // Piling is level 2 (child of Excavate)
        // Pouring is level 2 (child of Excavate)
        assert_eq!(
            reloaded.wbs.depth(
                reloaded
                    .activities
                    .iter()
                    .find(|a| a.name == "Survey")
                    .unwrap()
                    .wbs
                    .unwrap()
            ),
            Some(1)
        );
        assert_eq!(
            reloaded.wbs.depth(
                reloaded
                    .activities
                    .iter()
                    .find(|a| a.name == "Excavate")
                    .unwrap()
                    .wbs
                    .unwrap()
            ),
            Some(1)
        );
        assert_eq!(
            reloaded.wbs.depth(
                reloaded
                    .activities
                    .iter()
                    .find(|a| a.name == "Piling")
                    .unwrap()
                    .wbs
                    .unwrap()
            ),
            Some(2)
        );
        assert_eq!(
            reloaded.wbs.depth(
                reloaded
                    .activities
                    .iter()
                    .find(|a| a.name == "Pouring")
                    .unwrap()
                    .wbs
                    .unwrap()
            ),
            Some(2)
        );

        // Verify order preserved (preorder traversal)
        fn preorder(tree: &WbsTree) -> Vec<WbsId> {
            let mut result = Vec::new();
            fn visit(tree: &WbsTree, id: WbsId, out: &mut Vec<WbsId>) {
                out.push(id);
                if let Some(node) = tree.node(id) {
                    for child in &node.children {
                        visit(tree, *child, out);
                    }
                }
            }
            visit(tree, tree.root(), &mut result);
            result
        }
        let order: Vec<String> = preorder(&reloaded.wbs)
            .iter()
            .filter_map(|id| reloaded.wbs.node(*id).map(|n| n.name.clone()))
            .collect();
        assert_eq!(
            order,
            vec!["Project", "Survey", "Excavate", "Piling", "Pouring"]
        );
    }

    // Round-trip: named calendars (weekly pattern + holidays) must survive
    // export → import instead of being silently dropped by the writer.
    #[test]
    fn named_calendars_round_trip_through_mspdi() {
        let start = date(2026, Month::January, 5);
        let mut project = Project::new("Calendar Round Trip", start);
        let six_day = Calendar::new([true, true, true, true, true, true, false])
            .expect("six-day week")
            .with_holiday(date(2026, Month::January, 1));
        project
            .calendars
            .add(CalendarId(1), "Six day", six_day.clone())
            .expect("add calendar");

        let mut survey = Activity::new(ActivityId(1), "Survey", 2);
        survey.calendar = Some(CalendarId(1));
        project.activities.push(survey);

        let document = export(&project).expect("export");
        assert!(document.contains("<WeekDays>"), "missing standard weekdays");
        assert!(document.contains("<DayType>1</DayType>"));
        assert!(document.contains("<DayWorking>0</DayWorking>"));
        assert!(
            document.contains("<Exceptions>"),
            "missing standard exceptions"
        );
        assert!(document.contains("<TimePeriod>"));
        assert!(document.contains("<IsBaseCalendar>1</IsBaseCalendar>"));
        assert!(!document.contains("<WorkWeek>1111110</WorkWeek>"));
        assert!(!document.contains("<Date>2026-01-01</Date>"));

        let (loaded, _) = import(&document).expect("import");
        assert_eq!(loaded.calendars.len(), 1);
        let named = loaded.calendars.named(CalendarId(1)).expect("named");
        assert_eq!(named.name, "Six day");
        assert_eq!(
            named.calendar.working_weekdays(),
            [true, true, true, true, true, true, false]
        );
        assert!(named
            .calendar
            .holidays()
            .contains(&date(2026, Month::January, 1)));
    }

    // Read the documented MSPDI calendar shape, not a Cadence-private
    // self-round-trip. DayType 1 is Sunday and Cadence weeks start on Monday.
    #[test]
    fn standard_mspdi_calendar_elements_are_read() {
        let mspdi = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Project xmlns="http://schemas.microsoft.com/project">
  <Name>Holiday Test</Name>
  <StartDate>2026-01-05T08:00:00</StartDate>
  <Calendars>
    <Calendar>
      <UID>1</UID>
      <Name>Sunday only</Name>
      <IsBaseCalendar>1</IsBaseCalendar>
      <WeekDays>
        <WeekDay><DayType>1</DayType><DayWorking>1</DayWorking></WeekDay>
        <WeekDay><DayType>2</DayType><DayWorking>0</DayWorking></WeekDay>
        <WeekDay><DayType>3</DayType><DayWorking>0</DayWorking></WeekDay>
        <WeekDay><DayType>4</DayType><DayWorking>0</DayWorking></WeekDay>
        <WeekDay><DayType>5</DayType><DayWorking>0</DayWorking></WeekDay>
        <WeekDay><DayType>6</DayType><DayWorking>0</DayWorking></WeekDay>
        <WeekDay><DayType>7</DayType><DayWorking>0</DayWorking></WeekDay>
      </WeekDays>
      <Exceptions>
        <Exception>
          <EnteredByOccurrences>0</EnteredByOccurrences>
          <TimePeriod>
            <FromDate>2026-01-01T00:00:00</FromDate>
            <ToDate>2026-01-02T23:59:00</ToDate>
          </TimePeriod>
          <Name>New Year</Name>
          <DayWorking>0</DayWorking>
        </Exception>
        <Exception>
          <EnteredByOccurrences>0</EnteredByOccurrences>
          <TimePeriod>
            <FromDate>2026-12-25T00:00:00</FromDate>
            <ToDate>2026-12-25T23:59:00</ToDate>
          </TimePeriod>
          <Name>Christmas</Name>
          <DayWorking>0</DayWorking>
        </Exception>
        <Exception>
          <EnteredByOccurrences>0</EnteredByOccurrences>
          <TimePeriod>
            <FromDate>2007-01-01T00:00:00</FromDate>
            <ToDate>2026-01-01T23:59:00</ToDate>
          </TimePeriod>
          <Occurrences>20</Occurrences>
          <Name>New Year's Day</Name>
          <Type>2</Type>
          <Month>0</Month>
          <MonthDay>1</MonthDay>
          <DayWorking>0</DayWorking>
        </Exception>
      </Exceptions>
    </Calendar>
  </Calendars>
  <Tasks>
    <Task>
      <UID>1</UID>
      <Name>Survey</Name>
      <Duration>PT8H0M0S</Duration>
      <ConstraintType>0</ConstraintType>
    </Task>
  </Tasks>
</Project>"#;

        let (loaded, _) = import(mspdi).expect("import");
        let named = loaded.calendars.named(CalendarId(1)).expect("named");
        assert_eq!(
            named.calendar.working_weekdays(),
            [false, false, false, false, false, false, true]
        );
        assert_eq!(named.calendar.holidays().len(), 3);
        assert!(named
            .calendar
            .holidays()
            .contains(&date(2026, Month::January, 1)));
        assert!(named
            .calendar
            .holidays()
            .contains(&date(2026, Month::January, 2)));
        assert!(named
            .calendar
            .holidays()
            .contains(&date(2026, Month::December, 25)));
        assert!(!named
            .calendar
            .holidays()
            .contains(&date(2020, Month::January, 1)));
    }

    // Round-trip: an activity's named-calendar selection must survive
    // export → import (Task/CalendarUID).
    #[test]
    fn activity_calendar_assignment_round_trips() {
        let start = date(2026, Month::January, 5);
        let mut project = Project::new("Assignment Round Trip", start);
        let six_day =
            Calendar::new([true, true, true, true, true, true, false]).expect("six-day week");
        project
            .calendars
            .add(CalendarId(1), "Six day", six_day)
            .expect("add calendar");

        let mut survey = Activity::new(ActivityId(1), "Survey", 2);
        survey.calendar = Some(CalendarId(1));
        project.activities.push(survey);
        // A second activity stays on the project default.
        project
            .activities
            .push(Activity::new(ActivityId(2), "Excavate", 3));

        let document = export(&project).expect("export");
        assert!(document.contains("<CalendarUID>1</CalendarUID>"));

        let (loaded, _) = import(&document).expect("import");
        assert_eq!(loaded.activities[0].calendar, Some(CalendarId(1)));
        assert_eq!(loaded.activities[1].calendar, None);
    }

    // Legacy Cadence calendar shapes remain readable.
    #[test]
    fn named_calendars_are_imported_from_mspdi() {
        let mspdi = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Project xmlns="http://schemas.microsoft.com/project">
  <Name>Calendar Test</Name>
  <StartDate>2026-01-05T08:00:00</StartDate>
  <Calendars>
    <Calendar>
      <UID>1</UID>
      <Name>Six day</Name>
      <WorkWeek>1111110</WorkWeek>
      <Date>2026-01-01</Date>
    </Calendar>
  </Calendars>
  <Tasks>
    <Task>
      <UID>1</UID>
      <Name>Survey</Name>
      <Duration>PT8H0M0S</Duration>
      <ConstraintType>0</ConstraintType>
    </Task>
  </Tasks>
</Project>"#;

        let (loaded, _) = import(mspdi).expect("import");
        // Earlier Cadence files keep their weekly pattern and flat holidays.
        assert_eq!(loaded.calendars.len(), 1);
        let named = loaded.calendars.named(CalendarId(1)).expect("named");
        assert_eq!(named.name, "Six day");
        assert_eq!(
            named.calendar.working_weekdays(),
            [true, true, true, true, true, true, false]
        );
        assert!(named
            .calendar
            .holidays()
            .contains(&date(2026, Month::January, 1)));
    }

    #[test]
    fn milestones_are_exported_with_zero_duration() {
        let start = date(2026, Month::January, 5);
        let mut project = Project::new("Milestones", start);
        project
            .activities
            .push(Activity::new(ActivityId(1), "Handover", 0));

        let document = export(&project).expect("export");
        assert!(document.contains("<Duration>PT0H0M0S</Duration>"));
        assert!(document.contains("<Milestone>1</Milestone>"));

        let (loaded, _) = import(&document).expect("import");
        assert_eq!(loaded.activities[0].original_duration, 0);
    }

    #[test]
    fn a_hand_written_document_is_read() {
        let document = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Project xmlns="http://schemas.microsoft.com/project">
  <Name>Handover</Name>
  <StartDate>2026-02-02T08:00:00</StartDate>
  <Tasks>
    <Task>
      <UID>10</UID>
      <Name>Design</Name>
      <Duration>PT24H0M0S</Duration>
      <ConstraintType>4</ConstraintType>
      <ConstraintDate>2026-02-03T08:00:00</ConstraintDate>
      <PredecessorLink>
        <PredecessorUID>11</PredecessorUID>
        <Type>3</Type>
        <LinkLag>4800</LinkLag>
      </PredecessorLink>
    </Task>
    <Task>
      <UID>11</UID>
      <Name>Build</Name>
      <Duration>P1D</Duration>
      <ConstraintType>0</ConstraintType>
      <ConstraintDate>NA</ConstraintDate>
    </Task>
  </Tasks>
  <Resources>
    <Resource>
      <UID>0</UID>
      <Name></Name>
    </Resource>
    <Resource>
      <UID>5</UID>
      <Name>Site crew</Name>
      <Type>1</Type>
      <MaxUnits>3.00</MaxUnits>
      <Assignment>
        <TaskUID>10</TaskUID>
        <Units>1</Units>
      </Assignment>
    </Resource>
  </Resources>
</Project>"#;

        let (project, _) = import(document).expect("import");
        assert_eq!(project.name, "Handover");
        assert_eq!(project.activities.len(), 2);
        assert_eq!(project.activities[0].id, ActivityId(10));
        assert_eq!(project.activities[0].original_duration, 3);
        assert_eq!(
            project.activities[0].constraint,
            Constraint::StartNoEarlierThan(date(2026, Month::February, 3))
        );
        assert_eq!(project.activities[1].original_duration, 1);
        assert_eq!(project.relationships.len(), 1);
        assert_eq!(project.relationships[0].link_type, LinkType::Ss);
        assert_eq!(project.relationships[0].lag, 1);
        // The empty placeholder resource is skipped.
        assert_eq!(project.resources.len(), 1);
        assert_eq!(project.resources[0].id, ResourceId(5));
        assert_eq!(project.resources[0].capacity, 3);
        // The assignment nested inside the resource is read.
        assert_eq!(project.activities[0].resources, vec![ResourceId(5)]);
        assert_eq!(project.activities[0].units_for(ResourceId(5)), FULL_UNITS);
    }

    #[test]
    fn assignment_units_are_read_as_a_fraction_of_one_whole_unit() {
        let document = r#"<Project>
            <StartDate>2026-01-05</StartDate>
            <Tasks><Task><UID>1</UID><Name>A</Name></Task></Tasks>
            <Resources><Resource><UID>2</UID><Name>Crew</Name></Resource></Resources>
            <Assignments>
              <Assignment>
                <TaskUID>1</TaskUID>
                <ResourceUID>2</ResourceUID>
                <Units>0.5</Units>
              </Assignment>
            </Assignments>
        </Project>"#;

        let (project, _) = import(document).expect("import");
        assert_eq!(project.activities[0].resources, vec![ResourceId(2)]);
        assert_eq!(project.activities[0].units_for(ResourceId(2)), 5_000);
    }

    #[test]
    fn assignment_units_round_trip_as_a_fraction() {
        let start = date(2026, Month::January, 5);
        let mut project = Project::new("Units", start);
        project.resources.push(Resource::new(ResourceId(1), "Crew"));

        let mut activity = Activity::new(ActivityId(1), "Pour", 3);
        activity.resources = vec![ResourceId(1)];
        activity.set_units_for(ResourceId(1), 2_500);
        project.activities.push(activity);

        let document = export(&project).expect("export");
        assert!(document.contains("<Units>0.25</Units>"));

        let (loaded, _) = import(&document).expect("import");
        assert_eq!(loaded.activities[0].units_for(ResourceId(1)), 2_500);
        // MSPDI carries no resource rate, so it imports as zero.
        assert_eq!(loaded.resources[0].cost_per_unit, 0);
    }

    #[test]
    fn a_missing_start_date_is_rejected() {
        let error = import("<Project><Name>No start</Name></Project>").expect_err("no start");
        assert_eq!(
            error,
            InterchangeError::MissingField("Project/StartDate".to_string())
        );
    }

    #[test]
    fn a_non_project_root_is_rejected() {
        let error = import("<Spreadsheet><StartDate>2026-01-05</StartDate></Spreadsheet>")
            .expect_err("wrong root");
        assert!(matches!(error, InterchangeError::Unsupported(_)));
    }

    #[test]
    fn a_dated_constraint_without_a_date_is_rejected() {
        let document = r#"<Project>
            <StartDate>2026-01-05</StartDate>
            <Tasks><Task><UID>1</UID><ConstraintType>4</ConstraintType></Task></Tasks>
        </Project>"#;
        let error = import(document).expect_err("missing constraint date");
        assert_eq!(
            error,
            InterchangeError::MissingField("Task/ConstraintDate".to_string())
        );
    }

    #[test]
    fn durations_convert_at_eight_hours_per_day() {
        assert_eq!(parse_duration("PT0H0M0S").expect("zero"), 0);
        assert_eq!(parse_duration("PT8H0M0S").expect("one"), 1);
        assert_eq!(parse_duration("PT24H0M0S").expect("three"), 3);
        assert_eq!(parse_duration("P2D").expect("two"), 2);
        assert_eq!(parse_duration("P1DT4H0M0S").expect("one and a half"), 2);
        assert!(parse_duration("not a duration").is_err());
    }

    #[test]
    fn percent_complete_is_quantised_to_whole_percents() {
        // MSPDI's PercentComplete is an integer 0-100, so anything finer is
        // rounded to the nearest percent rather than truncated.
        assert_eq!(round_to_whole_percent(0), 0);
        assert_eq!(round_to_whole_percent(49), 0);
        assert_eq!(round_to_whole_percent(50), 1);
        assert_eq!(round_to_whole_percent(149), 1);
        assert_eq!(round_to_whole_percent(150), 2);
        assert_eq!(round_to_whole_percent(5_000), 50);
        assert_eq!(round_to_whole_percent(10_000), 100);

        let mut project = Project::new("Percent", date(2026, Month::January, 5));
        let mut activity = Activity::new(ActivityId(1), "Half a percent", 1);
        activity.percent_complete = Some(150);
        project.activities.push(activity);

        let document = export(&project).expect("export");
        assert!(document.contains("<PercentComplete>2</PercentComplete>"));
        let (loaded, _) = import(&document).expect("import");
        assert_eq!(loaded.activities[0].percent_complete, Some(200));
    }

    #[test]
    fn accounts_round_trip_through_minor_units() {
        assert_eq!(parse_money("1500.00"), Some(150_000));
        assert_eq!(parse_money("0"), Some(0));
        assert_eq!(parse_money("-12.34"), Some(-1_234));
        assert_eq!(parse_money("oops"), None);
        assert_eq!(format_money(150_000), "1500.00");
        assert_eq!(format_money(-1_234), "-12.34");
    }

    #[test]
    fn duplicate_activity_ids_are_rejected() {
        let document = r#"<Project>
            <StartDate>2026-01-05</StartDate>
            <Tasks>
              <Task><UID>1</UID><Name>A</Name></Task>
              <Task><UID>1</UID><Name>B</Name></Task>
            </Tasks>
        </Project>"#;
        let error = import(document).expect_err("duplicate UID");
        assert!(matches!(error, InterchangeError::InvalidField { .. }));
    }

    #[test]
    fn unknown_resource_type_is_rejected() {
        let document = r#"<Project>
            <StartDate>2026-01-05</StartDate>
            <Resources>
              <Resource><UID>1</UID><Name>R</Name><Type>3</Type></Resource>
            </Resources>
        </Project>"#;
        let error = import(document).expect_err("unknown type");
        assert!(
            matches!(error, InterchangeError::InvalidField { field, .. } if field == "Resource/Type")
        );
    }
}
