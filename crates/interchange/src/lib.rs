//! Open project interchange formats for Cadence.
//!
//! Cadence stores projects in its own SQLite file. This crate reads and writes
//! two open, text-based formats so that a project can leave and re-enter the
//! application without a proprietary toolchain:
//!
//! * **Microsoft Project XML** (MSPDI) — the XML dialect written by
//!   Microsoft Project. See [`mspdi`].
//! * **MPX** — the older Microsoft Project Exchange record format. See
//!   [`mpx`].
//!
//! Both modules implement a documented subset of their format. Everything that
//! Cadence models — the activity list, durations, constraints, relationships
//! with lag, the resource dictionary, assignments with their per-assignment
//! units and baselines — is written and read back. Fields the dialects have no
//! Cadence mapping for (resource cost rates, custom fields, levelling results)
//! are ignored on import and omitted on export rather than silently invented.
//!
//! [`csv`] is the exception to that scope: a CSV table carries one row per
//! activity, so it exchanges the activity list, its constraints and links, and
//! its assignments, but not baselines (see the module documentation for the
//! exact column list). [`json`] is the opposite: it is Cadence's own schema, so
//! it carries everything Cadence models — including the WBS tree, named
//! calendars and activity membership — and converts nothing. [`mspdi`] carries
//! named calendars and per-activity calendar selections through standard
//! `WeekDays` and single non-recurring date-level `Exceptions`; recurring
//! exceptions are ignored. It does not carry WBS string codes or outline
//! hierarchy. MPX and CSV leave WBS and named calendars empty on
//! import. Outside the interchange family, [`schedule`] writes the
//! *derived* schedule of a project (dates, float, criticality) and [`audit`]
//! writes the derived *audit* of that schedule (programme-quality checks and
//! findings) as JSON for scripts and assistive technology; they are the only
//! documents this crate writes that carry derived results, and neither is ever
//! read back.

pub mod audit;
pub mod compare;
pub mod csv;
pub mod json;
pub mod mpx;
pub mod mspdi;
pub mod schedule;
pub mod xml;

use std::fmt;

use time::{Date, Month};

/// Errors returned by the interchange readers and writers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InterchangeError {
    /// The XML document is not well formed.
    Xml {
        /// What went wrong.
        message: String,
    },
    /// A required field is missing.
    MissingField(String),
    /// A field holds a value the format does not allow.
    InvalidField {
        /// Field path, for example `Task/ConstraintType`.
        field: String,
        /// The offending value.
        value: String,
    },
    /// The document uses a feature Cadence cannot represent.
    Unsupported(String),
    /// The project could not be scheduled while exporting.
    Schedule(String),
}

impl fmt::Display for InterchangeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Xml { message } => write!(formatter, "malformed XML: {message}"),
            Self::MissingField(field) => write!(formatter, "missing required field {field}"),
            Self::InvalidField { field, value } => {
                write!(formatter, "invalid value \"{value}\" for {field}")
            }
            Self::Unsupported(message) => write!(formatter, "unsupported document: {message}"),
            Self::Schedule(message) => write!(formatter, "project cannot be scheduled: {message}"),
        }
    }
}

impl std::error::Error for InterchangeError {}

/// Categories of data not preserved by a given interchange format on import.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LossReport {
    /// WBS codes were not preserved (format has no WBS concept).
    pub wbs_codes: bool,
    /// Named calendars were not preserved (format has no named calendar concept).
    pub named_calendars: bool,
    /// Resource cost rates were not preserved (format has no cost rate column).
    pub resource_cost_rates: bool,
    /// Per-assignment units were not preserved (format has no units column).
    pub assignment_units: bool,
    /// Baseline snapshots were not preserved (format has no baseline section).
    pub baselines: bool,
    /// Any format-specific notes.
    pub notes: Vec<String>,
}

impl LossReport {
    /// Returns true if no data was lost.
    pub fn is_empty(&self) -> bool {
        !self.wbs_codes
            && !self.named_calendars
            && !self.resource_cost_rates
            && !self.assignment_units
            && !self.baselines
            && self.notes.is_empty()
    }

    /// Returns true if any data was lost.
    pub fn has_losses(&self) -> bool {
        !self.is_empty()
    }

    /// Returns a human-readable summary of the losses.
    pub fn summarize(&self) -> String {
        if self.is_empty() {
            return "No data loss detected.".to_string();
        }
        let mut parts = Vec::new();
        if self.wbs_codes {
            parts.push("WBS codes");
        }
        if self.named_calendars {
            parts.push("named calendars");
        }
        if self.resource_cost_rates {
            parts.push("resource cost rates");
        }
        if self.assignment_units {
            parts.push("per-assignment units");
        }
        if self.baselines {
            parts.push("baselines");
        }
        let mut msg = format!("Data not preserved by this format: {}", parts.join(", "));
        for note in &self.notes {
            msg.push_str(&format!(" ({note})"));
        }
        msg
    }
}

/// Parse a calendar date written as `YYYY-MM-DD`.
pub fn parse_date(value: &str) -> Option<Date> {
    let mut parts = value.trim().split('-');
    let year = parts.next()?.parse::<i32>().ok()?;
    let month = parts.next()?.parse::<u8>().ok()?;
    let day = parts.next()?.parse::<u8>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    let month = Month::try_from(month).ok()?;
    Date::from_calendar_date(year, month, day).ok()
}

/// Parse the date part of an ISO 8601 date-time such as `2026-01-05T08:00:00`.
///
/// Microsoft Project writes local times without an offset, so only the date
/// part is significant for Cadence.
pub fn parse_date_prefix(value: &str) -> Option<Date> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("NA") {
        return None;
    }
    let date = trimmed.split('T').next().unwrap_or(trimmed).trim();
    parse_date(date)
}

/// Format a calendar date as `YYYY-MM-DD`.
pub fn format_date(date: Date) -> String {
    date.to_string()
}

/// Parse a decimal amount into minor currency units.
pub(crate) fn parse_money(text: &str) -> Option<i64> {
    let value: f64 = text.parse().ok()?;
    if !value.is_finite() {
        return None;
    }
    Some((value * 100.0).round() as i64)
}

/// Format money held in minor units as a decimal amount.
pub(crate) fn format_money(minor_units: i64) -> String {
    let value = minor_units as f64 / 100.0;
    format!("{value:.2}")
}

/// The date used when a format carries no project start date at all.
pub(crate) fn default_start_date() -> Date {
    time::OffsetDateTime::now_utc().date()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_round_trip() {
        let date = Date::from_calendar_date(2026, Month::January, 5).expect("date");
        assert_eq!(format_date(date), "2026-01-05");
        assert_eq!(parse_date("2026-01-05"), Some(date));
    }

    #[test]
    fn date_times_are_read_by_their_date_part() {
        let date = Date::from_calendar_date(2026, Month::March, 9).expect("date");
        assert_eq!(parse_date_prefix("2026-03-09T08:00:00"), Some(date));
        assert_eq!(parse_date_prefix("2026-03-09"), Some(date));
        assert_eq!(parse_date_prefix("NA"), None);
        assert_eq!(parse_date_prefix(""), None);
    }

    #[test]
    fn malformed_dates_are_rejected() {
        assert_eq!(parse_date("2026-13-01"), None);
        assert_eq!(parse_date("2026-01"), None);
        assert_eq!(parse_date("2026-01-05-01"), None);
        assert_eq!(parse_date("not a date"), None);
    }

    #[test]
    fn loss_report_is_empty_when_no_losses() {
        let report = LossReport::default();
        assert!(report.is_empty());
        assert!(!report.has_losses());
        assert_eq!(report.summarize(), "No data loss detected.");
    }

    #[test]
    fn loss_report_has_losses_when_flags_set() {
        let report = LossReport {
            wbs_codes: true,
            ..Default::default()
        };
        assert!(!report.is_empty());
        assert!(report.has_losses());
        assert!(report.summarize().contains("WBS codes"));
    }

    #[test]
    fn loss_report_summarize_lists_all_losses() {
        let report = LossReport {
            wbs_codes: true,
            named_calendars: true,
            resource_cost_rates: true,
            assignment_units: true,
            baselines: true,
            notes: vec!["custom note".to_string()],
        };
        let summary = report.summarize();
        assert!(summary.contains("WBS codes"));
        assert!(summary.contains("named calendars"));
        assert!(summary.contains("resource cost rates"));
        assert!(summary.contains("per-assignment units"));
        assert!(summary.contains("baselines"));
        assert!(summary.contains("custom note"));
    }
}
