//! Critical Path Method engine.
//!
//! The engine is a pure function of a [`Project`]: it validates the
//! relationship graph, performs a forward pass (earliest dates), a backward
//! pass (latest dates), and derives total float, free float, and the critical
//! activities. It never mutates its input and never blocks or hangs on a
//! cyclic graph.
//!
//! # Relationship semantics
//!
//! Let `ES`/`EF` be the early start/finish of the predecessor and `dur` the
//! successor duration, all in working days:
//!
//! | Type | Forward constraint |
//! |------|--------------------|
//! | FS   | `ES_succ >= EF_pred + 1 + lag` |
//! | SS   | `ES_succ >= ES_pred + lag` |
//! | FF   | `EF_succ >= EF_pred + lag` |
//! | SF   | `EF_succ >= ES_pred + lag` |
//!
//! The `+ 1` in FS means a zero-lag finish-to-start relationship consumes the
//! next working day, the conventional CPM interpretation. Negative lags are
//! leads. Durations are inclusive: an activity of duration 1 starting on Monday
//! finishes on Monday, and a duration of 0 is a milestone.
//!
//! # Multiple calendars
//!
//! Each activity may select a named calendar and otherwise inherits the project
//! default. When a relationship crosses calendars, the **successor's** calendar
//! governs the forward pass constraint (when the successor may start or
//! finish), while the **predecessor's** calendar governs the backward pass
//! (how late it may finish). This keeps every activity's dates on its own
//! working days. See `docs/decisions.md` D6.
//!
//! # Constraints
//!
//! Each activity carries a [`Constraint`]. Date constraints are inclusive
//! bounds on the activity's own calendar: a lower bound moves forward to the
//! next working day and an upper bound moves backward to the previous working
//! day. `StartNoEarlierThan` and `FinishNoEarlierThan` raise the forward-pass
//! dates; `StartNoLaterThan` and `FinishNoLaterThan` cap the backward-pass
//! dates. An upper bound that the earliest feasible schedule already misses is
//! a [`SchedError::ConstraintViolated`], not negative float by stealth.
//!
//! `MustStartOn` is a start-typed pin and `MustFinishOn` a finish-typed pin, so
//! they keep the same rounding in both passes — forward and backward
//! respectively. Both passes therefore pin the identical working day and the
//! activity carries zero total float, even when the constraint date falls on a
//! non-working day. See `docs/decisions.md` D10 and D29. The progress-driven mode
//! ([`schedule_with_progress`]) applies the same pins to work that has not
//! started; recorded actual dates are never moved by a constraint.
//!
//! [`ActivitySchedule`] always exposes the CPM bounds (`early_*`, `late_*`)
//! and additionally reports `scheduled_*`. ASAP activities report their early
//! dates. ALAP activities report their late dates, pulled back only where a
//! successor's scheduled date would otherwise be violated; precedence always
//! wins over the ALAP preference.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::{Date, Duration, Month};

use crate::calendar_set::CalendarId;
use crate::model::{
    saturate_i64, Activity, ActivityBaselineSnapshot, ActivityId, Baseline, BaselineId, Calendar,
    CalendarError, Constraint, EvmMetrics, LinkType, LookaheadSnapshot, LookaheadSnapshotEntry,
    LookaheadSnapshotId, Project, RelationshipId, ResourceId, FULL_UNITS,
};
use crate::wbs::WbsId;

/// Errors returned by [`schedule`].
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SchedError {
    /// Two activities share an identifier.
    #[error("duplicate activity id {0}")]
    DuplicateActivity(ActivityId),
    /// Two relationships share an identifier.
    #[error("duplicate relationship id {0}")]
    DuplicateRelationship(RelationshipId),
    /// A relationship refers to an activity that is not in the project.
    #[error("relationship {relationship} references unknown activity {activity}")]
    UnknownActivity {
        /// Relationship containing the bad reference.
        relationship: RelationshipId,
        /// Missing activity identifier.
        activity: ActivityId,
    },
    /// The relationship graph contains a cycle.
    #[error("relationship cycle detected: {path:?}")]
    Cycle {
        /// Cycle path, with the repeated starting activity at both ends.
        path: Vec<ActivityId>,
    },
    /// Lag arithmetic overflowed the supported integer range.
    #[error("arithmetic overflow while scheduling")]
    ArithmeticOverflow,
    /// The project calendar could not perform the requested arithmetic.
    #[error(transparent)]
    Calendar(#[from] CalendarError),
    /// An activity selects a named calendar that does not exist.
    #[error("activity {activity} selects unknown calendar {calendar}")]
    UnknownCalendar {
        /// Activity with the bad selection.
        activity: ActivityId,
        /// Missing calendar identifier.
        calendar: CalendarId,
    },
    /// An activity references a WBS node that does not exist.
    #[error("activity {activity} references unknown WBS node {wbs}")]
    UnknownWbs {
        /// Activity with the bad reference.
        activity: ActivityId,
        /// Missing WBS node identifier.
        wbs: WbsId,
    },
    /// A hard upper-bound constraint cannot be met by the earliest schedule.
    #[error("activity {activity} cannot satisfy its constraint: {constraint}")]
    ConstraintViolated {
        /// Activity carrying the unsatisfiable constraint.
        activity: ActivityId,
        /// Constraint that could not be met.
        constraint: Constraint,
    },
}

/// Scheduled dates and float for one activity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivitySchedule {
    /// Activity identifier.
    pub id: ActivityId,
    /// Earliest start produced by the forward pass.
    pub early_start: Date,
    /// Earliest finish produced by the forward pass.
    pub early_finish: Date,
    /// Latest start produced by the backward pass.
    pub late_start: Date,
    /// Latest finish produced by the backward pass.
    pub late_finish: Date,
    /// Start date used for reporting: early for ASAP, late for ALAP.
    pub scheduled_start: Date,
    /// Finish date used for reporting: early for ASAP, late for ALAP.
    pub scheduled_finish: Date,
    /// Total float in working days (`late_start - early_start`).
    pub total_float: i64,
    /// Free float in working days; equals total float for terminal activities.
    pub free_float: i64,
    /// True when total float is zero or negative.
    pub critical: bool,
}

/// Result of a complete CPM calculation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Schedule {
    /// First working day of the project.
    pub project_start: Date,
    /// Latest early finish in the project.
    pub project_finish: Date,
    /// One result per activity, in project order.
    pub activities: Vec<ActivitySchedule>,
    /// Critical activities ordered by early start, then identifier.
    pub critical_path: Vec<ActivityId>,
}

impl Schedule {
    /// Look up a scheduled activity by identifier.
    pub fn activity(&self, id: ActivityId) -> Option<&ActivitySchedule> {
        self.activities.iter().find(|activity| activity.id == id)
    }

    /// Copy this schedule into the optional cached fields on [`Project`]
    /// activities.
    pub fn apply_to(&self, project: &mut Project) {
        let positions: HashMap<ActivityId, usize> = project
            .activities
            .iter()
            .enumerate()
            .map(|(position, activity)| (activity.id, position))
            .collect();

        for result in &self.activities {
            if let Some(&position) = positions.get(&result.id) {
                let activity = &mut project.activities[position];
                activity.early_start = Some(result.early_start);
                activity.early_finish = Some(result.early_finish);
                activity.late_start = Some(result.late_start);
                activity.late_finish = Some(result.late_finish);
                activity.scheduled_start = Some(result.scheduled_start);
                activity.scheduled_finish = Some(result.scheduled_finish);
                activity.total_float = Some(result.total_float);
                activity.free_float = Some(result.free_float);
                activity.critical = result.critical;
            }
        }
    }
}

/// A single resource assignment active on a given day.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourceAssignment {
    /// Resource identifier.
    pub resource_id: ResourceId,
    /// Activity identifier using the resource.
    pub activity_id: ActivityId,
    /// Units the assignment consumes on the day, in basis points
    /// (`10_000` is one whole resource unit; see [`FULL_UNITS`]).
    pub units: u32,
}

/// Resource histogram: for each working day in the project window, the set of
/// (resource, activity) pairs actively consuming that resource.
///
/// Each activity with assigned resources contributes one entry per resource for
/// every working day between its scheduled start and scheduled finish
/// (inclusive). Activities with no scheduled dates or no resources contribute
/// nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResourceHistogram {
    /// Working days to resource assignments active on that day, in chronological
    /// order.
    pub entries: BTreeMap<Date, Vec<ResourceAssignment>>,
}

impl ResourceHistogram {
    /// Number of distinct working days with at least one resource active.
    pub fn days_with_usage(&self) -> usize {
        self.entries.len()
    }

    /// Resources active on a given date, in insertion order.
    pub fn assignments_on(&self, date: Date) -> Option<&Vec<ResourceAssignment>> {
        self.entries.get(&date)
    }
}

/// Distinct resource identifiers of an activity, in first-seen order.
///
/// An activity that lists the same resource more than once still consumes that
/// resource only once per working day, so the histogram and conflict passes
/// must not double-count the duplicate.
fn distinct_resources(resources: &[ResourceId]) -> Vec<ResourceId> {
    let mut distinct = Vec::with_capacity(resources.len());
    for &resource_id in resources {
        if !distinct.contains(&resource_id) {
            distinct.push(resource_id);
        }
    }
    distinct
}

/// Build a resource histogram from a schedule and project.
///
/// For every activity that has scheduled dates and at least one assigned
/// resource, emit an entry for each working day between its scheduled start and
/// scheduled finish (inclusive) under the activity's own calendar.
pub fn resource_histogram(project: &Project, schedule: &Schedule) -> ResourceHistogram {
    let mut histogram = ResourceHistogram::default();

    for result in &schedule.activities {
        let Some(activity) = project.activity(result.id) else {
            continue;
        };
        if activity.resources.is_empty() {
            continue;
        }

        let calendar = match activity.calendar {
            None => &project.calendar,
            Some(id) => project.calendars.calendar(id).unwrap_or(&project.calendar),
        };

        let resources = distinct_resources(&activity.resources);
        let mut day = result.scheduled_start;
        let finish = result.scheduled_finish;
        while day <= finish {
            if calendar.is_working_day(day) {
                for &resource_id in &resources {
                    histogram
                        .entries
                        .entry(day)
                        .or_default()
                        .push(ResourceAssignment {
                            resource_id,
                            activity_id: result.id,
                            units: activity.units_for(resource_id),
                        });
                }
            }
            let Some(next) = day.checked_add(Duration::days(1)) else {
                // Cannot advance further without overflow; the date range is
                // unbounded by the calendar, so stop processing this activity
                // rather than crashing the process.
                break;
            };
            day = next;
        }
    }

    histogram
}

/// A resource that is committed beyond its capacity on a single day.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourceConflict {
    /// Resource that is over-allocated.
    pub resource_id: ResourceId,
    /// Day the over-allocation happens on.
    pub date: Date,
    /// Units the resource is committed to on that day, in basis points
    /// (`10_000` is one whole unit).
    pub required: u32,
    /// Units the resource can supply on that day, in basis points.
    pub capacity: u32,
    /// Activities competing for the resource on that day.
    pub activities: Vec<ActivityId>,
}

/// Leveled dates for one activity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeveledActivity {
    /// Activity identifier.
    pub id: ActivityId,
    /// Start date before leveling.
    pub original_start: Date,
    /// Finish date before leveling.
    pub original_finish: Date,
    /// Start date after leveling.
    pub start: Date,
    /// Finish date after leveling.
    pub finish: Date,
    /// Working days the activity was delayed by.
    pub delay: i64,
}

/// Outcome of a resource leveling pass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LevelingResult {
    /// Leveled dates for every activity of the project.
    pub activities: Vec<LeveledActivity>,
    /// Resources that are still over-allocated after leveling.
    ///
    /// The list is empty when the schedule could be leveled completely.
    pub conflicts: Vec<ResourceConflict>,
}

/// Units committed per resource and day, together with the activities that
/// commit them.
type ResourceUsage = BTreeMap<(Date, ResourceId), (u32, Vec<ActivityId>)>;

/// Find every day on which a resource is committed beyond its capacity.
///
/// Each activity that has scheduled dates and at least one assigned resource
/// consumes that assignment's units (see [`Activity::units_for`]) on every
/// working day between its scheduled start and scheduled finish (inclusive).
/// A resource is over-allocated on a day when the units it is committed to
/// exceed its capacity. Units are compared in basis points, so the resource's
/// whole-unit capacity is scaled by [`FULL_UNITS`].
pub fn resource_conflicts(project: &Project, schedule: &Schedule) -> Vec<ResourceConflict> {
    let mut usage: ResourceUsage = BTreeMap::new();

    for result in &schedule.activities {
        let Some(activity) = project.activity(result.id) else {
            continue;
        };
        if activity.resources.is_empty() {
            continue;
        }

        let calendar = match activity.calendar {
            None => &project.calendar,
            Some(id) => project.calendars.calendar(id).unwrap_or(&project.calendar),
        };

        let resources = distinct_resources(&activity.resources);
        let mut day = result.scheduled_start;
        while day <= result.scheduled_finish {
            if calendar.is_working_day(day) {
                for &resource_id in &resources {
                    let units = activity.units_for(resource_id);
                    let entry = usage.entry((day, resource_id)).or_insert((0, Vec::new()));
                    entry.0 = entry.0.saturating_add(units);
                    if !entry.1.contains(&result.id) {
                        entry.1.push(result.id);
                    }
                }
            }
            let Some(next) = day.checked_add(Duration::days(1)) else {
                // Date overflow would panic the process; stop the loop and
                // skip the remainder of the range for this activity.
                break;
            };
            day = next;
        }
    }

    usage
        .into_iter()
        .filter_map(|((date, resource_id), (required, activities))| {
            let capacity = project
                .resource(resource_id)
                .map(|resource| resource.capacity.saturating_mul(FULL_UNITS))
                .unwrap_or(FULL_UNITS);
            if required <= capacity {
                return None;
            }
            Some(ResourceConflict {
                resource_id,
                date,
                required,
                capacity,
                activities,
            })
        })
        .collect()
}

/// Level the schedule so that no resource is used beyond its capacity.
///
/// Leveling is a greedy process. The earliest over-allocated day is resolved
/// by moving the activity that starts last on that day to the next working
/// day; the project is then re-scheduled so that every dependency stays
/// intact. The pass repeats until no conflict is left or the iteration budget
/// runs out.
///
/// The result reports the leveled dates and every conflict that could not be
/// resolved. An empty conflict list means the schedule was leveled
/// completely.
///
/// # Errors
///
/// Returns [`SchedError`] when the project can no longer be scheduled, for
/// example because a deadline constraint no longer holds once an activity is
/// delayed.
pub fn level_resources(
    project: &Project,
    schedule: &Schedule,
) -> Result<LevelingResult, SchedError> {
    let mut minimum_starts: HashMap<ActivityId, Date> = HashMap::new();
    let mut current = schedule.clone();
    let mut conflicts = resource_conflicts(project, &current);
    let budget = 64usize.saturating_add(project.activities.len().saturating_mul(32));

    for _ in 0..budget {
        let Some(conflict) = conflicts.first() else {
            break;
        };
        let Some(victim) = latest_starting_activity(conflict, &current) else {
            break;
        };
        let Some(activity) = project.activity(victim) else {
            break;
        };
        let calendar = match activity.calendar {
            None => &project.calendar,
            Some(id) => project.calendars.calendar(id).unwrap_or(&project.calendar),
        };
        let next = calendar.next_working_day_after(conflict.date)?;
        minimum_starts.insert(victim, next);
        match schedule_with_minimum_starts(project, &minimum_starts) {
            Ok(updated) => current = updated,
            // The project cannot be scheduled any more; report what is known.
            Err(_) => break,
        }
        conflicts = resource_conflicts(project, &current);
    }

    let mut activities = Vec::with_capacity(current.activities.len());
    for result in &current.activities {
        let (original_start, original_finish) = match schedule.activity(result.id) {
            Some(previous) => (previous.scheduled_start, previous.scheduled_finish),
            None => (result.scheduled_start, result.scheduled_finish),
        };
        let delay = match project.activity(result.id) {
            Some(activity) => {
                let calendar = match activity.calendar {
                    None => &project.calendar,
                    Some(id) => project.calendars.calendar(id).unwrap_or(&project.calendar),
                };
                calendar
                    .working_days_between(original_start, result.scheduled_start)
                    .max(0)
            }
            None => 0,
        };
        activities.push(LeveledActivity {
            id: result.id,
            original_start,
            original_finish,
            start: result.scheduled_start,
            finish: result.scheduled_finish,
            delay,
        });
    }

    Ok(LevelingResult {
        activities,
        conflicts,
    })
}

/// Pick the activity that starts last among those competing for a resource on
/// a conflicting day.
///
/// Moving the latest starter keeps the work that is already under way in
/// place, which is the usual heuristic for resource leveling. Activities that
/// start at the same time are broken by identifier, so the activity that comes
/// last in the project order is the one that moves.
fn latest_starting_activity(
    conflict: &ResourceConflict,
    schedule: &Schedule,
) -> Option<ActivityId> {
    conflict
        .activities
        .iter()
        .max_by_key(|id| {
            let start = schedule
                .activity(**id)
                .map(|result| result.scheduled_start)
                .unwrap_or(conflict.date);
            (start, **id)
        })
        .copied()
}

/// Capture a baseline snapshot of a computed schedule.
///
/// The baseline records, for every scheduled activity, the duration and the
/// planned start and finish. Activities that are not part of the schedule are
/// skipped, so a baseline always describes work that the engine could place
/// on the calendar.
pub fn capture_baseline(
    project: &Project,
    schedule: &Schedule,
    id: BaselineId,
    name: impl Into<String>,
    created_at: Date,
) -> Baseline {
    let snapshots = schedule
        .activities
        .iter()
        .map(|result| ActivityBaselineSnapshot {
            activity_id: result.id,
            baseline_duration: project
                .activity(result.id)
                .map(|activity| activity.original_duration)
                .unwrap_or_default(),
            baseline_start: Some(result.scheduled_start),
            baseline_finish: Some(result.scheduled_finish),
        })
        .collect();
    Baseline::from_snapshots(id, name, created_at, snapshots)
}

/// Capture a lookahead window as a named, read-only snapshot.
///
/// Records the lookahead entries for `window_start`..`window_start + window_weeks`
/// so that a later window can be compared against it to detect plan drift.
pub fn capture_lookahead_snapshot(
    project: &Project,
    schedule: &Schedule,
    id: LookaheadSnapshotId,
    name: impl Into<String>,
    created_at: Date,
    window_start: Date,
    window_weeks: u32,
) -> LookaheadSnapshot {
    let entries = crate::lookahead::lookahead(project, schedule, window_start, window_weeks)
        .into_iter()
        .map(|entry| LookaheadSnapshotEntry {
            activity_id: entry.id,
            name: entry.name,
            scheduled_start: entry.scheduled_start,
            scheduled_finish: entry.scheduled_finish,
            owner: entry.owner.clone(),
            promised: entry.promised,
            percent_complete: entry.percent_complete,
        })
        .collect();
    LookaheadSnapshot::from_entries(id, name, created_at, window_start, window_weeks, entries)
}

/// Compute earned value metrics for the whole project against a baseline.
///
/// `status_date` is the "data date": the day progress is measured as of.
/// Planned value comes from the baseline schedule, so the baseline must have
/// been captured before the work it describes. Without a baseline the planned
/// value is zero and the schedule performance index is undefined.
pub fn evm_metrics(
    project: &Project,
    baseline: Option<&Baseline>,
    status_date: Date,
) -> EvmMetrics {
    let mut total_bac = 0i128;
    let mut total_pv = 0i128;
    let mut total_ev = 0i128;
    let mut total_ac = 0i128;

    for activity in &project.activities {
        let snapshot = baseline.and_then(|candidate| {
            candidate
                .snapshots
                .iter()
                .find(|snapshot| snapshot.activity_id == activity.id)
        });
        let planned_fraction = match snapshot {
            Some(snapshot) => {
                let calendar = project
                    .resolve_calendar(activity.calendar)
                    .unwrap_or(&project.calendar);
                planned_percent(snapshot, status_date, calendar)
            }
            None => 0,
        };
        let metrics = EvmMetrics::for_activity(activity, planned_fraction);
        total_bac += i128::from(metrics.budget_at_completion);
        total_pv += i128::from(metrics.planned_value);
        total_ev += i128::from(metrics.earned_value);
        total_ac += i128::from(metrics.actual_cost);
    }

    let cv = total_ev - total_ac;
    let sv = total_ev - total_pv;
    let cpi = if total_ac != 0 {
        Some(total_ev as f64 / total_ac as f64)
    } else {
        None
    };
    let spi = if total_pv != 0 {
        Some(total_ev as f64 / total_pv as f64)
    } else {
        None
    };
    // EAC = BAC / CPI when CPI is defined; otherwise fallback to BAC
    let eac_value = if let Some(cpi) = cpi {
        total_bac as f64 / cpi
    } else {
        total_bac as f64
    };
    // TCPI = (BAC - EV) / (BAC - AC) with zero-denominator convention
    // None when BAC == AC (cannot compute required performance index).
    let tcpi = if total_bac != total_ac {
        Some((total_bac as f64 - total_ev as f64) / (total_bac as f64 - total_ac as f64))
    } else {
        None
    };
    // VAC = BAC - EAC, saturated like the other cost fields (EAC is f64;
    // the public cost fields are i64, so the difference is rounded and
    // clamped into range).
    let vac = saturate_i64(total_bac - (eac_value.round() as i128));

    EvmMetrics {
        budget_at_completion: saturate_i64(total_bac),
        planned_value: saturate_i64(total_pv),
        earned_value: saturate_i64(total_ev),
        actual_cost: saturate_i64(total_ac),
        cost_variance: saturate_i64(cv),
        schedule_variance: saturate_i64(sv),
        cost_performance_index: cpi,
        schedule_performance_index: spi,
        estimate_at_completion: Some(eac_value),
        to_complete_performance_index: tcpi,
        variance_at_completion: vac,
    }
}

/// Share of an activity's baseline that is scheduled as complete at the status
/// date, expressed in basis points (0 to 10000).
///
/// Work is counted in whole working days of the activity's calendar, starting
/// at the baseline start. A zero-length activity (a milestone) counts as fully
/// planned once the status date reaches its baseline start.
fn planned_percent(
    snapshot: &ActivityBaselineSnapshot,
    status_date: Date,
    calendar: &Calendar,
) -> i64 {
    let Some(start) = snapshot.baseline_start else {
        return 0;
    };
    if snapshot.baseline_duration == 0 {
        return if status_date >= start { 10_000 } else { 0 };
    }
    let duration = i64::from(snapshot.baseline_duration);
    let elapsed = match status_date.next_day() {
        Some(next) => calendar.working_days_between(start, next),
        None => calendar.working_days_between(start, status_date),
    };
    let elapsed = elapsed.clamp(0, duration);
    elapsed * 10_000 / duration
}

/// Schedule a project with the Critical Path Method.
///
/// # Errors
///
/// Returns [`SchedError`] for duplicate identifiers, relationships that refer
/// to missing activities, cycles in the relationship graph, arithmetic
/// overflow, or an unusable calendar.
pub fn schedule(project: &Project) -> Result<Schedule, SchedError> {
    schedule_with_minimum_starts(project, &HashMap::new())
}

/// Compare recorded production against the current schedule.
///
/// For every production entry a planned percent is derived from the scheduled
/// start and duration of the activity. The function returns one row per entry
/// with the variance (actual − planned) in basis points, so a positive value
/// means the activity is ahead of plan.
pub struct ProductionPlanVsActual {
    pub activity_id: ActivityId,
    pub date: time::Date,
    pub planned_percent: i64,
    pub actual_percent: i64,
    pub variance_bp: i64,
}

pub fn production_plan_vs_actual(
    project: &Project,
    schedule: &Schedule,
) -> Vec<ProductionPlanVsActual> {
    let mut rows = Vec::new();
    for entry in &project.production_entries {
        let Some(activity) = project.activity(entry.activity_id) else {
            continue;
        };
        let Some(scheduled) = schedule.activity(entry.activity_id) else {
            continue;
        };
        let calendar = project
            .resolve_calendar(activity.calendar)
            .expect("calendar");
        let planned = if activity.original_duration == 0 {
            if entry.date >= scheduled.scheduled_start {
                10_000
            } else {
                0
            }
        } else {
            let elapsed = calendar
                .working_days_between(scheduled.scheduled_start, entry.date)
                .clamp(0, i64::from(activity.original_duration));
            elapsed * 10_000 / i64::from(activity.original_duration)
        };
        rows.push(ProductionPlanVsActual {
            activity_id: entry.activity_id,
            date: entry.date,
            planned_percent: planned,
            actual_percent: entry.percent_complete,
            variance_bp: entry.percent_complete - planned,
        });
    }
    rows
}

/// Schedule a project while forcing activities to start no earlier than a
/// given date.
///
/// The minimum starts behave like a "start no earlier than" constraint that is
/// never violated: they raise the forward pass and the backward pass is kept
/// consistent with them. Resource leveling uses this to apply leveled dates,
/// and the programme audit's critical-path test uses it to nudge one activity
/// and measure how the finish responds.
pub fn schedule_with_minimum_starts(
    project: &Project,
    minimum_starts: &HashMap<ActivityId, Date>,
) -> Result<Schedule, SchedError> {
    let calendar = &project.calendar;
    let origin = calendar.next_working_day_on_or_after(project.start_date)?;
    let count = project.activities.len();

    let index = index_activities(project)?;

    // Resolve each activity's calendar once. Activities without a named
    // calendar inherit the project default.
    let activity_calendars: Vec<&Calendar> = project
        .activities
        .iter()
        .map(|activity| match activity.calendar {
            None => Ok(&project.calendar),
            Some(id) => project
                .calendars
                .calendar(id)
                .map_err(|_| SchedError::UnknownCalendar {
                    activity: activity.id,
                    calendar: id,
                }),
        })
        .collect::<Result<_, SchedError>>()?;

    for activity in &project.activities {
        if let Some(wbs) = activity.wbs {
            if project.wbs.node(wbs).is_none() {
                return Err(SchedError::UnknownWbs {
                    activity: activity.id,
                    wbs,
                });
            }
        }
    }

    let mut successors: Vec<Vec<usize>> = vec![Vec::new(); count];
    let mut incoming: Vec<Vec<usize>> = vec![Vec::new(); count];
    let mut outgoing: Vec<Vec<usize>> = vec![Vec::new(); count];
    let mut indegree = vec![0usize; count];
    let mut relationship_predecessor = vec![0usize; project.relationships.len()];
    let mut relationship_successor = vec![0usize; project.relationships.len()];
    let mut seen_relationships = HashSet::with_capacity(project.relationships.len());

    for (relationship_index, relationship) in project.relationships.iter().enumerate() {
        if !seen_relationships.insert(relationship.id) {
            return Err(SchedError::DuplicateRelationship(relationship.id));
        }

        let predecessor =
            *index
                .get(&relationship.predecessor)
                .ok_or(SchedError::UnknownActivity {
                    relationship: relationship.id,
                    activity: relationship.predecessor,
                })?;
        let successor = *index
            .get(&relationship.successor)
            .ok_or(SchedError::UnknownActivity {
                relationship: relationship.id,
                activity: relationship.successor,
            })?;

        relationship_predecessor[relationship_index] = predecessor;
        relationship_successor[relationship_index] = successor;
        successors[predecessor].push(successor);
        incoming[successor].push(relationship_index);
        outgoing[predecessor].push(relationship_index);
        indegree[successor] = indegree[successor].saturating_add(1);
    }

    let order = topological_order(count, &successors, &indegree);
    if order.len() != count {
        let mut remaining = vec![true; count];
        for &processed in &order {
            remaining[processed] = false;
        }
        let cycle = find_cycle(count, &successors, &remaining);
        let path = cycle
            .into_iter()
            .map(|activity_index| project.activities[activity_index].id)
            .collect();
        return Err(SchedError::Cycle { path });
    }

    // Forward pass: earliest start and finish.
    let mut early_start = vec![origin; count];
    let mut early_finish = vec![origin; count];
    for &activity_index in &order {
        let activity = &project.activities[activity_index];
        let duration = activity.original_duration;
        let constraint = activity.constraint;
        // The successor's calendar governs when it may start and finish.
        let calendar = activity_calendars[activity_index];
        let mut start = calendar.next_working_day_on_or_after(project.start_date)?;

        for &relationship_index in &incoming[activity_index] {
            let relationship = &project.relationships[relationship_index];
            let predecessor = relationship_predecessor[relationship_index];
            let candidate = match relationship.link_type {
                LinkType::Fs => advance(
                    calendar,
                    early_finish[predecessor],
                    lag_plus_one(relationship.lag)?,
                )?,
                LinkType::Ss => advance(calendar, early_start[predecessor], relationship.lag)?,
                LinkType::Ff => {
                    let finish = advance(calendar, early_finish[predecessor], relationship.lag)?;
                    start_from_finish(calendar, finish, duration)?
                }
                LinkType::Sf => {
                    let finish = advance(calendar, early_start[predecessor], relationship.lag)?;
                    start_from_finish(calendar, finish, duration)?
                }
            };

            start = start.max(candidate);
        }

        match constraint {
            Constraint::StartNoEarlierThan(date) => {
                start = start.max(calendar.next_working_day_on_or_after(date)?);
            }
            Constraint::FinishNoEarlierThan(date) => {
                let earliest_finish = calendar.next_working_day_on_or_after(date)?;
                start = start.max(start_from_finish(calendar, earliest_finish, duration)?);
            }
            _ => {}
        }

        // Resource leveling may push an activity later than the network
        // allows; the minimum start wins over every other lower bound.
        if let Some(&minimum) = minimum_starts.get(&activity.id) {
            start = start.max(calendar.next_working_day_on_or_after(minimum)?);
        }

        // Mandatory constraints pin the activity to an exact date and override
        // network logic and resource leveling. They keep the D10 rounding rule:
        // a start-typed bound rounds forward to the next working day and a
        // finish-typed bound rounds backward to the previous working day. The
        // backward pass below applies the same rule, so both passes pin the
        // very same working day and the activity carries zero total float even
        // when the constraint date is a non-working day.
        match constraint {
            // Start type: round forward.
            Constraint::MustStartOn(date) => {
                start = calendar.next_working_day_on_or_after(date)?;
            }
            // Finish type: round backward, exactly as the backward pass does.
            Constraint::MustFinishOn(date) => {
                let mandated_finish = calendar.prev_working_day_on_or_before(date)?;
                start = start_from_finish(calendar, mandated_finish, duration)?;
            }
            _ => {}
        }

        let start = calendar.next_working_day_on_or_after(start)?;
        let finish = finish_from_start(calendar, start, duration)?;

        // Upper bounds are hard: if the earliest feasible dates already miss
        // one, no schedule can satisfy the constraint.
        match constraint {
            Constraint::StartNoLaterThan(date) => {
                let latest_start = calendar.prev_working_day_on_or_before(date)?;
                if start > latest_start {
                    return Err(SchedError::ConstraintViolated {
                        activity: activity.id,
                        constraint,
                    });
                }
            }
            Constraint::FinishNoLaterThan(date) => {
                let latest_finish = calendar.prev_working_day_on_or_before(date)?;
                if finish > latest_finish {
                    return Err(SchedError::ConstraintViolated {
                        activity: activity.id,
                        constraint,
                    });
                }
            }
            _ => {}
        }

        early_start[activity_index] = start;
        early_finish[activity_index] = finish;
    }

    let project_finish = early_finish.iter().copied().max().unwrap_or(origin);

    // Backward pass: latest finish and start.
    let mut late_finish = vec![project_finish; count];
    let mut late_start = vec![project_finish; count];
    for &activity_index in order.iter().rev() {
        let activity = &project.activities[activity_index];
        let duration = activity.original_duration;
        let constraint = activity.constraint;
        // The predecessor's calendar governs how late it may finish.
        let calendar = activity_calendars[activity_index];
        let mut finish = project_finish;

        for &relationship_index in &outgoing[activity_index] {
            let relationship = &project.relationships[relationship_index];
            let successor = relationship_successor[relationship_index];
            let candidate = match relationship.link_type {
                LinkType::Fs => retreat(
                    calendar,
                    late_start[successor],
                    lag_plus_one(relationship.lag)?,
                )?,
                LinkType::Ss => {
                    let start = retreat(calendar, late_start[successor], relationship.lag)?;
                    finish_from_start(calendar, start, duration)?
                }
                LinkType::Ff => retreat(calendar, late_finish[successor], relationship.lag)?,
                LinkType::Sf => {
                    let start = retreat(calendar, late_finish[successor], relationship.lag)?;
                    finish_from_start(calendar, start, duration)?
                }
            };

            finish = finish.min(candidate);
        }

        // Every activity must finish on a working day of its own calendar.
        // `project_finish` is taken from whichever calendar produced it and may
        // not be a working day here, so normalise (working-day inputs are left
        // untouched by `prev_working_day_on_or_before`).
        finish = calendar.prev_working_day_on_or_before(finish)?;

        match constraint {
            Constraint::StartNoLaterThan(date) => {
                let latest_start = calendar.prev_working_day_on_or_before(date)?;
                finish = finish.min(finish_from_start(calendar, latest_start, duration)?);
            }
            Constraint::FinishNoLaterThan(date) => {
                finish = finish.min(calendar.prev_working_day_on_or_before(date)?);
            }
            _ => {}
        }

        match constraint {
            Constraint::StartNoEarlierThan(date) => {
                let earliest_start = calendar.next_working_day_on_or_after(date)?;
                finish = finish.max(finish_from_start(calendar, earliest_start, duration)?);
            }
            Constraint::FinishNoEarlierThan(date) => {
                finish = finish.max(calendar.next_working_day_on_or_after(date)?);
            }
            _ => {}
        }

        // Keep the late dates consistent with a leveled minimum start.
        if let Some(&minimum) = minimum_starts.get(&activity.id) {
            let earliest_start = calendar.next_working_day_on_or_after(minimum)?;
            finish = finish.max(finish_from_start(calendar, earliest_start, duration)?);
        }

        // Mandatory constraints pin the late dates to the same exact date the
        // forward pass pinned, so the activity carries zero total float. The
        // D10 rounding is repeated here on purpose: a must-start-on is
        // start-typed and rounds forward, a must-finish-on is finish-typed and
        // rounds backward.
        match constraint {
            Constraint::MustStartOn(date) => {
                let mandated = calendar.next_working_day_on_or_after(date)?;
                finish = finish_from_start(calendar, mandated, duration)?;
            }
            Constraint::MustFinishOn(date) => {
                finish = calendar.prev_working_day_on_or_before(date)?;
            }
            _ => {}
        }

        late_finish[activity_index] = finish;
        late_start[activity_index] = start_from_finish(calendar, finish, duration)?;
    }

    // Scheduled dates. ASAP activities report their early dates. ALAP
    // activities are moved to their late dates, pulled back only when a
    // successor's scheduled date (which is fixed by then, because this walks
    // in reverse topological order) would otherwise be violated.
    let mut scheduled_start = early_start.clone();
    let mut scheduled_finish = early_finish.clone();
    for &activity_index in order.iter().rev() {
        let activity = &project.activities[activity_index];
        if activity.constraint != Constraint::AsLateAsPossible {
            continue;
        }
        let duration = activity.original_duration;
        let calendar = activity_calendars[activity_index];
        let mut finish = late_finish[activity_index];

        for &relationship_index in &outgoing[activity_index] {
            let relationship = &project.relationships[relationship_index];
            let successor = relationship_successor[relationship_index];
            let candidate = match relationship.link_type {
                LinkType::Fs => retreat(
                    calendar,
                    scheduled_start[successor],
                    lag_plus_one(relationship.lag)?,
                )?,
                LinkType::Ss => {
                    let start = retreat(calendar, scheduled_start[successor], relationship.lag)?;
                    finish_from_start(calendar, start, duration)?
                }
                LinkType::Ff => retreat(calendar, scheduled_finish[successor], relationship.lag)?,
                LinkType::Sf => {
                    let start = retreat(calendar, scheduled_finish[successor], relationship.lag)?;
                    finish_from_start(calendar, start, duration)?
                }
            };

            finish = finish.min(candidate);
        }

        let finish = finish.max(early_finish[activity_index]);
        scheduled_finish[activity_index] = finish;
        scheduled_start[activity_index] = start_from_finish(calendar, finish, duration)?;
    }

    // Float values and the critical set.
    let mut activities = Vec::with_capacity(count);
    for (activity_index, activity) in project.activities.iter().enumerate() {
        let calendar = activity_calendars[activity_index];
        let total_float =
            calendar.working_days_between(early_start[activity_index], late_start[activity_index]);
        let mut free_float = total_float;

        if !outgoing[activity_index].is_empty() {
            let mut minimum = i64::MAX;
            for &relationship_index in &outgoing[activity_index] {
                let relationship = &project.relationships[relationship_index];
                let successor = relationship_successor[relationship_index];
                let slack = match relationship.link_type {
                    LinkType::Fs => calendar
                        .working_days_between(early_finish[activity_index], early_start[successor])
                        .checked_sub(1)
                        .and_then(|value| value.checked_sub(relationship.lag)),
                    LinkType::Ss => calendar
                        .working_days_between(early_start[activity_index], early_start[successor])
                        .checked_sub(relationship.lag),
                    LinkType::Ff => calendar
                        .working_days_between(early_finish[activity_index], early_finish[successor])
                        .checked_sub(relationship.lag),
                    LinkType::Sf => calendar
                        .working_days_between(early_start[activity_index], early_finish[successor])
                        .checked_sub(relationship.lag),
                }
                .ok_or(SchedError::ArithmeticOverflow)?;
                minimum = minimum.min(slack);
            }
            free_float = minimum.max(0);
        }

        activities.push(ActivitySchedule {
            id: activity.id,
            early_start: early_start[activity_index],
            early_finish: early_finish[activity_index],
            late_start: late_start[activity_index],
            late_finish: late_finish[activity_index],
            scheduled_start: scheduled_start[activity_index],
            scheduled_finish: scheduled_finish[activity_index],
            total_float,
            free_float,
            critical: total_float <= 0,
        });
    }

    let mut critical_indices: Vec<usize> = activities
        .iter()
        .enumerate()
        .filter_map(|(activity_index, activity)| activity.critical.then_some(activity_index))
        .collect();
    critical_indices.sort_unstable_by_key(|&activity_index| {
        (
            early_start[activity_index],
            project.activities[activity_index].id,
        )
    });
    let critical_path = critical_indices
        .into_iter()
        .map(|activity_index| project.activities[activity_index].id)
        .collect();

    Ok(Schedule {
        project_start: early_start.iter().copied().min().unwrap_or(origin),
        project_finish,
        activities,
        critical_path,
    })
}

/// Progress state of an activity as the rescheduling mode reads it.
///
/// The state is derived from the recorded facts (`percent_complete`,
/// `actual_start`, `actual_finish`) on every call; it is never stored on the
/// model, so editing a fact cannot leave a stale classification behind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProgressState {
    /// No work recorded: the activity is scheduled from logic.
    NotStarted,
    /// Work has started but is not finished: the outstanding work is
    /// rescheduled from the data date.
    InProgress,
    /// Work is finished: the activity is pinned to its recorded dates.
    Complete,
}

/// Recorded progress for one activity, as the rescheduling mode reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivityProgress {
    /// Progress state derived from the recorded facts.
    pub state: ProgressState,
    /// Start the activity is pinned to once work has started.
    pub actual_start: Option<Date>,
    /// Finish the activity is pinned to once work is finished.
    pub actual_finish: Option<Date>,
    /// Working days of work still outstanding (the full duration when not
    /// started, zero when complete).
    pub remaining_duration: u32,
}

/// Classify an activity's recorded progress and compute its remaining work.
///
/// An activity is **complete** when an actual finish is recorded or percent
/// complete is 100%. It is **in progress** when an actual start or any non-zero
/// percent complete is recorded. It is **not started** otherwise. The remaining
/// duration is the recorded duration scaled by the outstanding share of work,
/// rounded **up**, so a partially complete activity never loses a whole day of
/// outstanding work to rounding, and never drops to zero while unfinished.
pub fn activity_progress(activity: &Activity) -> ActivityProgress {
    let percent = activity
        .percent_complete
        .unwrap_or_default()
        .clamp(0, 10_000);
    let complete = activity.actual_finish.is_some() || percent >= 10_000;
    let state = if complete {
        ProgressState::Complete
    } else if activity.actual_start.is_some() || percent > 0 {
        ProgressState::InProgress
    } else {
        ProgressState::NotStarted
    };
    let remaining_duration = match state {
        ProgressState::Complete => 0,
        // Ceiling division: `duration * (10000 - percent) / 10000`, rounded up.
        ProgressState::InProgress => {
            // Outstanding share of the recorded work in basis points, rounded
            // up to whole working days so a partial day is never dropped. The
            // product fits `u64` (u32::MAX × 10 000); signed `div_ceil` is not
            // stable, so the count stays unsigned.
            let share = u64::try_from(10_000 - percent).unwrap_or(0);
            let outstanding = u64::from(activity.original_duration).saturating_mul(share);
            let rounded = outstanding.div_ceil(10_000);
            let remaining = if rounded == 0 && activity.original_duration > 0 {
                1
            } else {
                rounded
            };
            u32::try_from(remaining).unwrap_or(activity.original_duration)
        }
        ProgressState::NotStarted => activity.original_duration,
    };
    ActivityProgress {
        state,
        actual_start: activity.actual_start,
        actual_finish: activity.actual_finish,
        remaining_duration,
    }
}

/// Schedule a project from recorded progress as of a data date.
///
/// This is the **explicit** progress-driven rescheduling mode that
/// [`schedule`] deliberately is not (see `docs/decisions.md` D15). The plain
/// [`schedule`] is untouched, so the variance views and the earned-value panel
/// keep comparing plan against reality without becoming circular.
///
/// # Model
///
/// `data_date` is the status date: the point in time the outstanding work is
/// scheduled from. It is normalised forward to the next working day of the
/// project calendar.
///
/// - A **complete** activity is pinned to its recorded dates and drives its
///   successors from them. A missing actual start falls back to the actual
///   finish and vice versa, so a half-recorded fact still yields a valid day.
/// - An **in-progress** activity starts at its actual start; its outstanding
///   work (the recorded duration scaled by the unfinished share) is scheduled
///   from the later of the actual start and the data date.
/// - A **not-started** activity is scheduled by logic, never before the data
///   date.
/// - A **mandatory** pin (`MustStartOn` / `MustFinishOn`) on a not-started
///   activity is honoured exactly as the plain [`schedule`] honours it: both
///   passes apply the D10 rounding (a start-typed pin rounds forward to the
///   next working day, a finish-typed pin rounds backward to the previous
///   working day), so the activity is pinned to the same working day in both
///   passes and carries zero total float. An explicit pin overrides network
///   logic and the data-date floor. Work that has already started or finished
///   keeps its recorded dates — a pin cannot move a fact.
///
/// Relationships use the predecessor's *resolved* dates, so a successor of a
/// complete activity is driven from the actual finish — the retained-logic
/// convention. Complete activities report zero float; in-progress float is
/// measured on the outstanding work, and not-started float on the whole
/// activity.
///
/// Upper-bound (`…NoLaterThan`) constraints are enforced only for work that
/// has not started. Recorded facts are never silently overridden, so a missed
/// deadline on completed or in-progress work is left for the audit tool to
/// flag rather than surfacing as a scheduling error here.
///
/// # Errors
///
/// The same set as [`schedule`]: duplicate identifiers, relationships that
/// refer to missing activities, cycles, arithmetic overflow, an unusable
/// calendar, a named calendar or WBS node that does not exist, and an
/// unsatisfiable upper-bound constraint on not-started work.
pub fn schedule_with_progress(project: &Project, data_date: Date) -> Result<Schedule, SchedError> {
    let calendar = &project.calendar;
    let origin = calendar.next_working_day_on_or_after(project.start_date)?;
    // Outstanding work is never scheduled before the data date.
    let data_day = calendar.next_working_day_on_or_after(data_date)?;
    let count = project.activities.len();

    let index = index_activities(project)?;

    // Resolve each activity's calendar once. Activities without a named
    // calendar inherit the project default.
    let activity_calendars: Vec<&Calendar> = project
        .activities
        .iter()
        .map(|activity| match activity.calendar {
            None => Ok(&project.calendar),
            Some(id) => project
                .calendars
                .calendar(id)
                .map_err(|_| SchedError::UnknownCalendar {
                    activity: activity.id,
                    calendar: id,
                }),
        })
        .collect::<Result<_, SchedError>>()?;

    for activity in &project.activities {
        if let Some(wbs) = activity.wbs {
            if project.wbs.node(wbs).is_none() {
                return Err(SchedError::UnknownWbs {
                    activity: activity.id,
                    wbs,
                });
            }
        }
    }

    let mut successors: Vec<Vec<usize>> = vec![Vec::new(); count];
    let mut incoming: Vec<Vec<usize>> = vec![Vec::new(); count];
    let mut outgoing: Vec<Vec<usize>> = vec![Vec::new(); count];
    let mut indegree = vec![0usize; count];
    let mut relationship_predecessor = vec![0usize; project.relationships.len()];
    let mut relationship_successor = vec![0usize; project.relationships.len()];
    let mut seen_relationships = HashSet::with_capacity(project.relationships.len());

    for (relationship_index, relationship) in project.relationships.iter().enumerate() {
        if !seen_relationships.insert(relationship.id) {
            return Err(SchedError::DuplicateRelationship(relationship.id));
        }

        let predecessor =
            *index
                .get(&relationship.predecessor)
                .ok_or(SchedError::UnknownActivity {
                    relationship: relationship.id,
                    activity: relationship.predecessor,
                })?;
        let successor = *index
            .get(&relationship.successor)
            .ok_or(SchedError::UnknownActivity {
                relationship: relationship.id,
                activity: relationship.successor,
            })?;

        relationship_predecessor[relationship_index] = predecessor;
        relationship_successor[relationship_index] = successor;
        successors[predecessor].push(successor);
        incoming[successor].push(relationship_index);
        outgoing[predecessor].push(relationship_index);
        indegree[successor] = indegree[successor].saturating_add(1);
    }

    let order = topological_order(count, &successors, &indegree);
    if order.len() != count {
        let mut remaining = vec![true; count];
        for &processed in &order {
            remaining[processed] = false;
        }
        let cycle = find_cycle(count, &successors, &remaining);
        let path = cycle
            .into_iter()
            .map(|activity_index| project.activities[activity_index].id)
            .collect();
        return Err(SchedError::Cycle { path });
    }

    // Classify progress and remaining work once per activity.
    let progress: Vec<ActivityProgress> =
        project.activities.iter().map(activity_progress).collect();

    // Forward pass from recorded progress.
    let mut early_start = vec![origin; count];
    let mut early_finish = vec![origin; count];
    // Start of the outstanding work, used to measure in-progress float.
    let mut outstanding_start = vec![origin; count];
    // Duration the backward pass uses for the work still outstanding.
    let mut remaining_duration = vec![0u32; count];

    for &activity_index in &order {
        let activity = &project.activities[activity_index];
        let calendar = activity_calendars[activity_index];
        let progress = &progress[activity_index];
        let duration = activity.original_duration;
        let constraint = activity.constraint;

        match progress.state {
            ProgressState::Complete => {
                // Pin to the recorded dates: the facts are the schedule.
                let start_hint = progress
                    .actual_start
                    .or(progress.actual_finish)
                    .unwrap_or(data_day);
                let finish_hint = progress
                    .actual_finish
                    .or(progress.actual_start)
                    .unwrap_or(data_day);
                let start = calendar.next_working_day_on_or_after(start_hint)?;
                let finish = calendar
                    .prev_working_day_on_or_before(finish_hint)?
                    .max(start);
                early_start[activity_index] = start;
                early_finish[activity_index] = finish;
                outstanding_start[activity_index] = start;
                remaining_duration[activity_index] = 0;
            }
            ProgressState::InProgress => {
                // The activity started in the past; the outstanding work begins
                // at the data date, or later when a start is recorded ahead of
                // the status date.
                let start_hint = progress.actual_start.unwrap_or(data_day);
                let start = calendar.next_working_day_on_or_after(start_hint)?;
                let resume = if start > data_day { start } else { data_day };
                let finish = finish_from_start(calendar, resume, progress.remaining_duration)?;
                early_start[activity_index] = start;
                early_finish[activity_index] = finish.max(start);
                outstanding_start[activity_index] = resume;
                remaining_duration[activity_index] = progress.remaining_duration;
            }
            ProgressState::NotStarted => {
                // Never earlier than the data date.
                let mut start = data_day;

                for &relationship_index in &incoming[activity_index] {
                    let relationship = &project.relationships[relationship_index];
                    let predecessor = relationship_predecessor[relationship_index];
                    let candidate = match relationship.link_type {
                        LinkType::Fs => advance(
                            calendar,
                            early_finish[predecessor],
                            lag_plus_one(relationship.lag)?,
                        )?,
                        LinkType::Ss => {
                            advance(calendar, early_start[predecessor], relationship.lag)?
                        }
                        LinkType::Ff => {
                            let finish =
                                advance(calendar, early_finish[predecessor], relationship.lag)?;
                            start_from_finish(calendar, finish, duration)?
                        }
                        LinkType::Sf => {
                            let finish =
                                advance(calendar, early_start[predecessor], relationship.lag)?;
                            start_from_finish(calendar, finish, duration)?
                        }
                    };

                    start = start.max(candidate);
                }

                match constraint {
                    Constraint::StartNoEarlierThan(date) => {
                        start = start.max(calendar.next_working_day_on_or_after(date)?);
                    }
                    Constraint::FinishNoEarlierThan(date) => {
                        let earliest_finish = calendar.next_working_day_on_or_after(date)?;
                        start = start.max(start_from_finish(calendar, earliest_finish, duration)?);
                    }
                    _ => {}
                }

                // Mandatory constraints pin not-started work to an exact date
                // and override both network logic and the data-date floor, as
                // they override network logic in the plain schedule. The D10
                // rounding rule is the same one the plain schedule uses: a
                // start-typed bound rounds forward to the next working day and
                // a finish-typed bound rounds backward to the previous working
                // day. The backward pass below repeats that rule, so both
                // passes pin the identical working day and the activity
                // carries zero total float even when the constraint date is a
                // non-working day. Work that has already started or finished
                // never reaches this arm: a pin cannot move a recorded fact.
                match constraint {
                    // Start type: round forward.
                    Constraint::MustStartOn(date) => {
                        start = calendar.next_working_day_on_or_after(date)?;
                    }
                    // Finish type: round backward, exactly as the backward pass does.
                    Constraint::MustFinishOn(date) => {
                        let mandated_finish = calendar.prev_working_day_on_or_before(date)?;
                        start = start_from_finish(calendar, mandated_finish, duration)?;
                    }
                    _ => {}
                }

                let start = calendar.next_working_day_on_or_after(start)?;
                let finish = finish_from_start(calendar, start, duration)?;

                // Upper bounds are hard for work that has not started: if the
                // earliest feasible dates already miss one, no schedule can
                // satisfy the constraint.
                match constraint {
                    Constraint::StartNoLaterThan(date) => {
                        let latest_start = calendar.prev_working_day_on_or_before(date)?;
                        if start > latest_start {
                            return Err(SchedError::ConstraintViolated {
                                activity: activity.id,
                                constraint,
                            });
                        }
                    }
                    Constraint::FinishNoLaterThan(date) => {
                        let latest_finish = calendar.prev_working_day_on_or_before(date)?;
                        if finish > latest_finish {
                            return Err(SchedError::ConstraintViolated {
                                activity: activity.id,
                                constraint,
                            });
                        }
                    }
                    _ => {}
                }

                early_start[activity_index] = start;
                early_finish[activity_index] = finish;
                outstanding_start[activity_index] = start;
                remaining_duration[activity_index] = duration;
            }
        }
    }

    let project_finish = early_finish.iter().copied().max().unwrap_or(origin);

    // Backward pass. Complete activities are facts and are pinned to zero
    // float. The outstanding duration anchors the late dates so float measures
    // slack in the work still to do.
    let mut late_finish = vec![project_finish; count];
    let mut late_start = vec![project_finish; count];
    for &activity_index in order.iter().rev() {
        let activity = &project.activities[activity_index];
        let calendar = activity_calendars[activity_index];
        let constraint = activity.constraint;

        if progress[activity_index].state == ProgressState::Complete {
            late_finish[activity_index] = early_finish[activity_index];
            late_start[activity_index] = early_start[activity_index];
            continue;
        }

        let duration = remaining_duration[activity_index];
        let mut finish = project_finish;

        for &relationship_index in &outgoing[activity_index] {
            let relationship = &project.relationships[relationship_index];
            let successor = relationship_successor[relationship_index];
            let candidate = match relationship.link_type {
                LinkType::Fs => retreat(
                    calendar,
                    late_start[successor],
                    lag_plus_one(relationship.lag)?,
                )?,
                LinkType::Ss => {
                    let start = retreat(calendar, late_start[successor], relationship.lag)?;
                    finish_from_start(calendar, start, duration)?
                }
                LinkType::Ff => retreat(calendar, late_finish[successor], relationship.lag)?,
                LinkType::Sf => {
                    let start = retreat(calendar, late_finish[successor], relationship.lag)?;
                    finish_from_start(calendar, start, duration)?
                }
            };

            finish = finish.min(candidate);
        }

        finish = calendar.prev_working_day_on_or_before(finish)?;

        match constraint {
            Constraint::StartNoLaterThan(date) => {
                let latest_start = calendar.prev_working_day_on_or_before(date)?;
                finish = finish.min(finish_from_start(calendar, latest_start, duration)?);
            }
            Constraint::FinishNoLaterThan(date) => {
                finish = finish.min(calendar.prev_working_day_on_or_before(date)?);
            }
            _ => {}
        }

        match constraint {
            Constraint::StartNoEarlierThan(date) => {
                let earliest_start = calendar.next_working_day_on_or_after(date)?;
                finish = finish.max(finish_from_start(calendar, earliest_start, duration)?);
            }
            Constraint::FinishNoEarlierThan(date) => {
                finish = finish.max(calendar.next_working_day_on_or_after(date)?);
            }
            _ => {}
        }

        // Mandatory constraints pin not-started work to the same exact date the
        // forward pass pinned, so it carries zero total float. The D10 rounding
        // is repeated here on purpose: a must-start-on is start-typed and
        // rounds forward, a must-finish-on is finish-typed and rounds backward.
        // In-progress work is excluded: its outstanding dates are anchored by
        // the recorded actual start and the data date, and a pin cannot move a
        // fact. Complete work has already been pinned to its actual dates
        // above.
        if progress[activity_index].state == ProgressState::NotStarted {
            match constraint {
                Constraint::MustStartOn(date) => {
                    let mandated = calendar.next_working_day_on_or_after(date)?;
                    finish = finish_from_start(calendar, mandated, duration)?;
                }
                Constraint::MustFinishOn(date) => {
                    finish = calendar.prev_working_day_on_or_before(date)?;
                }
                _ => {}
            }
        }

        late_finish[activity_index] = finish;
        late_start[activity_index] = start_from_finish(calendar, finish, duration)?;
    }

    // Scheduled dates. ASAP work reports its early dates. ALAP work that has
    // not started is moved to its late dates, pulled back only where a
    // successor's scheduled date would otherwise be violated. Work that has
    // already started or finished is a recorded fact and is never moved by an
    // ALAP preference.
    let mut scheduled_start = early_start.clone();
    let mut scheduled_finish = early_finish.clone();
    for &activity_index in order.iter().rev() {
        let activity = &project.activities[activity_index];
        if activity.constraint != Constraint::AsLateAsPossible
            || progress[activity_index].state != ProgressState::NotStarted
        {
            continue;
        }
        let duration = activity.original_duration;
        let calendar = activity_calendars[activity_index];
        let mut finish = late_finish[activity_index];

        for &relationship_index in &outgoing[activity_index] {
            let relationship = &project.relationships[relationship_index];
            let successor = relationship_successor[relationship_index];
            let candidate = match relationship.link_type {
                LinkType::Fs => retreat(
                    calendar,
                    scheduled_start[successor],
                    lag_plus_one(relationship.lag)?,
                )?,
                LinkType::Ss => {
                    let start = retreat(calendar, scheduled_start[successor], relationship.lag)?;
                    finish_from_start(calendar, start, duration)?
                }
                LinkType::Ff => retreat(calendar, scheduled_finish[successor], relationship.lag)?,
                LinkType::Sf => {
                    let start = retreat(calendar, scheduled_finish[successor], relationship.lag)?;
                    finish_from_start(calendar, start, duration)?
                }
            };

            finish = finish.min(candidate);
        }

        let finish = finish.max(early_finish[activity_index]);
        scheduled_finish[activity_index] = finish;
        scheduled_start[activity_index] = start_from_finish(calendar, finish, duration)?;
    }

    // Float values and the critical set.
    let mut activities = Vec::with_capacity(count);
    for (activity_index, activity) in project.activities.iter().enumerate() {
        let calendar = activity_calendars[activity_index];
        let total_float = if progress[activity_index].state == ProgressState::Complete {
            0
        } else {
            calendar.working_days_between(
                outstanding_start[activity_index],
                late_start[activity_index],
            )
        };
        let mut free_float = total_float;

        if !outgoing[activity_index].is_empty() {
            let mut minimum = i64::MAX;
            for &relationship_index in &outgoing[activity_index] {
                let relationship = &project.relationships[relationship_index];
                let successor = relationship_successor[relationship_index];
                let slack = match relationship.link_type {
                    LinkType::Fs => calendar
                        .working_days_between(early_finish[activity_index], early_start[successor])
                        .checked_sub(1)
                        .and_then(|value| value.checked_sub(relationship.lag)),
                    LinkType::Ss => calendar
                        .working_days_between(early_start[activity_index], early_start[successor])
                        .checked_sub(relationship.lag),
                    LinkType::Ff => calendar
                        .working_days_between(early_finish[activity_index], early_finish[successor])
                        .checked_sub(relationship.lag),
                    LinkType::Sf => calendar
                        .working_days_between(early_start[activity_index], early_finish[successor])
                        .checked_sub(relationship.lag),
                }
                .ok_or(SchedError::ArithmeticOverflow)?;
                minimum = minimum.min(slack);
            }
            free_float = minimum.max(0);
        }

        activities.push(ActivitySchedule {
            id: activity.id,
            early_start: early_start[activity_index],
            early_finish: early_finish[activity_index],
            late_start: late_start[activity_index],
            late_finish: late_finish[activity_index],
            scheduled_start: scheduled_start[activity_index],
            scheduled_finish: scheduled_finish[activity_index],
            total_float,
            free_float,
            critical: total_float <= 0,
        });
    }

    let mut critical_indices: Vec<usize> = activities
        .iter()
        .enumerate()
        .filter_map(|(activity_index, activity)| activity.critical.then_some(activity_index))
        .collect();
    critical_indices.sort_unstable_by_key(|&activity_index| {
        (
            early_start[activity_index],
            project.activities[activity_index].id,
        )
    });
    let critical_path = critical_indices
        .into_iter()
        .map(|activity_index| project.activities[activity_index].id)
        .collect();

    Ok(Schedule {
        project_start: early_start.iter().copied().min().unwrap_or(origin),
        project_finish,
        activities,
        critical_path,
    })
}

/// Build an identifier-to-index map, rejecting duplicates.
fn index_activities(project: &Project) -> Result<HashMap<ActivityId, usize>, SchedError> {
    let mut index = HashMap::with_capacity(project.activities.len());
    for (activity_index, activity) in project.activities.iter().enumerate() {
        if index.insert(activity.id, activity_index).is_some() {
            return Err(SchedError::DuplicateActivity(activity.id));
        }
    }
    Ok(index)
}

/// Kahn's algorithm. Returns a partial order when the graph is cyclic.
fn topological_order(count: usize, successors: &[Vec<usize>], indegree: &[usize]) -> Vec<usize> {
    let mut remaining = indegree.to_vec();
    let mut queue: VecDeque<usize> = (0..count)
        .filter(|activity_index| remaining[*activity_index] == 0)
        .collect();
    let mut order = Vec::with_capacity(count);

    while let Some(activity_index) = queue.pop_front() {
        order.push(activity_index);
        for &successor in &successors[activity_index] {
            if remaining[successor] > 0 {
                remaining[successor] -= 1;
            }
            if remaining[successor] == 0 {
                queue.push_back(successor);
            }
        }
    }

    order
}

/// Find one cycle among the unprocessed nodes. The returned path repeats the
/// first node at the end so it reads naturally (`A -> B -> A`).
fn find_cycle(count: usize, successors: &[Vec<usize>], remaining: &[bool]) -> Vec<usize> {
    let mut color = vec![0u8; count];

    for start in 0..count {
        if !remaining[start] || color[start] != 0 {
            continue;
        }

        let mut stack: Vec<(usize, usize)> = vec![(start, 0)];
        let mut path: Vec<usize> = vec![start];
        color[start] = 1;

        while let Some(&(activity_index, next_child)) = stack.last() {
            if next_child < successors[activity_index].len() {
                let child = successors[activity_index][next_child];
                if let Some(entry) = stack.last_mut() {
                    entry.1 += 1;
                }

                if !remaining[child] {
                    continue;
                }

                match color[child] {
                    0 => {
                        color[child] = 1;
                        stack.push((child, 0));
                        path.push(child);
                    }
                    1 => {
                        if let Some(position) = path.iter().position(|entry| *entry == child) {
                            let mut cycle = path[position..].to_vec();
                            cycle.push(child);
                            return cycle;
                        }
                        return vec![child, child];
                    }
                    _ => {}
                }
            } else {
                color[activity_index] = 2;
                stack.pop();
                path.pop();
            }
        }
    }

    Vec::new()
}

/// Finish date for an activity of `duration` working days starting on `start`.
fn finish_from_start(calendar: &Calendar, start: Date, duration: u32) -> Result<Date, SchedError> {
    if duration == 0 {
        Ok(start)
    } else {
        let offset = i64::from(duration) - 1;
        Ok(calendar.add_working_days(start, offset)?)
    }
}

/// Start date for an activity of `duration` working days finishing on `finish`.
fn start_from_finish(calendar: &Calendar, finish: Date, duration: u32) -> Result<Date, SchedError> {
    if duration == 0 {
        Ok(finish)
    } else {
        let offset = -(i64::from(duration) - 1);
        Ok(calendar.add_working_days(finish, offset)?)
    }
}

/// Move `days` working days forward from `date`.
///
/// Unlike [`Calendar::add_working_days`], a non-working `date` does not become
/// an anchor that is then shifted an extra step: zero moves to the next working
/// day on or after `date`, and positive distances are counted strictly after
/// `date`. CPM needs this exact meaning when linked activities use different
/// calendars (for example, a Friday finish followed by a six-day calendar
/// starting on Saturday).
fn advance(calendar: &Calendar, date: Date, days: i64) -> Result<Date, SchedError> {
    if days == 0 {
        Ok(calendar.next_working_day_on_or_after(date)?)
    } else if days > 0 {
        let first = calendar.next_working_day_after(date)?;
        Ok(calendar.add_working_days(first, days - 1)?)
    } else {
        let distance = days.checked_neg().ok_or(SchedError::ArithmeticOverflow)?;
        retreat(calendar, date, distance)
    }
}

/// Move `days` working days backward from `date`.
///
/// The mirror of [`advance`]: zero moves to the previous working day on or
/// before `date`, and positive distances are counted strictly before `date`.
fn retreat(calendar: &Calendar, date: Date, days: i64) -> Result<Date, SchedError> {
    if days == 0 {
        Ok(calendar.prev_working_day_on_or_before(date)?)
    } else if days > 0 {
        let first = calendar.prev_working_day_before(date)?;
        Ok(calendar.add_working_days(first, -(days - 1))?)
    } else {
        let distance = days.checked_neg().ok_or(SchedError::ArithmeticOverflow)?;
        advance(calendar, date, distance)
    }
}

/// `lag + 1`, used by the FS forward constraint.
fn lag_plus_one(lag: i64) -> Result<i64, SchedError> {
    lag.checked_add(1).ok_or(SchedError::ArithmeticOverflow)
}

/// One band drawn on a tier of the Gantt timescale header.
///
/// Bands are pure geometry: start/end dates are real calendar dates and the
/// label is what the UI paints inside the band. No UI types and no I/O.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimescaleBand {
    /// The tier this band belongs to.
    pub tier: TimescaleTier,
    /// First date covered by the band.
    pub start: Date,
    /// Last date covered by the band, inclusive.
    pub end: Date,
    /// Label drawn inside the band, e.g. `"Jan 2026"`, `"Q1"`, `"Wk 2"` or
    /// `"2026-01-05"`.
    pub label: String,
}

/// Tier of the two-tier timescale header.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TimescaleTier {
    /// Coarse tier: month, quarter or year.
    Major(MajorTier),
    /// Fine tier: week or day.
    Minor(MinorTier),
}

/// Coarse tier of the timescale header.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MajorTier {
    Month,
    Quarter,
    Year,
}

/// Fine tier of the timescale header.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MinorTier {
    Week,
    Day,
}

/// Build the two stacked timescale header bands for a date window.
///
/// Returns `(major_bands, minor_bands)`; each vector is sorted
/// chronologically, its bands are disjoint, and together they cover
/// `[window_start, window_end]`. `pixels_per_day` only hints at which tier is
/// legible at the current zoom — callers choose the tiers and this function
/// renders them. Pure calculation: no UI, no I/O, and no panics.
pub fn timescale_bands(
    window_start: Date,
    window_end: Date,
    pixels_per_day: f64,
) -> (Vec<TimescaleBand>, Vec<TimescaleBand>) {
    let major = if pixels_per_day > 12.0 {
        MajorTier::Month
    } else if pixels_per_day > 4.0 {
        MajorTier::Quarter
    } else {
        MajorTier::Year
    };
    let minor = if pixels_per_day > 3.0 {
        MinorTier::Day
    } else {
        MinorTier::Week
    };

    let major_bands = match major {
        MajorTier::Month => month_bands(window_start, window_end),
        MajorTier::Quarter => quarter_bands(window_start, window_end),
        MajorTier::Year => year_bands(window_start, window_end),
    };
    let minor_bands = match minor {
        MinorTier::Week => week_bands(window_start, window_end),
        MinorTier::Day => day_bands(window_start, window_end),
    };
    (major_bands, minor_bands)
}

fn month_bands(window_start: Date, window_end: Date) -> Vec<TimescaleBand> {
    let mut bands = Vec::new();
    let mut cursor = month_start(window_start);
    while cursor <= window_end {
        let band_end = last_day_of_month(cursor).min(window_end);
        bands.push(TimescaleBand {
            tier: TimescaleTier::Major(MajorTier::Month),
            start: cursor,
            end: band_end,
            label: month_label(cursor),
        });
        match next_month_start(band_end) {
            Some(next) => cursor = next,
            None => break,
        }
    }
    bands
}

fn quarter_bands(window_start: Date, window_end: Date) -> Vec<TimescaleBand> {
    let mut bands = Vec::new();
    let mut cursor = quarter_start(window_start);
    while cursor <= window_end {
        let band_end = match next_quarter_start(cursor) {
            Some(next) => next
                .checked_sub(Duration::days(1))
                .unwrap_or(window_end)
                .min(window_end),
            None => window_end,
        };
        bands.push(TimescaleBand {
            tier: TimescaleTier::Major(MajorTier::Quarter),
            start: cursor,
            end: band_end,
            label: quarter_label(cursor),
        });
        match next_quarter_start(cursor) {
            Some(next) => cursor = next,
            None => break,
        }
    }
    bands
}

fn year_bands(window_start: Date, window_end: Date) -> Vec<TimescaleBand> {
    let mut bands = Vec::new();
    let mut cursor =
        Date::from_calendar_date(window_start.year(), Month::January, 1).expect("January 1 exists");
    while cursor <= window_end {
        let band_end = match Date::from_calendar_date(cursor.year() + 1, Month::January, 1) {
            Ok(next_year) => next_year
                .checked_sub(Duration::days(1))
                .unwrap_or(window_end)
                .min(window_end),
            Err(_) => window_end,
        };
        bands.push(TimescaleBand {
            tier: TimescaleTier::Major(MajorTier::Year),
            start: cursor,
            end: band_end,
            label: cursor.year().to_string(),
        });
        match cursor.checked_add(Duration::days(366)) {
            Some(next) => {
                cursor = Date::from_calendar_date(next.year(), Month::January, 1)
                    .expect("January 1 exists");
            }
            None => break,
        }
    }
    bands
}

fn week_bands(window_start: Date, window_end: Date) -> Vec<TimescaleBand> {
    let mut bands = Vec::new();
    let mut cursor = window_start;
    while cursor <= window_end {
        let band_end = match cursor.checked_add(Duration::days(6)) {
            Some(candidate) => candidate.min(window_end),
            None => window_end,
        };
        bands.push(TimescaleBand {
            tier: TimescaleTier::Minor(MinorTier::Week),
            start: cursor,
            end: band_end,
            label: format!("{} – {}", cursor, band_end),
        });
        match band_end.checked_add(Duration::days(1)) {
            Some(next) => cursor = next,
            None => break,
        }
    }
    bands
}

fn day_bands(window_start: Date, window_end: Date) -> Vec<TimescaleBand> {
    let mut bands = Vec::new();
    let mut cursor = window_start;
    while cursor <= window_end {
        bands.push(TimescaleBand {
            tier: TimescaleTier::Minor(MinorTier::Day),
            start: cursor,
            end: cursor,
            label: cursor.to_string(),
        });
        match cursor.checked_add(Duration::days(1)) {
            Some(next) => cursor = next,
            None => break,
        }
    }
    bands
}

/// First day of the calendar month containing `date`.
fn month_start(date: Date) -> Date {
    Date::from_calendar_date(date.year(), date.month(), 1).expect("day 1 of a month exists")
}

/// Last day of the calendar month containing `date`.
fn last_day_of_month(date: Date) -> Date {
    match next_month_start(month_start(date)) {
        Some(next) => next
            .checked_sub(Duration::days(1))
            .expect("a month has a last day"),
        None => month_start(date)
            .checked_add(Duration::days(31))
            .expect("date range stays in range"),
    }
}

/// First day of the calendar month after the month containing `date`.
fn next_month_start(date: Date) -> Option<Date> {
    let (year, month) = match date.month() {
        Month::January => (date.year(), Month::February),
        Month::February => (date.year(), Month::March),
        Month::March => (date.year(), Month::April),
        Month::April => (date.year(), Month::May),
        Month::May => (date.year(), Month::June),
        Month::June => (date.year(), Month::July),
        Month::July => (date.year(), Month::August),
        Month::August => (date.year(), Month::September),
        Month::September => (date.year(), Month::October),
        Month::October => (date.year(), Month::November),
        Month::November => (date.year(), Month::December),
        Month::December => (date.year().checked_add(1)?, Month::January),
    };
    Date::from_calendar_date(year, month, 1).ok()
}

/// Calendar quarter (1..=4) containing `date`.
fn quarter_of(date: Date) -> u8 {
    let index = match date.month() {
        Month::January => 0,
        Month::February => 1,
        Month::March => 2,
        Month::April => 3,
        Month::May => 4,
        Month::June => 5,
        Month::July => 6,
        Month::August => 7,
        Month::September => 8,
        Month::October => 9,
        Month::November => 10,
        Month::December => 11,
    };
    index / 3 + 1
}

/// First month of the calendar quarter containing `date`.
fn quarter_start(date: Date) -> Date {
    let month = match quarter_of(date) {
        1 => Month::January,
        2 => Month::April,
        3 => Month::July,
        _ => Month::October,
    };
    Date::from_calendar_date(date.year(), month, 1).expect("first month of a quarter exists")
}

/// First day of the calendar quarter after the quarter containing `date`.
fn next_quarter_start(date: Date) -> Option<Date> {
    let index = match date.month() {
        Month::January => 0,
        Month::February => 1,
        Month::March => 2,
        Month::April => 3,
        Month::May => 4,
        Month::June => 5,
        Month::July => 6,
        Month::August => 7,
        Month::September => 8,
        Month::October => 9,
        Month::November => 10,
        Month::December => 11,
    };
    let next = index + 3;
    let (year, month_index) = if next >= 12 {
        (date.year().checked_add(1)?, next - 12)
    } else {
        (date.year(), next)
    };
    let month = match month_index {
        0 => Month::January,
        1 => Month::February,
        2 => Month::March,
        3 => Month::April,
        4 => Month::May,
        5 => Month::June,
        6 => Month::July,
        7 => Month::August,
        8 => Month::September,
        9 => Month::October,
        10 => Month::November,
        _ => Month::December,
    };
    Date::from_calendar_date(year, month, 1).ok()
}

fn month_label(date: Date) -> String {
    match date.month() {
        Month::January => format!("January {}", date.year()),
        Month::February => format!("February {}", date.year()),
        Month::March => format!("March {}", date.year()),
        Month::April => format!("April {}", date.year()),
        Month::May => format!("May {}", date.year()),
        Month::June => format!("June {}", date.year()),
        Month::July => format!("July {}", date.year()),
        Month::August => format!("August {}", date.year()),
        Month::September => format!("September {}", date.year()),
        Month::October => format!("October {}", date.year()),
        Month::November => format!("November {}", date.year()),
        Month::December => format!("December {}", date.year()),
    }
}

fn quarter_label(date: Date) -> String {
    format!("Q{} {}", quarter_of(date), date.year())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Activity, Constraint, LinkType, Relationship, Resource};
    use std::time::Instant;
    use time::Month;

    #[test]
    fn timescale_bands_cover_the_window_without_gaps() {
        let window_start = jan(5);
        let window_end = jan(25);
        let (major, minor) = timescale_bands(window_start, window_end, 10.0);

        assert!(!major.is_empty(), "the major tier must cover the window");
        assert!(!minor.is_empty(), "the minor tier must cover the window");
        assert!(
            major.first().map(|band| band.start) <= Some(window_start),
            "the first major band must start no later than the window start"
        );
        assert_eq!(
            major.last().map(|band| band.end),
            Some(window_end),
            "the last major band must end at the window end"
        );
        assert_eq!(minor.first().map(|band| band.start), Some(window_start));
        assert_eq!(minor.last().map(|band| band.end), Some(window_end));

        // Bands within each tier are disjoint and in chronological order.
        for bands in [&major, &minor] {
            for pair in bands.windows(2) {
                assert!(
                    pair[0].end < pair[1].start,
                    "bands must not overlap: {:?} then {:?}",
                    pair[0],
                    pair[1]
                );
            }
        }
    }

    #[test]
    fn timescale_bands_labels_the_first_month_band() {
        let (major, _minor) = timescale_bands(jan(5), jan(25), 20.0);
        let first = &major[0];
        assert_eq!(first.start, jan(1));
        assert!(first.label.contains("January"));
    }

    fn jan(day: u8) -> Date {
        Date::from_calendar_date(2026, Month::January, day).expect("valid test date")
    }

    fn project() -> Project {
        Project::new("Engine test", jan(5))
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

    fn result(schedule: &Schedule, id: ActivityId) -> &ActivitySchedule {
        schedule.activity(id).expect("activity is scheduled")
    }

    #[test]
    fn fs_link_with_lag_is_the_canonical_slice() {
        let mut project = project();
        let a = add_activity(&mut project, 1, "A", 2);
        let b = add_activity(&mut project, 2, "B", 3);
        add_relationship(&mut project, 1, a, b, LinkType::Fs, 1);

        let schedule = schedule(&project).expect("schedule succeeds");

        assert_eq!(schedule.project_start, jan(5));
        assert_eq!(schedule.project_finish, jan(12));

        let a_result = result(&schedule, a);
        assert_eq!(a_result.early_start, jan(5));
        assert_eq!(a_result.early_finish, jan(6));
        assert_eq!(a_result.late_start, jan(5));
        assert_eq!(a_result.late_finish, jan(6));
        assert_eq!(a_result.total_float, 0);
        assert_eq!(a_result.free_float, 0);
        assert!(a_result.critical);

        let b_result = result(&schedule, b);
        assert_eq!(b_result.early_start, jan(8));
        assert_eq!(b_result.early_finish, jan(12));
        assert_eq!(b_result.late_start, jan(8));
        assert_eq!(b_result.late_finish, jan(12));
        assert_eq!(b_result.total_float, 0);
        assert_eq!(b_result.free_float, 0);
        assert!(b_result.critical);

        assert_eq!(schedule.critical_path, vec![a, b]);
    }

    #[test]
    fn a_captured_lookahead_snapshot_is_read_only() {
        let mut project = project();
        let a = add_activity(&mut project, 1, "A", 3);
        let b = add_activity(&mut project, 2, "B", 3);
        add_relationship(&mut project, 1, a, b, LinkType::Fs, 0);
        let scheduled = schedule(&project).expect("schedule succeeds");

        let snapshot = capture_lookahead_snapshot(
            &project,
            &scheduled,
            LookaheadSnapshotId::new(1),
            "Week 1-2",
            jan(5),
            jan(5),
            2,
        );

        assert_eq!(snapshot.id, LookaheadSnapshotId::new(1));
        assert_eq!(snapshot.name, "Week 1-2");
        assert_eq!(snapshot.created_at, jan(5));
        assert_eq!(snapshot.window_start, jan(5));
        assert_eq!(snapshot.window_weeks, 2);
        // Entries are stored in ascending activity order and copy the
        // scheduled plan.
        let ids: Vec<ActivityId> = snapshot.entries.iter().map(|e| e.activity_id).collect();
        assert_eq!(ids, vec![a, b]);
        assert_eq!(snapshot.entries[0].scheduled_start, jan(5));
        assert_eq!(snapshot.entries[0].scheduled_finish, jan(7));
        assert_eq!(snapshot.entries[1].scheduled_start, jan(8));
        assert_eq!(snapshot.entries[1].scheduled_finish, jan(12));

        // Editing the project afterwards never rewrites the published
        // snapshot: re-extracting the window yields the new plan while the
        // snapshot keeps the values it was published with.
        project.activities[0].name = "Renamed".to_string();
        project.activities[0].original_duration = 10;
        let rescheduled = schedule(&project).expect("reschedule succeeds");
        // Three weeks: the longer A pushes B's start to jan 19, which is the
        // exclusive end of the original two-week window, so the widened
        // window keeps both activities inside for the comparison.
        let later = capture_lookahead_snapshot(
            &project,
            &rescheduled,
            LookaheadSnapshotId::new(2),
            "Later",
            jan(6),
            jan(5),
            3,
        );
        assert_eq!(later.entries[0].name, "Renamed");
        assert_eq!(later.entries[1].scheduled_start, jan(19));
        assert_eq!(snapshot.entries[0].name, "A");
        assert_eq!(snapshot.entries[0].scheduled_finish, jan(7));
        assert_eq!(snapshot.entries[1].scheduled_start, jan(8));
    }

    #[test]
    fn project_start_on_weekend_moves_to_next_working_day() {
        let mut project = Project::new("Weekend start", jan(10)); // Saturday
        let a = add_activity(&mut project, 1, "A", 2);

        let schedule = schedule(&project).expect("schedule succeeds");

        assert_eq!(schedule.project_start, jan(12));
        assert_eq!(result(&schedule, a).early_start, jan(12));
        assert_eq!(result(&schedule, a).early_finish, jan(13));
    }

    #[test]
    fn ss_link_uses_predecessor_start() {
        let mut project = project();
        let a = add_activity(&mut project, 1, "A", 2); // Jan 5 - Jan 6
        let b = add_activity(&mut project, 2, "B", 2);
        add_relationship(&mut project, 1, a, b, LinkType::Ss, 1);

        let schedule = schedule(&project).expect("schedule succeeds");
        let b_result = result(&schedule, b);

        assert_eq!(b_result.early_start, jan(6));
        assert_eq!(b_result.early_finish, jan(7));
        assert_eq!(b_result.late_start, jan(6));
        assert_eq!(b_result.late_finish, jan(7));
        assert_eq!(b_result.total_float, 0);
    }

    #[test]
    fn ff_link_uses_predecessor_finish() {
        let mut project = project();
        let a = add_activity(&mut project, 1, "A", 2); // Jan 5 - Jan 6
        let b = add_activity(&mut project, 2, "B", 2);
        add_relationship(&mut project, 1, a, b, LinkType::Ff, 1);

        let schedule = schedule(&project).expect("schedule succeeds");
        let b_result = result(&schedule, b);

        assert_eq!(b_result.early_start, jan(6));
        assert_eq!(b_result.early_finish, jan(7));
        assert_eq!(b_result.late_start, jan(6));
        assert_eq!(b_result.late_finish, jan(7));
        assert_eq!(b_result.total_float, 0);
    }

    #[test]
    fn sf_link_uses_predecessor_start() {
        let mut project = project();
        let a = add_activity(&mut project, 1, "A", 3); // Jan 5 - Jan 7
        let b = add_activity(&mut project, 2, "B", 2);
        add_relationship(&mut project, 1, a, b, LinkType::Sf, 2);

        let schedule = schedule(&project).expect("schedule succeeds");
        let b_result = result(&schedule, b);

        assert_eq!(b_result.early_start, jan(6));
        assert_eq!(b_result.early_finish, jan(7));
        assert_eq!(b_result.late_start, jan(6));
        assert_eq!(b_result.late_finish, jan(7));
        assert_eq!(b_result.total_float, 0);
    }

    #[test]
    fn negative_lag_becomes_a_lead() {
        let mut project = project();
        let a = add_activity(&mut project, 1, "A", 2); // Jan 5 - Jan 6
        let b = add_activity(&mut project, 2, "B", 2);
        add_relationship(&mut project, 1, a, b, LinkType::Fs, -1);

        let schedule = schedule(&project).expect("schedule succeeds");
        let b_result = result(&schedule, b);

        assert_eq!(b_result.early_start, jan(6));
        assert_eq!(b_result.early_finish, jan(7));
    }

    #[test]
    fn total_and_free_float_are_computed() {
        let mut project = project();
        let a = add_activity(&mut project, 1, "A", 1); // Jan 5
        let b = add_activity(&mut project, 2, "B", 1); // Jan 6
        let c = add_activity(&mut project, 3, "C", 1); // Jan 9
        add_relationship(&mut project, 1, a, b, LinkType::Fs, 0);
        add_relationship(&mut project, 2, a, c, LinkType::Fs, 3);

        let schedule = schedule(&project).expect("schedule succeeds");

        let a_result = result(&schedule, a);
        assert_eq!(a_result.early_start, jan(5));
        assert_eq!(a_result.early_finish, jan(5));
        assert_eq!(a_result.late_start, jan(5));
        assert_eq!(a_result.late_finish, jan(5));
        assert_eq!(a_result.total_float, 0);
        assert_eq!(a_result.free_float, 0);
        assert!(a_result.critical);

        let b_result = result(&schedule, b);
        assert_eq!(b_result.early_start, jan(6));
        assert_eq!(b_result.early_finish, jan(6));
        assert_eq!(b_result.late_start, jan(9));
        assert_eq!(b_result.late_finish, jan(9));
        assert_eq!(b_result.total_float, 3);
        assert_eq!(b_result.free_float, 3);
        assert!(!b_result.critical);

        let c_result = result(&schedule, c);
        assert_eq!(c_result.early_start, jan(9));
        assert_eq!(c_result.late_start, jan(9));
        assert_eq!(c_result.total_float, 0);
        assert!(c_result.critical);

        assert_eq!(schedule.critical_path, vec![a, c]);
    }

    #[test]
    fn holidays_are_respected_by_the_engine() {
        let mut project = project();
        project.calendar = project.calendar.with_holiday(jan(7)); // Wednesday
        let a = add_activity(&mut project, 1, "A", 2); // Jan 5 - Jan 6
        let b = add_activity(&mut project, 2, "B", 2);
        add_relationship(&mut project, 1, a, b, LinkType::Fs, 0);

        let schedule = schedule(&project).expect("schedule succeeds");
        let b_result = result(&schedule, b);

        assert_eq!(b_result.early_start, jan(8));
        assert_eq!(b_result.early_finish, jan(9));
    }

    #[test]
    fn cycle_is_reported_with_the_path() {
        let mut project = project();
        let a = add_activity(&mut project, 1, "A", 1);
        let b = add_activity(&mut project, 2, "B", 1);
        add_relationship(&mut project, 1, a, b, LinkType::Fs, 0);
        add_relationship(&mut project, 2, b, a, LinkType::Fs, 0);

        let error = schedule(&project).expect_err("cycle must be rejected");

        match error {
            SchedError::Cycle { path } => {
                assert_eq!(path.first(), path.last());
                assert!(path.contains(&a));
                assert!(path.contains(&b));
                assert_eq!(path.len(), 3);
            }
            other => panic!("expected cycle error, got {other:?}"),
        }
    }

    #[test]
    fn self_loop_is_reported_as_a_cycle() {
        let mut project = project();
        let a = add_activity(&mut project, 1, "A", 1);
        add_relationship(&mut project, 1, a, a, LinkType::Fs, 0);

        let error = schedule(&project).expect_err("self loop must be rejected");

        match error {
            SchedError::Cycle { path } => assert_eq!(path, vec![a, a]),
            other => panic!("expected cycle error, got {other:?}"),
        }
    }

    #[test]
    fn unknown_activity_is_rejected() {
        let mut project = project();
        let a = add_activity(&mut project, 1, "A", 1);
        add_relationship(&mut project, 1, a, ActivityId(99), LinkType::Fs, 0);

        assert!(matches!(
            schedule(&project),
            Err(SchedError::UnknownActivity { .. })
        ));
    }

    #[test]
    fn duplicate_activity_ids_are_rejected() {
        let mut project = project();
        add_activity(&mut project, 1, "A", 1);
        add_activity(&mut project, 1, "Duplicate", 1);

        assert_eq!(
            schedule(&project),
            Err(SchedError::DuplicateActivity(ActivityId(1)))
        );
    }

    #[test]
    fn empty_project_schedules_to_its_start() {
        let project = project();
        let schedule = schedule(&project).expect("empty project schedules");

        assert_eq!(schedule.project_start, jan(5));
        assert_eq!(schedule.project_finish, jan(5));
        assert!(schedule.activities.is_empty());
        assert!(schedule.critical_path.is_empty());
    }

    #[test]
    fn milestones_have_zero_duration() {
        let mut project = project();
        let a = add_activity(&mut project, 1, "Milestone", 0);

        let schedule = schedule(&project).expect("schedule succeeds");
        let a_result = result(&schedule, a);

        assert_eq!(a_result.early_start, jan(5));
        assert_eq!(a_result.early_finish, jan(5));
        assert_eq!(a_result.late_start, jan(5));
        assert_eq!(a_result.late_finish, jan(5));
    }

    #[test]
    fn schedule_writes_cached_values_back_to_the_project() {
        let mut project = project();
        let a = add_activity(&mut project, 1, "A", 2);
        let b = add_activity(&mut project, 2, "B", 2);
        add_relationship(&mut project, 1, a, b, LinkType::Fs, 0);

        let schedule = schedule(&project).expect("schedule succeeds");
        schedule.apply_to(&mut project);

        let a_activity = project.activity(a).expect("activity exists");
        assert_eq!(a_activity.early_start, Some(jan(5)));
        assert_eq!(a_activity.early_finish, Some(jan(6)));
        assert_eq!(a_activity.late_start, Some(jan(5)));
        assert_eq!(a_activity.late_finish, Some(jan(6)));
        assert_eq!(a_activity.total_float, Some(0));
        assert_eq!(a_activity.free_float, Some(0));
        assert!(a_activity.critical);
    }

    #[test]
    fn schedule_round_trips_through_json() {
        let mut project = project();
        let a = add_activity(&mut project, 1, "A", 2);
        let b = add_activity(&mut project, 2, "B", 3);
        add_relationship(&mut project, 1, a, b, LinkType::Fs, 1);

        let schedule = schedule(&project).expect("schedule succeeds");
        let json = serde_json::to_string(&schedule).expect("serialise schedule");
        let decoded: Schedule = serde_json::from_str(&json).expect("deserialise schedule");

        assert_eq!(decoded, schedule);
    }

    fn six_day_week() -> Calendar {
        Calendar::new([true, true, true, true, true, true, false]).expect("valid six-day week")
    }

    fn add_named_calendar(
        project: &mut Project,
        id: u64,
        name: &str,
        calendar: Calendar,
    ) -> CalendarId {
        let calendar_id = CalendarId(id);
        project
            .calendars
            .add(calendar_id, name, calendar)
            .expect("named calendar is valid");
        calendar_id
    }

    #[test]
    fn successor_uses_its_own_calendar_for_start_and_finish() {
        let mut project = project();
        let six_day = add_named_calendar(&mut project, 1, "Six day", six_day_week());
        let a = add_activity(&mut project, 1, "A", 5); // Mon 5 Jan – Fri 9 Jan
        let b = add_activity(&mut project, 2, "B", 2);
        project.activity_mut(b).expect("b").calendar = Some(six_day);
        add_relationship(&mut project, 1, a, b, LinkType::Fs, 0);

        let schedule = schedule(&project).expect("schedule succeeds");
        let a_result = result(&schedule, a);
        let b_result = result(&schedule, b);

        assert_eq!(a_result.early_finish, jan(9));
        assert_eq!(b_result.early_start, jan(10)); // Saturday
        assert_eq!(b_result.early_finish, jan(12)); // Sunday skipped
        assert_eq!(schedule.project_finish, jan(12));
        // B's six-day week starts the day after A finishes, so both are
        // critical despite the different calendars.
        assert_eq!(a_result.total_float, 0);
        assert!(a_result.critical);
        assert!(b_result.critical);
    }

    #[test]
    fn holiday_on_named_calendar_does_not_affect_default_calendar() {
        let mut project = Project::new("Holiday", jan(10)); // Saturday
        let calendar = six_day_week().with_holiday(jan(12));
        add_named_calendar(&mut project, 1, "Six day + holiday", calendar);
        let a = add_activity(&mut project, 1, "Default", 1);
        let b = add_activity(&mut project, 2, "Named", 2);
        project.activity_mut(b).expect("b").calendar = Some(CalendarId(1));

        let schedule = schedule(&project).expect("schedule succeeds");

        assert_eq!(result(&schedule, a).early_start, jan(12)); // Monday
        assert_eq!(result(&schedule, b).early_start, jan(10)); // Saturday
        assert_eq!(result(&schedule, b).early_finish, jan(13)); // skips Sunday + holiday
        assert_eq!(result(&schedule, a).early_finish, jan(12));
    }

    #[test]
    fn activity_calendar_can_start_before_default_calendar_origin() {
        let mut project = Project::new("Weekend start", jan(10)); // Saturday
        add_named_calendar(&mut project, 1, "Six day", six_day_week());
        let a = add_activity(&mut project, 1, "Six day", 1);
        project.activity_mut(a).expect("a").calendar = Some(CalendarId(1));
        let b = add_activity(&mut project, 2, "Five day", 1);

        let schedule = schedule(&project).expect("schedule succeeds");

        assert_eq!(result(&schedule, a).early_start, jan(10)); // Saturday
        assert_eq!(result(&schedule, b).early_start, jan(12)); // Monday
        assert_eq!(schedule.project_start, jan(10));
    }

    #[test]
    fn unknown_calendar_selection_is_rejected() {
        let mut project = project();
        let a = add_activity(&mut project, 1, "A", 1);
        project.activity_mut(a).expect("a").calendar = Some(CalendarId(99));

        assert_eq!(
            schedule(&project),
            Err(SchedError::UnknownCalendar {
                activity: a,
                calendar: CalendarId(99),
            })
        );
    }

    #[test]
    fn unknown_wbs_reference_is_rejected() {
        let mut project = project();
        let a = add_activity(&mut project, 1, "A", 1);
        project.activity_mut(a).expect("a").wbs = Some(WbsId(99));

        assert_eq!(
            schedule(&project),
            Err(SchedError::UnknownWbs {
                activity: a,
                wbs: WbsId(99),
            })
        );
    }

    fn constrain(project: &mut Project, id: ActivityId, constraint: Constraint) {
        project
            .activity_mut(id)
            .expect("activity exists")
            .constraint = constraint;
    }

    #[test]
    fn start_no_earlier_than_delays_the_activity() {
        let mut project = project();
        let a = add_activity(&mut project, 1, "A", 2);
        constrain(&mut project, a, Constraint::StartNoEarlierThan(jan(7)));

        let schedule = schedule(&project).expect("schedule succeeds");
        let a_result = result(&schedule, a);

        assert_eq!(a_result.early_start, jan(7));
        assert_eq!(a_result.early_finish, jan(8));
        assert_eq!(a_result.scheduled_start, jan(7));
        assert_eq!(a_result.scheduled_finish, jan(8));
        assert_eq!(a_result.total_float, 0);
        assert_eq!(schedule.project_start, jan(7));
        assert_eq!(schedule.project_finish, jan(8));
    }

    #[test]
    fn finish_no_earlier_than_raises_the_forward_dates() {
        let mut project = project();
        let a = add_activity(&mut project, 1, "A", 1);
        let c = add_activity(&mut project, 2, "C", 5);
        constrain(&mut project, a, Constraint::FinishNoEarlierThan(jan(7)));

        let schedule = schedule(&project).expect("schedule succeeds");

        assert_eq!(result(&schedule, a).early_start, jan(7));
        assert_eq!(result(&schedule, a).early_finish, jan(7));
        assert_eq!(result(&schedule, a).scheduled_start, jan(7));
        assert_eq!(schedule.project_finish, jan(9));
        assert!(result(&schedule, c).critical);
    }

    #[test]
    fn finish_no_later_than_caps_late_dates() {
        let mut project = project();
        let a = add_activity(&mut project, 1, "A", 2);
        add_activity(&mut project, 2, "C", 5);
        constrain(&mut project, a, Constraint::FinishNoLaterThan(jan(9)));

        let schedule = schedule(&project).expect("schedule succeeds");
        let a_result = result(&schedule, a);

        assert_eq!(a_result.early_start, jan(5));
        assert_eq!(a_result.early_finish, jan(6));
        assert_eq!(a_result.late_finish, jan(9));
        assert_eq!(a_result.late_start, jan(8));
        assert_eq!(a_result.total_float, 3);
        assert_eq!(a_result.scheduled_start, jan(5));
    }

    #[test]
    fn start_no_later_than_limits_float() {
        let mut project = project();
        let a = add_activity(&mut project, 1, "A", 1);
        add_activity(&mut project, 2, "C", 5);
        constrain(&mut project, a, Constraint::StartNoLaterThan(jan(7)));

        let schedule = schedule(&project).expect("schedule succeeds");
        let a_result = result(&schedule, a);

        assert_eq!(a_result.late_start, jan(7));
        assert_eq!(a_result.late_finish, jan(7));
        assert_eq!(a_result.total_float, 2);
        assert_eq!(a_result.scheduled_start, jan(5));
    }

    #[test]
    fn must_finish_on_a_weekend_rounds_back_in_both_passes() {
        let mut project = project();
        let a = add_activity(&mut project, 1, "A", 3);
        // January 10 2026 is a Saturday. A must-finish-on is finish-typed, so
        // it rounds backward to the previous working day in both passes:
        // Friday January 9. A forward rounding here would leave phantom float.
        constrain(&mut project, a, Constraint::MustFinishOn(jan(10)));

        let schedule = schedule(&project).expect("schedule succeeds");
        let a_result = result(&schedule, a);

        assert_eq!(a_result.early_finish, jan(9));
        assert_eq!(a_result.late_finish, jan(9));
        assert_eq!(a_result.early_start, jan(7));
        assert_eq!(a_result.late_start, jan(7));
        assert_eq!(a_result.scheduled_start, jan(7));
        assert_eq!(a_result.scheduled_finish, jan(9));
        assert_eq!(a_result.total_float, 0);
        assert_eq!(schedule.project_finish, jan(9));
    }

    #[test]
    fn must_start_on_a_weekend_rounds_forward_in_both_passes() {
        let mut project = project();
        let a = add_activity(&mut project, 1, "A", 1);
        // January 10 2026 is a Saturday. A must-start-on is start-typed, so it
        // rounds forward to the next working day in both passes: Monday
        // January 12.
        constrain(&mut project, a, Constraint::MustStartOn(jan(10)));

        let schedule = schedule(&project).expect("schedule succeeds");
        let a_result = result(&schedule, a);

        assert_eq!(a_result.early_start, jan(12));
        assert_eq!(a_result.late_start, jan(12));
        assert_eq!(a_result.early_finish, jan(12));
        assert_eq!(a_result.late_finish, jan(12));
        assert_eq!(a_result.scheduled_start, jan(12));
        assert_eq!(a_result.scheduled_finish, jan(12));
        assert_eq!(a_result.total_float, 0);
    }

    #[test]
    fn an_unsatisfiable_upper_bound_is_reported() {
        let mut project = project();
        let a = add_activity(&mut project, 1, "A", 5);
        let constraint = Constraint::FinishNoLaterThan(jan(7));
        constrain(&mut project, a, constraint);

        assert_eq!(
            schedule(&project),
            Err(SchedError::ConstraintViolated {
                activity: a,
                constraint,
            })
        );
    }

    #[test]
    fn alap_uses_late_dates_without_delaying_the_project() {
        let mut project = project();
        let a = add_activity(&mut project, 1, "A", 1);
        let c = add_activity(&mut project, 2, "C", 5);
        constrain(&mut project, a, Constraint::AsLateAsPossible);

        let schedule = schedule(&project).expect("schedule succeeds");
        let a_result = result(&schedule, a);

        assert_eq!(a_result.early_start, jan(5));
        assert_eq!(a_result.early_finish, jan(5));
        assert_eq!(a_result.late_start, jan(9));
        assert_eq!(a_result.scheduled_start, jan(9));
        assert_eq!(a_result.scheduled_finish, jan(9));
        assert_eq!(a_result.total_float, 4);
        assert_eq!(result(&schedule, c).scheduled_start, jan(5));
        assert_eq!(schedule.project_finish, jan(9));
    }

    #[test]
    fn alap_predecessor_does_not_delay_an_asap_successor() {
        let mut project = project();
        let a = add_activity(&mut project, 1, "A", 1);
        let b = add_activity(&mut project, 2, "B", 1);
        add_activity(&mut project, 3, "C", 5);
        add_relationship(&mut project, 1, a, b, LinkType::Fs, 0);
        constrain(&mut project, a, Constraint::AsLateAsPossible);

        let schedule = schedule(&project).expect("schedule succeeds");

        assert_eq!(result(&schedule, a).late_start, jan(8));
        assert_eq!(result(&schedule, a).scheduled_start, jan(5));
        assert_eq!(result(&schedule, b).scheduled_start, jan(6));
        assert_eq!(schedule.project_finish, jan(9));
    }

    #[test]
    fn alap_successor_moves_to_its_late_date() {
        let mut project = project();
        let a = add_activity(&mut project, 1, "A", 1);
        let b = add_activity(&mut project, 2, "B", 1);
        add_activity(&mut project, 3, "C", 5);
        add_relationship(&mut project, 1, a, b, LinkType::Fs, 0);
        constrain(&mut project, b, Constraint::AsLateAsPossible);

        let schedule = schedule(&project).expect("schedule succeeds");

        assert_eq!(result(&schedule, a).scheduled_start, jan(5));
        assert_eq!(result(&schedule, b).scheduled_start, jan(9));
        assert!(result(&schedule, b).scheduled_start > result(&schedule, a).scheduled_finish);
        assert_eq!(schedule.project_finish, jan(9));
    }

    #[test]
    fn constraint_dates_use_the_activity_calendar() {
        let mut project = Project::new("Constraint calendar", jan(10)); // Saturday
        add_named_calendar(&mut project, 1, "Six day", six_day_week());
        let a = add_activity(&mut project, 1, "A", 1);
        project.activity_mut(a).expect("a").calendar = Some(CalendarId(1));
        constrain(&mut project, a, Constraint::StartNoEarlierThan(jan(10)));

        let schedule = schedule(&project).expect("schedule succeeds");

        assert_eq!(result(&schedule, a).early_start, jan(10)); // Saturday
        assert_eq!(result(&schedule, a).early_finish, jan(10));
        assert_eq!(schedule.project_start, jan(10));
    }
    #[test]
    fn ten_thousand_activities_schedule_quickly() {
        let mut project = Project::new("Performance", jan(5));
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

        let started = Instant::now();
        let schedule = schedule(&project).expect("large project schedules");
        let elapsed = started.elapsed();

        assert_eq!(schedule.activities.len(), 10_000);
        // As with the resource-analysis gate below: the budget catches an
        // algorithmic regression, not runner speed, so it sits well above the
        // slowest of the three CI platforms.
        assert!(
            elapsed.as_millis() < 1_000,
            "scheduling 10,000 activities took {} ms",
            elapsed.as_millis()
        );
    }

    #[test]
    fn resource_analysis_scales_to_ten_thousand_committed_days() {
        let mut project = Project::new("Resource performance", jan(5));
        for index in 0..10_000 {
            let mut activity = Activity::new(ActivityId(index + 1), format!("A{index}"), 1);
            // Stagger the activities over the calendar so that the histogram
            // covers one committed day per activity.
            activity.constraint = Constraint::StartNoEarlierThan(
                project
                    .calendar
                    .add_working_days(jan(5), index as i64)
                    .expect("working day"),
            );
            activity.resources.push(ResourceId(1));
            project.activities.push(activity);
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
            .resources
            .push(Resource::with_capacity(ResourceId(1), "Crew", 1));

        // The fixture (ten thousand constraint dates) is built before the
        // clock starts: the gate measures scheduling and analysis, not setup.
        let started = Instant::now();
        let schedule = schedule(&project).expect("large project schedules");
        let histogram = resource_histogram(&project, &schedule);
        let conflicts = resource_conflicts(&project, &schedule);
        let elapsed = started.elapsed();

        // One crew per day: ten thousand committed days, none over capacity.
        assert_eq!(histogram.entries.len(), 10_000);
        assert!(conflicts.is_empty());
        // The budget guards against an algorithmic regression, not against
        // runner speed: CI runs this on three platforms with noticeably
        // different timings, so it is set well above the slowest.
        assert!(
            elapsed.as_millis() < 2_000,
            "resource analysis took {} ms",
            elapsed.as_millis()
        );
    }

    #[test]
    fn leveling_one_hundred_parallel_activities_stays_fast() {
        let mut project = Project::new("Leveling performance", jan(5));
        for index in 0..100 {
            let mut activity = Activity::new(ActivityId(index + 1), format!("A{index}"), 1);
            activity.resources.push(ResourceId(index % 4 + 1));
            project.activities.push(activity);
        }
        for crew in 1..=4u64 {
            project.resources.push(Resource::with_capacity(
                ResourceId(crew),
                format!("Crew {crew}"),
                1,
            ));
        }

        let started = Instant::now();
        let schedule = schedule(&project).expect("schedules");
        let leveled = level_resources(&project, &schedule).expect("levels");
        let elapsed = started.elapsed();

        // Twenty-five activities per one-unit crew all start on day one, so
        // leveling has to spread each crew's work over twenty-five working
        // days.
        assert!(
            leveled.conflicts.len() < 100,
            "{} conflicts remained",
            leveled.conflicts.len()
        );
        assert!(
            elapsed.as_millis() < 3_000,
            "leveling took {} ms",
            elapsed.as_millis()
        );
    }

    fn add_resource(project: &mut Project, id: u64, name: &str) -> ResourceId {
        let resource_id = ResourceId(id);
        project.resources.push(Resource::new(resource_id, name));
        resource_id
    }

    #[test]
    fn resource_histogram_counts_assigned_days() {
        let mut project = project();
        let a1 = add_activity(&mut project, 1, "A1", 2);
        let a2 = add_activity(&mut project, 2, "A2", 1);
        let r1 = add_resource(&mut project, 1, "Resource one");
        let r2 = add_resource(&mut project, 2, "Resource two");

        project.activities[0].resources.push(r1);
        project.activities[1].resources.push(r2);
        project.relationships.push(Relationship::new(
            RelationshipId(1),
            a1,
            a2,
            LinkType::Fs,
            0,
        ));

        let schedule = schedule(&project).expect("schedule");
        let histogram = resource_histogram(&project, &schedule);

        assert_eq!(histogram.days_with_usage(), 3);

        let jan5 = jan(5);
        let jan6 = jan(6);
        let jan7 = jan(7);

        assert_eq!(
            histogram.assignments_on(jan5),
            Some(&vec![ResourceAssignment {
                resource_id: r1,
                activity_id: a1,
                units: FULL_UNITS,
            }])
        );
        assert_eq!(
            histogram.assignments_on(jan6),
            Some(&vec![ResourceAssignment {
                resource_id: r1,
                activity_id: a1,
                units: FULL_UNITS,
            }])
        );
        assert_eq!(
            histogram.assignments_on(jan7),
            Some(&vec![ResourceAssignment {
                resource_id: r2,
                activity_id: a2,
                units: FULL_UNITS,
            }])
        );
        assert!(histogram.assignments_on(jan(4)).is_none());
    }

    #[test]
    fn resource_histogram_skips_unscheduled_and_unassigned_activities() {
        let mut project = project();
        let _scheduled = add_activity(&mut project, 1, "Scheduled", 2);
        let _unscheduled = add_activity(&mut project, 2, "Unscheduled", 2);
        let _no_resources = add_activity(&mut project, 3, "No resources", 2);
        let r = add_resource(&mut project, 1, "R");

        project.activities[0].resources.push(r);
        project
            .resources
            .push(Resource::new(ResourceId(2), "Unused"));

        let schedule = schedule(&project).expect("schedule");
        let histogram = resource_histogram(&project, &schedule);

        // Only activity 1 has resources and scheduled dates.
        assert_eq!(histogram.days_with_usage(), 2);
        assert!(histogram.assignments_on(jan(5)).is_some());
        assert!(histogram.assignments_on(jan(6)).is_some());
        assert!(histogram.assignments_on(jan(7)).is_none());
    }

    #[test]
    fn duplicated_resource_ids_are_counted_once() {
        let mut project = project();
        add_activity(&mut project, 1, "A", 2);
        let r = add_resource(&mut project, 1, "Crew");

        // The same resource is listed twice on one activity – it must still
        // consume the resource only once per day.
        project.activities[0].resources = vec![r, r];

        let schedule = schedule(&project).expect("schedule");
        let histogram = resource_histogram(&project, &schedule);
        let assignments = histogram.assignments_on(jan(5)).expect("day has usage");
        assert_eq!(
            assignments.len(),
            1,
            "duplicate resource must not be counted twice"
        );

        let conflicts = resource_conflicts(&project, &schedule);
        // One activity using one unit of a resource with the default capacity
        // of one must not be reported as a conflict.
        assert!(
            conflicts.is_empty(),
            "duplicate resource should not create a spurious over-allocation"
        );
    }

    #[test]
    fn resource_analysis_survives_the_maximum_date() {
        let mut project = project();
        let a = add_activity(&mut project, 1, "A", 1);
        let r = add_resource(&mut project, 1, "Crew");
        project.activities[0].resources.push(r);

        // Use a schedule that ends on the maximum representable `Date`. The
        // histogram and conflict passes must not panic on overflow.
        let last = Date::from_calendar_date(9999, Month::December, 31).expect("maximum date");
        let schedule = Schedule {
            project_start: last,
            project_finish: last,
            activities: vec![ActivitySchedule {
                id: a,
                early_start: last,
                early_finish: last,
                late_start: last,
                late_finish: last,
                scheduled_start: last,
                scheduled_finish: last,
                total_float: 0,
                free_float: 0,
                critical: true,
            }],
            critical_path: vec![a],
        };

        let histogram = resource_histogram(&project, &schedule);
        let conflicts = resource_conflicts(&project, &schedule);
        // The test is about not panicking; the result may be empty if the date
        // falls on a non-working day.
        let _ = (histogram, conflicts);
    }

    #[test]
    fn resource_conflicts_report_every_over_allocated_day() {
        let mut project = project();
        add_activity(&mut project, 1, "A1", 3);
        add_activity(&mut project, 2, "A2", 3);
        project.resources.push(Resource::new(ResourceId(1), "Crew"));
        project.activities[0].resources = vec![ResourceId(1)];
        project.activities[1].resources = vec![ResourceId(1)];
        let schedule = schedule(&project).expect("schedule");

        let conflicts = resource_conflicts(&project, &schedule);

        assert_eq!(conflicts.len(), 3);
        assert_eq!(conflicts[0].resource_id, ResourceId(1));
        assert_eq!(conflicts[0].date, jan(5));
        assert_eq!(conflicts[0].required, 2 * FULL_UNITS);
        assert_eq!(conflicts[0].capacity, FULL_UNITS);
        assert_eq!(conflicts[0].activities, vec![ActivityId(1), ActivityId(2)]);
        assert_eq!(conflicts[2].date, jan(7));
    }

    #[test]
    fn fractional_units_share_a_whole_unit_capacity_without_a_conflict() {
        let mut project = project();
        let r = add_resource(&mut project, 1, "Crew");
        add_activity(&mut project, 1, "A", 2);
        add_activity(&mut project, 2, "B", 2);
        // Both activities commit half a unit on the same days, so the
        // whole-unit capacity is not exceeded.
        for activity in &mut project.activities {
            activity.resources = vec![r];
            activity.set_units_for(r, 5_000);
        }

        let schedule = schedule(&project).expect("schedule");
        assert!(resource_conflicts(&project, &schedule).is_empty());

        // Restoring one activity to a whole unit tips the shared days over.
        project.activities[1].set_units_for(r, FULL_UNITS);
        assert!(!resource_conflicts(&project, &schedule).is_empty());
    }

    #[test]
    fn a_resource_with_spare_capacity_is_not_over_allocated() {
        let mut project = project();
        add_activity(&mut project, 1, "A1", 3);
        add_activity(&mut project, 2, "A2", 3);
        project
            .resources
            .push(Resource::with_capacity(ResourceId(1), "Crew", 2));
        project.activities[0].resources = vec![ResourceId(1)];
        project.activities[1].resources = vec![ResourceId(1)];
        let schedule = schedule(&project).expect("schedule");

        assert!(resource_conflicts(&project, &schedule).is_empty());
    }

    #[test]
    fn leveling_delays_the_later_activity_that_over_allocates_a_resource() {
        let mut project = project();
        add_activity(&mut project, 1, "A1", 3);
        add_activity(&mut project, 2, "A2", 3);
        project.resources.push(Resource::new(ResourceId(1), "Crew"));
        project.activities[0].resources = vec![ResourceId(1)];
        project.activities[1].resources = vec![ResourceId(1)];
        let schedule = schedule(&project).expect("schedule");

        let result = level_resources(&project, &schedule).expect("level");

        assert!(result.conflicts.is_empty());
        let first = result
            .activities
            .iter()
            .find(|activity| activity.id == ActivityId(1))
            .expect("A1");
        let second = result
            .activities
            .iter()
            .find(|activity| activity.id == ActivityId(2))
            .expect("A2");
        assert_eq!(first.start, jan(5));
        assert_eq!(first.delay, 0);
        assert_eq!(second.original_start, jan(5));
        assert_eq!(second.start, jan(8));
        assert_eq!(second.delay, 3);
        // The three working days after the delay are Thu 8, Fri 9 and Mon 12.
        assert_eq!(second.finish, jan(12));
    }

    #[test]
    fn leveling_keeps_dependencies_intact() {
        let mut project = project();
        let first = add_activity(&mut project, 1, "A1", 3);
        add_activity(&mut project, 2, "A2", 3);
        let third = add_activity(&mut project, 3, "A3", 2);
        add_relationship(&mut project, 1, first, third, LinkType::Fs, 0);
        project.resources.push(Resource::new(ResourceId(1), "Crew"));
        for activity in &mut project.activities {
            activity.resources = vec![ResourceId(1)];
        }
        let schedule = schedule(&project).expect("schedule");
        assert!(!resource_conflicts(&project, &schedule).is_empty());

        let result = level_resources(&project, &schedule).expect("level");

        assert!(result.conflicts.is_empty());
        let leveled_first = result
            .activities
            .iter()
            .find(|activity| activity.id == first)
            .expect("A1");
        let leveled_third = result
            .activities
            .iter()
            .find(|activity| activity.id == third)
            .expect("A3");
        assert_eq!(leveled_first.start, jan(5));
        assert_eq!(leveled_first.finish, jan(7));
        // The successor still starts after its predecessor finishes.
        assert!(leveled_third.start > leveled_first.finish);
    }

    #[test]
    fn leveling_a_feasible_schedule_changes_nothing() {
        let mut project = project();
        add_activity(&mut project, 1, "A1", 3);
        add_activity(&mut project, 2, "A2", 3);
        project
            .resources
            .push(Resource::with_capacity(ResourceId(1), "Crew", 2));
        project.activities[0].resources = vec![ResourceId(1)];
        project.activities[1].resources = vec![ResourceId(1)];
        let schedule = schedule(&project).expect("schedule");

        let result = level_resources(&project, &schedule).expect("level");

        assert!(result.conflicts.is_empty());
        assert_eq!(result.activities.len(), 2);
        for activity in &result.activities {
            assert_eq!(activity.start, activity.original_start);
            assert_eq!(activity.finish, activity.original_finish);
            assert_eq!(activity.delay, 0);
        }
    }

    #[test]
    fn baseline_capture_records_the_scheduled_dates() {
        let mut project = project();
        add_activity(&mut project, 1, "A1", 3);
        let schedule = schedule(&project).expect("schedule");

        let baseline = capture_baseline(&project, &schedule, BaselineId(1), "Baseline 1", jan(5));

        assert_eq!(baseline.id, BaselineId(1));
        assert_eq!(baseline.name, "Baseline 1");
        assert_eq!(baseline.created_at, jan(5));
        assert_eq!(baseline.snapshots.len(), 1);
        assert_eq!(baseline.snapshots[0].activity_id, ActivityId(1));
        assert_eq!(baseline.snapshots[0].baseline_duration, 3);
        assert_eq!(baseline.snapshots[0].baseline_start, Some(jan(5)));
        assert_eq!(baseline.snapshots[0].baseline_finish, Some(jan(7)));
    }

    #[test]
    fn baseline_capture_skips_activities_that_cannot_be_scheduled() {
        let mut project = project();
        add_activity(&mut project, 1, "A1", 1);
        // A cycle cannot be scheduled, so the whole schedule fails and no
        // baseline can be captured.
        add_activity(&mut project, 2, "A2", 1);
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
            ActivityId(1),
            LinkType::Fs,
            0,
        ));

        assert!(schedule(&project).is_err());
    }

    #[test]
    fn evm_metrics_prorate_planned_value_by_the_baseline_schedule() {
        let mut project = project();
        add_activity(&mut project, 1, "A1", 4);
        project.activities[0].budget_at_completion = Some(10_000);
        project.activities[0].actual_cost = Some(6_000);
        project.activities[0].percent_complete = Some(2_000);

        let schedule = schedule(&project).expect("schedule");
        let baseline = capture_baseline(&project, &schedule, BaselineId(1), "Baseline 1", jan(5));

        // One of the four baseline working days is complete at the status date.
        let metrics = evm_metrics(&project, Some(&baseline), jan(5));
        assert_eq!(metrics.budget_at_completion, 10_000);
        assert_eq!(metrics.planned_value, 2_500);
        assert_eq!(metrics.earned_value, 2_000);
        assert_eq!(metrics.actual_cost, 6_000);
        assert_eq!(metrics.cost_variance, -4_000);
        assert_eq!(metrics.schedule_variance, -500);
        let cpi = metrics
            .cost_performance_index
            .expect("cost performance index");
        assert!((cpi - 1.0 / 3.0).abs() < 1e-9, "cpi was {cpi}");
        let spi = metrics
            .schedule_performance_index
            .expect("schedule performance index");
        assert!((spi - 0.8).abs() < 1e-9, "spi was {spi}");
    }

    #[test]
    fn evm_metrics_reach_full_planned_value_when_the_baseline_is_complete() {
        let mut project = project();
        add_activity(&mut project, 1, "A1", 2);
        project.activities[0].budget_at_completion = Some(5_000);
        project.activities[0].percent_complete = Some(10_000);

        let schedule = schedule(&project).expect("schedule");
        let baseline = capture_baseline(&project, &schedule, BaselineId(1), "Baseline 1", jan(5));

        let metrics = evm_metrics(&project, Some(&baseline), jan(30));
        assert_eq!(metrics.planned_value, 5_000);
        assert_eq!(metrics.earned_value, 5_000);
        assert_eq!(metrics.schedule_variance, 0);
        let spi = metrics
            .schedule_performance_index
            .expect("schedule performance index");
        assert!((spi - 1.0).abs() < 1e-9, "spi was {spi}");
    }

    #[test]
    fn evm_metrics_without_a_baseline_have_no_planned_value() {
        let mut project = project();
        add_activity(&mut project, 1, "A1", 2);
        project.activities[0].budget_at_completion = Some(5_000);
        project.activities[0].percent_complete = Some(5_000);

        let metrics = evm_metrics(&project, None, jan(5));
        assert_eq!(metrics.planned_value, 0);
        assert_eq!(metrics.earned_value, 2_500);
        assert_eq!(metrics.schedule_variance, 2_500);
        assert_eq!(metrics.schedule_performance_index, None);
    }

    #[test]
    fn evm_metrics_treat_a_milestone_as_fully_planned_from_its_baseline_start() {
        let mut project = project();
        add_activity(&mut project, 1, "Milestone", 0);
        project.activities[0].budget_at_completion = Some(1_000);

        let schedule = schedule(&project).expect("schedule");
        let baseline = capture_baseline(&project, &schedule, BaselineId(1), "Baseline 1", jan(5));

        let before = evm_metrics(&project, Some(&baseline), jan(4));
        assert_eq!(before.planned_value, 0);

        let after = evm_metrics(&project, Some(&baseline), jan(5));
        assert_eq!(after.planned_value, 1_000);
    }

    #[test]
    fn evm_metrics_saturate_the_project_total_without_panicking() {
        let mut project = project();
        for id in 1..=3 {
            let mut activity = Activity::new(ActivityId(id), "A", 1);
            // A budget large enough that the sum over three activities overflows
            // `i64` when summed, and an actual cost that underflows on the way
            // down.
            activity.budget_at_completion = Some(i64::MAX / 2);
            activity.actual_cost = Some(i64::MIN / 2);
            activity.percent_complete = Some(10_000);
            project.activities.push(activity);
        }

        let metrics = evm_metrics(&project, None, jan(5));

        // Totals are computed in `i128` and then saturated to `i64`,
        // so the large values are finite and do not panic.
        assert_eq!(metrics.budget_at_completion, i64::MAX);
        assert_eq!(metrics.earned_value, i64::MAX);
        assert_eq!(metrics.actual_cost, i64::MIN);
        assert_eq!(metrics.cost_variance, i64::MAX);
    }

    #[test]
    fn baseline_snapshots_are_immutable_after_progress_updates() {
        let mut project = project();
        let a = add_activity(&mut project, 1, "A", 5);
        let b = add_activity(&mut project, 2, "B", 3);
        add_relationship(&mut project, 1, a, b, LinkType::Fs, 0);

        // Schedule and capture baseline
        let schedule = schedule(&project).expect("schedule");
        let baseline = capture_baseline(&project, &schedule, BaselineId(1), "Baseline 1", jan(5));

        // Record baseline values for comparison
        let baseline_a = baseline.snapshot(a).expect("A snapshot");
        let baseline_b = baseline.snapshot(b).expect("B snapshot");
        let baseline_a_duration = baseline_a.baseline_duration;
        let baseline_a_start = baseline_a.baseline_start;
        let baseline_a_finish = baseline_a.baseline_finish;
        let baseline_b_duration = baseline_b.baseline_duration;
        let baseline_b_start = baseline_b.baseline_start;
        let baseline_b_finish = baseline_b.baseline_finish;

        // Apply progress updates to the project activities
        let activity_a = project.activity_mut(a).expect("activity A");
        activity_a.percent_complete = Some(5_000); // 50%
        activity_a.actual_start = Some(jan(5));
        activity_a.remaining_duration = Some(3);

        let activity_b = project.activity_mut(b).expect("activity B");
        activity_b.percent_complete = Some(0);
        activity_b.actual_start = Some(jan(12));
        activity_b.remaining_duration = Some(3);

        // Baseline snapshots must remain unchanged
        let snapshot_a = baseline.snapshot(a).expect("A snapshot after progress");
        let snapshot_b = baseline.snapshot(b).expect("B snapshot after progress");
        assert_eq!(snapshot_a.baseline_duration, baseline_a_duration);
        assert_eq!(snapshot_a.baseline_start, baseline_a_start);
        assert_eq!(snapshot_a.baseline_finish, baseline_a_finish);
        assert_eq!(snapshot_b.baseline_duration, baseline_b_duration);
        assert_eq!(snapshot_b.baseline_start, baseline_b_start);
        assert_eq!(snapshot_b.baseline_finish, baseline_b_finish);
    }

    // --- Progress-driven rescheduling -------------------------------------

    fn set_progress(
        project: &mut Project,
        id: ActivityId,
        percent: Option<i64>,
        actual_start: Option<Date>,
        actual_finish: Option<Date>,
    ) {
        let activity = project
            .activities
            .iter_mut()
            .find(|activity| activity.id == id)
            .expect("activity exists");
        activity.percent_complete = percent;
        activity.actual_start = actual_start;
        activity.actual_finish = actual_finish;
    }

    #[test]
    fn progress_state_is_derived_from_the_recorded_facts() {
        let mut activity = Activity::new(ActivityId(1), "A", 4);
        assert_eq!(
            activity_progress(&activity).state,
            ProgressState::NotStarted
        );
        assert_eq!(activity_progress(&activity).remaining_duration, 4);

        activity.percent_complete = Some(2_500);
        assert_eq!(
            activity_progress(&activity).state,
            ProgressState::InProgress
        );

        activity.percent_complete = Some(0);
        activity.actual_start = Some(jan(5));
        assert_eq!(
            activity_progress(&activity).state,
            ProgressState::InProgress
        );

        activity.actual_finish = Some(jan(9));
        let complete = activity_progress(&activity);
        assert_eq!(complete.state, ProgressState::Complete);
        assert_eq!(complete.remaining_duration, 0);

        // 100% is complete even without an actual finish.
        let mut done = Activity::new(ActivityId(2), "B", 3);
        done.percent_complete = Some(10_000);
        assert_eq!(activity_progress(&done).state, ProgressState::Complete);
        assert_eq!(activity_progress(&done).remaining_duration, 0);
    }

    #[test]
    fn remaining_duration_rounds_up_and_never_drops_to_zero_while_unfinished() {
        let mut activity = Activity::new(ActivityId(1), "A", 5);
        activity.percent_complete = Some(5_000);
        // ceil(5 * 0.5) = 3, so rounding never discards outstanding work.
        assert_eq!(activity_progress(&activity).remaining_duration, 3);

        let mut nearly_done = Activity::new(ActivityId(2), "B", 100);
        nearly_done.percent_complete = Some(9_900);
        // ceil(100 * 0.01) = 1: an unfinished activity keeps a day.
        assert_eq!(activity_progress(&nearly_done).remaining_duration, 1);

        let mut milestone = Activity::new(ActivityId(3), "M", 0);
        milestone.percent_complete = Some(0);
        milestone.actual_start = Some(jan(5));
        assert_eq!(
            activity_progress(&milestone).state,
            ProgressState::InProgress
        );
        assert_eq!(activity_progress(&milestone).remaining_duration, 0);
    }

    #[test]
    fn a_project_without_progress_matches_the_plain_schedule_at_the_start_date() {
        let mut project = project();
        let a = add_activity(&mut project, 1, "A", 2);
        let b = add_activity(&mut project, 2, "B", 3);
        add_relationship(&mut project, 1, a, b, LinkType::Fs, 0);

        let plain = schedule(&project).expect("plain schedule");
        let progressed = schedule_with_progress(&project, jan(5)).expect("progress schedule");

        assert_eq!(plain, progressed);
    }

    #[test]
    fn a_complete_activity_is_pinned_and_drives_its_successor() {
        let mut project = project();
        let a = add_activity(&mut project, 1, "A", 5);
        let b = add_activity(&mut project, 2, "B", 2);
        add_relationship(&mut project, 1, a, b, LinkType::Fs, 0);
        // A actually ran Monday..Friday, a week later than its planned start.
        set_progress(&mut project, a, Some(10_000), Some(jan(5)), Some(jan(9)));

        let schedule = schedule_with_progress(&project, jan(12)).expect("schedule");

        let a_result = result(&schedule, a);
        assert_eq!(a_result.early_start, jan(5));
        assert_eq!(a_result.early_finish, jan(9));
        assert_eq!(a_result.total_float, 0);
        assert!(a_result.critical);

        // B is driven from A's actual finish: the next working day is Monday.
        let b_result = result(&schedule, b);
        assert_eq!(b_result.early_start, jan(12));
        assert_eq!(b_result.early_finish, jan(13));
    }

    #[test]
    fn an_in_progress_activity_reschedules_its_outstanding_work_from_the_data_date() {
        let mut project = project();
        let a = add_activity(&mut project, 1, "A", 10);
        set_progress(&mut project, a, Some(5_000), Some(jan(5)), None);

        let schedule = schedule_with_progress(&project, jan(12)).expect("schedule");

        let a_result = result(&schedule, a);
        // Five working days of the ten are done; the other five run from the
        // data date (Monday) to Friday.
        assert_eq!(a_result.early_start, jan(5));
        assert_eq!(a_result.early_finish, jan(16));
        assert_eq!(schedule.project_finish, jan(16));
    }

    #[test]
    fn a_not_started_activity_is_never_scheduled_before_the_data_date() {
        let mut project = project();
        let a = add_activity(&mut project, 1, "A", 2);

        // The plan's own start is a week earlier; the data date wins.
        let schedule = schedule_with_progress(&project, jan(12)).expect("schedule");

        let a_result = result(&schedule, a);
        assert_eq!(a_result.early_start, jan(12));
        assert_eq!(a_result.early_finish, jan(13));
        assert_eq!(schedule.project_finish, jan(13));
    }

    #[test]
    fn a_successor_of_an_in_progress_activity_follows_the_outstanding_finish() {
        let mut project = project();
        let a = add_activity(&mut project, 1, "A", 10);
        let b = add_activity(&mut project, 2, "B", 2);
        add_relationship(&mut project, 1, a, b, LinkType::Fs, 0);
        set_progress(&mut project, a, Some(5_000), Some(jan(5)), None);

        let schedule = schedule_with_progress(&project, jan(12)).expect("schedule");

        // A finishes Friday the 16th; B may start the next working day.
        assert_eq!(result(&schedule, a).early_finish, jan(16));
        assert_eq!(result(&schedule, b).early_start, jan(19));
        assert_eq!(schedule.project_finish, jan(20));
    }

    #[test]
    fn a_complete_milestone_is_pinned_to_its_recorded_date() {
        let mut project = project();
        let milestone = add_activity(&mut project, 1, "M", 0);
        set_progress(
            &mut project,
            milestone,
            Some(10_000),
            Some(jan(9)),
            Some(jan(9)),
        );

        let schedule = schedule_with_progress(&project, jan(12)).expect("schedule");

        let result = result(&schedule, milestone);
        assert_eq!(result.early_start, jan(9));
        assert_eq!(result.early_finish, jan(9));
        assert_eq!(result.total_float, 0);
    }

    #[test]
    fn the_plain_schedule_still_ignores_recorded_progress() {
        // D15: the default schedule is plan-only. Recorded facts must not move
        // the dates the variance and earned-value views compare against.
        let mut project = project();
        let a = add_activity(&mut project, 1, "A", 3);
        set_progress(&mut project, a, Some(10_000), Some(jan(20)), Some(jan(22)));

        let schedule = schedule(&project).expect("schedule");
        let a_result = result(&schedule, a);

        assert_eq!(a_result.early_start, jan(5));
        assert_eq!(a_result.early_finish, jan(7));
    }

    #[test]
    fn an_empty_project_reschedules_to_its_origin() {
        let project = project();
        let schedule = schedule_with_progress(&project, jan(12)).expect("schedule");
        assert!(schedule.activities.is_empty());
        assert_eq!(schedule.project_start, jan(5));
        assert_eq!(schedule.project_finish, jan(5));
    }

    #[test]
    fn progress_rescheduling_still_rejects_a_cycle() {
        let mut project = project();
        let a = add_activity(&mut project, 1, "A", 1);
        let b = add_activity(&mut project, 2, "B", 1);
        add_relationship(&mut project, 1, a, b, LinkType::Fs, 0);
        add_relationship(&mut project, 2, b, a, LinkType::Fs, 0);

        let error = schedule_with_progress(&project, jan(12)).expect_err("cycle is rejected");
        assert!(matches!(error, SchedError::Cycle { .. }));
    }

    #[test]
    fn progress_rescheduling_is_deterministic() {
        let mut project = project();
        let a = add_activity(&mut project, 1, "A", 10);
        let b = add_activity(&mut project, 2, "B", 4);
        add_relationship(&mut project, 1, a, b, LinkType::Fs, 0);
        set_progress(&mut project, a, Some(4_000), Some(jan(5)), None);

        let first = schedule_with_progress(&project, jan(14)).expect("first");
        let second = schedule_with_progress(&project, jan(14)).expect("second");
        assert_eq!(first, second);
    }

    #[test]
    fn must_finish_on_a_weekend_rounds_back_in_progress_mode() {
        let mut project = project();
        let a = add_activity(&mut project, 1, "A", 3);
        // January 10 2026 is a Saturday. A must-finish-on is finish-typed, so
        // progress mode must round it backward in both passes exactly as the
        // plan-only schedule does: Friday January 9. A forward rounding here
        // would leave phantom float.
        constrain(&mut project, a, Constraint::MustFinishOn(jan(10)));

        let schedule = schedule_with_progress(&project, jan(5)).expect("schedule");
        let a_result = result(&schedule, a);

        assert_eq!(a_result.early_start, jan(7));
        assert_eq!(a_result.early_finish, jan(9));
        assert_eq!(a_result.late_start, jan(7));
        assert_eq!(a_result.late_finish, jan(9));
        assert_eq!(a_result.scheduled_start, jan(7));
        assert_eq!(a_result.scheduled_finish, jan(9));
        assert_eq!(a_result.total_float, 0);
        assert!(a_result.critical);
        assert_eq!(schedule.project_finish, jan(9));
    }

    #[test]
    fn must_start_on_a_weekend_rounds_forward_in_progress_mode() {
        let mut project = project();
        let a = add_activity(&mut project, 1, "A", 1);
        // January 10 2026 is a Saturday. A must-start-on is start-typed, so
        // progress mode must round it forward in both passes exactly as the
        // plan-only schedule does: Monday January 12.
        constrain(&mut project, a, Constraint::MustStartOn(jan(10)));

        let schedule = schedule_with_progress(&project, jan(5)).expect("schedule");
        let a_result = result(&schedule, a);

        assert_eq!(a_result.early_start, jan(12));
        assert_eq!(a_result.early_finish, jan(12));
        assert_eq!(a_result.late_start, jan(12));
        assert_eq!(a_result.late_finish, jan(12));
        assert_eq!(a_result.scheduled_start, jan(12));
        assert_eq!(a_result.scheduled_finish, jan(12));
        assert_eq!(a_result.total_float, 0);
        assert!(a_result.critical);
        assert_eq!(schedule.project_finish, jan(12));
    }

    #[test]
    fn a_mandatory_pin_overrides_network_logic_in_progress_mode() {
        let mut project = project();
        let a = add_activity(&mut project, 1, "A", 3);
        let b = add_activity(&mut project, 2, "B", 2);
        add_relationship(&mut project, 1, a, b, LinkType::Fs, 0);
        // Logic alone would start B on Thursday the 8th; the pin wins, exactly
        // as it does in the plan-only schedule.
        constrain(&mut project, b, Constraint::MustStartOn(jan(19)));

        let schedule = schedule_with_progress(&project, jan(5)).expect("schedule");

        assert_eq!(result(&schedule, a).early_finish, jan(7));
        let b_result = result(&schedule, b);
        assert_eq!(b_result.early_start, jan(19));
        assert_eq!(b_result.early_finish, jan(20));
        assert_eq!(b_result.late_start, jan(19));
        assert_eq!(b_result.late_finish, jan(20));
        assert_eq!(b_result.total_float, 0);
        assert!(b_result.critical);
        assert_eq!(schedule.project_finish, jan(20));
    }

    #[test]
    fn a_mandatory_pin_never_moves_recorded_actuals() {
        let mut project = project();
        // Complete work: the recorded dates are the schedule, whatever the pin
        // says.
        let done = add_activity(&mut project, 1, "Done", 3);
        constrain(&mut project, done, Constraint::MustFinishOn(jan(10)));
        set_progress(&mut project, done, Some(10_000), Some(jan(5)), Some(jan(7)));

        // In-progress work: the pin must neither pull the actual start nor
        // anchor the outstanding work away from the data date. A wrongly
        // applied backward pin would give this activity five days of float.
        let running = add_activity(&mut project, 2, "Running", 10);
        constrain(&mut project, running, Constraint::MustStartOn(jan(19)));
        set_progress(&mut project, running, Some(5_000), Some(jan(5)), None);

        let schedule = schedule_with_progress(&project, jan(12)).expect("schedule");

        let done_result = result(&schedule, done);
        assert_eq!(done_result.early_start, jan(5));
        assert_eq!(done_result.early_finish, jan(7));
        assert_eq!(done_result.total_float, 0);

        let running_result = result(&schedule, running);
        assert_eq!(running_result.early_start, jan(5));
        // Five of the ten days remain: they resume at the data date (Monday)
        // and finish on Friday.
        assert_eq!(running_result.early_finish, jan(16));
        assert_eq!(running_result.late_finish, jan(16));
        assert_eq!(running_result.total_float, 0);
        assert_eq!(schedule.project_finish, jan(16));
    }
}
