# Using Cadence

Cadence is a command-line and desktop application for Critical Path Method
scheduling. This page covers the commands, the file formats, the keyboard
map, and the report output. Design decisions behind all of it live in
[`DECISIONS.md`](../DECISIONS.md).

## Projects and the command line

A project lives in a single SQLite file (schema v4, see D9). Every command
takes the file path; with no arguments `cadence` runs a built-in demo project.

| Command | Effect |
|---|---|
| `cadence [--json]` | Run the demo project and print its schedule |
| `cadence save <file>` | Save the demo project to a project file |
| `cadence load <file> [--json]` | Load a project file and print its schedule |
| `cadence audit <file> [--json] [--status-date YYYY-MM-DD]` | Audit the programme's schedule quality |
| `cadence reschedule <file> [--json] [--status-date YYYY-MM-DD]` | Reschedule outstanding work from recorded progress |
| `cadence report <file> [out]` | Write a Markdown report (stdout if no file) |
| `cadence print <file> <out.pdf>` | Print the report as a PDF |
| `cadence version` | Show the version and the last cached update check |
| `cadence check-updates` | Ask GitHub Releases for the latest version |
| `cadence gui [file]` | Open the project in the GUI (demo if no file) |
| `cadence export-xml <in> <out>` | Microsoft Project XML (MSPDI) |
| `cadence import-xml <in> <out>` | Import MSPDI |
| `cadence export-mpx <in> <out>` | MPX |
| `cadence import-mpx <in> <out>` | Import MPX |
| `cadence export-csv <in> <out>` | CSV activity table |
| `cadence import-csv <in> <out>` | Import CSV |
| `cadence export-json <in> <out>` | Cadence JSON (lossless) |
| `cadence import-json <in> <out>` | Import Cadence JSON |

## Machine-readable output

`cadence --json` and `cadence load <file> --json` print the schedule as one
JSON document, so that scripts and assistive technology (guide section 21.5,
accessibility of tooling) never have to parse the aligned plain-text table.
The top-level `cadence` member is the document's own schema version (1), and
`kind` says which document it is:

* `kind` is `"schedule"` when the engine succeeded. `project` carries the
  name and the first and last working days; `activities` lists one entry per
  scheduled activity, in project order — `id`, `name`, `duration_days` (in
  working days; 0 is a milestone), the `scheduled`, `early` and `late`
  start/finish dates, `total_float_days` and `free_float_days` in working
  days, and a `critical` boolean; and `critical_path` lists the critical
  activity ids.
* `kind` is `"error"` when the schedule could not be computed; then
  `error.message` says what went wrong, using the same text the CLI writes
  to stderr.

stdout carries only the document, with one trailing newline; everything a
human needs goes to stderr as diagnostics of the form
`ERROR 2026-10-25T12:34:56Z cadence: <message>`. Exit codes: 0 success,
1 error, 2 usage error.

## Auditing a programme

`cadence audit <file>` runs the schedule-quality audit (research note
[`schedule-audit.md`](research/schedule-audit.md), owner-approved) over a
project file and prints one block per check: the stable check id
(`AUDIT-LOGIC`, `AUDIT-LEADS`, …), the outcome in words (`pass`, `FAIL`,
`n/a`), the measured value, the threshold, a plain sentence, and the flagged
activities or relationships, then a tally. Findings are data, not errors: the
command succeeds whenever the audit ran, even when checks fail.

* The default thresholds follow the DCMA 14-point assessment; every threshold
  is configurable in code (`cadence_core::audit::AuditConfig`), and the
  not-applicable outcome means the check could not run with the data
  available (no status date, no baseline, or no resources loaded). The
  critical-path test delays the last-finishing critical activity by 600
  working days and expects the finish to move by the same amount; the
  critical path length index measures the path plus its float against the
  most recent baseline's deadline.
* `--status-date YYYY-MM-DD` enables the date-sensitive checks (invalid
  dates, missed tasks, baseline execution index). The most recent baseline in
  the file, if any, drives the baseline checks.
* `--json` prints the same report as one machine-readable document (`kind` is
  `"audit"`) with `project`, `status_date` and one entry per check (`id`,
  `category`, `title`, `outcome`, `measured`, `threshold`, `summary`,
  `findings`). stdout carries only the document; diagnostics go to stderr.
* The GUI **Audit** view (toolbar **Audit** or `Ctrl+6`) shows the same
  report: a tally, one block per check, and the flagged activities and
  relationships; selecting an activity finding jumps to it in the table. The
  view re-runs the audit after edits, and **Run audit** applies the optional
  status date typed into the field. The audit is offline like everything else
  in Cadence.

## Rescheduling from progress

`cadence reschedule <file> [--status-date YYYY-MM-DD]` updates a live programme
from the progress recorded against it. It is the explicit progress-driven mode
that the default schedule deliberately is not (D15, D24): the ordinary
`cadence load` and the variance and earned-value views still schedule from
logic alone, so plan-versus-reality comparisons stay honest.

* The **status date** (data date) is where outstanding work is scheduled from;
  it defaults to today and is normalised forward to the next working day.
* A **complete** activity (an actual finish recorded, or 100% complete) is
  pinned to its recorded dates and drives its successors from them.
* An **in-progress** activity starts at its actual start; its outstanding work
  (the recorded duration scaled by the unfinished share, rounded up) resumes
  from the later of the actual start and the status date.
* A **not-started** activity is scheduled by logic, never before the status
  date.
* Complete work reports zero float; in-progress float is measured on the
  outstanding work. Upper-bound constraints are enforced only for work that has
  not started — a missed deadline on work already done or under way is left for
  the audit to flag, never silently overridden.
* The plain-text output is the schedule table followed by a one-line tally of
  complete / in-progress / not-started activities; `--json` prints the same
  `kind: "schedule"` document as `cadence load --json`.
* In the GUI, the **Production** view has a non-destructive **Reschedule from
  progress** preview: enter a status date, press **Preview**, and read the new
  project finish and each activity's planned-versus-rescheduled finish. Nothing
  is written to the project until you apply it (a later slice).

## Scheduling model

* Activities carry a duration in **working days** (zero denotes a milestone),
  a constraint (ASAP, ALAP, SNET, SNLT, FNET, FNLT), optional WBS node,
  optional named calendar, cost fields, and recorded progress (D15).
* Relationships are FS, SS, FF and SF with a signed lag in working days; a
  negative lag is a lead.
* The engine runs a forward and backward pass, reports early/late dates,
  total and free float, and the critical set. Cached schedule fields are
  derived data and are never persisted (D9).
* Resources have a kind (Labour, Equipment, Material), a capacity in whole
  units per working day, and an optional cost per unit per working day. An
  assignment consumes one whole unit by default and can carry its own units (a
  fraction or a multiple), so two half-unit assignments share a capacity-one
  resource; over-allocation compares committed units against capacity (D11,
  D25). Planned resource cost is `units × cost per unit × duration`, shown in
  the report when any resource carries a rate.
* Leveling greedily delays the latest-starting activity on the earliest
  over-allocated day until the schedule is feasible (D12).

## File formats

| Format | Scope | Notes |
|---|---|---|
| Project file (SQLite) | Everything, versioned | The native format; migrations in place |
| MSPDI (XML) | Activities, constraints, links, resources, assignments, baselines, named calendars, per-activity calendar selections, WBS codes and outline hierarchy | Durations convert at 8 h/day; lag is quantised to days and progress to whole percents (D14); calendars use standard `WeekDays` and non-recurring date-level `Exceptions` (working times and recurring exceptions are not modelled); WBS string codes and hierarchy are imported and exported; use JSON for lossless WBS when the file predates this feature |
| MPX | Activities, constraints, links, resources and assignments | Older Microsoft Project Exchange dialect; no money, baselines, WBS or named calendars |
| CSV | One activity per row | Links, resources and progress folded into the row; no baselines, WBS, calendars or resource kinds |
| JSON | Everything Cadence models: WBS tree, named calendars, activities, links, resources, assignments, baselines | Cadence's own schema, versioned in the document, lossless |

Money is stored in minor units and shown as decimal amounts; percentages are
basis points in the model and percentages everywhere else (D13).

## Reports

`cadence report <file>` renders a Markdown report: a schedule table with
dates, float and criticality; per-resource committed and over-allocated days;
earned-value metrics against the most recent baseline; and the baseline list.
`cadence print <file> <out.pdf>` renders the same report as a print-ready PDF
(heading and body text, wrapped and paginated over A4 pages). In the GUI,
**Save report** writes the Markdown next to the working directory,
**Print report…** opens a native save dialog for the report PDF, and
**Print Gantt…** (enabled in the Gantt view) captures the current Gantt
timeline as a single landscape A4 page in a PDF.

## Crash reports

If Cadence panics, the panic hook appends the version, operating system, panic
message and a backtrace to a local crash log in the system temporary
directory. Nothing is uploaded. On the next launch the GUI shows the log in a
**Crash report** window with an optional notes box; **Open GitHub issue** opens
a pre-filled issue in your browser, **Copy details** copies the preview, and
**Dismiss** deletes the local log. The **Report a bug…** toolbar button opens
the same window even when there is no crash log.

## Update checks

Update checks are opt-in. `cadence version` prints the running version and the
last cached answer but never reaches the network. `cadence check-updates` asks
the public GitHub Releases API for the latest release and prints whether an
update is available and where to get it. In the GUI, **Updates** opens a small
window with the same information and a **Check now** button; when a newer
release is known, the toolbar button changes to **Update available: `<version>`**
and the window links to the release page.

The check is one bounded GET request with a `Cadence/<version>` user agent. It
sends no project data, account, identifier or token. A successful answer is
cached in the system temporary directory for six hours, so repeated checks do
not hit the API, and an offline or failed check is reported in the window
without blocking the application.

## Keyboard map (GUI)

| Keys | Action |
|---|---|
| Ctrl+Z | Undo |
| Ctrl+Shift+Z or Ctrl+Y | Redo |
| Ctrl+S | Save the project |
| Ctrl+O | Open a project file |
| Ctrl+N | Create a new activity |
| Ctrl+W | Close the window (asks to save first) |
| Ctrl+1 | Activity table |
| Ctrl+2 | Gantt |
| Ctrl+3 | Resources |
| Ctrl+4 | Baselines |
| Ctrl+5 | Calendars |
| Ctrl+6 | Audit |
| Ctrl+7 | Lookahead |
| Ctrl+8 | Diary |
| Ctrl+9 | Production |
| Ctrl+D | Toggle light/dark theme |
| Ctrl+Plus / Ctrl+Minus | Zoom the Gantt timeline in or out |
| Ctrl+0 | Reset the Gantt zoom |
| Up / Down | Select the previous/next activity in the Activity table |
| Ctrl/⌘-click, Shift-click | Add one row, or a range, to the table selection |
| Escape | Drop the extra table-selection rows |
| Tab / Shift+Tab | Move focus between controls |
| Space / Enter | Activate the focused control or selectable row |
| F1 | Open the keyboard-shortcuts window |

The top bar is a menu bar (**File**, **Edit**, **View**, **Window**, **Help**)
followed by the view tabs and a tool cluster. The **View** menu switches views,
the **Window** menu holds the theme toggle and the split-Gantt switch, and the
**File** menu carries Open/Save, the report and print actions, a **Recent
files** list, and Close/Exit.

## Views

* **Table** — the sortable activity list and inspector (details, constraint,
  calendar, progress, resources, relationships). The inspector's **Add
  relationship** form creates dependency links without dragging.
* **Gantt** — timeline with bars, dependency arrows, zoom and a progress
  overlay. Drag between bars to create dependencies, or use the inspector's
  **Add relationship** form; the zoom buttons and `Ctrl+Plus` / `Ctrl+Minus`
  work without a pointer. A text summary above the chart names the activity
  and critical counts, and the Table view lists the same data as text.
* **Resources** — dictionary, capacity editing, assignments, per-day usage,
  leveling preview and apply.
* **Baselines** — capture and delete baselines, variance against the selected
  baseline, and earned-value metrics at a status date.
* **Calendars** — named calendars with working days and holidays, create /
  rename / delete, and per-activity assignment (a calendar cannot be deleted
  while an activity uses it).
* **Audit** — the schedule-quality audit: a summary tally, one block per check
  (id, outcome in words, measured value, threshold, plain sentence) and the
  flagged activities and relationships. Selecting an activity finding jumps to
  it in the table; the audit re-runs automatically after edits, and
  **Run audit** applies the optional status date.
* **Lookahead** — the rolling short-interval window over the master schedule:
  everything scheduled to work between a start date and a window length of
  two, four, six or twelve weeks, in start order, flagged in-progress or
  upcoming and critical. Selecting an entry opens the activity in the table.
  It is a view of the same schedule, never a second plan.

Reports live outside the views: `cadence report` writes Markdown and
`cadence print` writes a PDF, both from any project file.

## Assistant proposals

The assistant review panel is an optional feature that is off by default.
When enabled, it lets the user ask the configured AI provider to propose
changes to the current project. A proposal consists of up to four kinds of
changes — creating activities or relationships, or setting an activity's
duration or progress — each with a rationale explaining why the change is
suggested. No changes are applied until the user reviews and approves them
via the "Apply selected changes" button; each proposal can be discarded
instead.

To enable the assistant:
1. Open the **Assistant** view from the view tab selector (the tenth tab).
2. Configure a provider (openai, anthropic, ollama, or gemini), a model,
   and an API key (the key is stored only for the current session and never
   written to disk).
3. Enter a request describing the change you want (for example: "Add a
   critical-path activity called 'Design review' with a 2-day duration").
4. Press **Request proposal**; the assistant sends the project snapshot and
   your request to the provider off the UI thread.
5. Review the proposal in the panel that appears: each change card shows
   what would happen, its rationale, and a selection checkbox. Ticked
   changes will be applied when you press **Apply selected changes**; unticked
   changes are ignored. Pressing **Discard proposal** closes the panel
   without applying anything.
6. If a proposal is accepted, the changes are applied as ordinary undoable
   edits — the undo stack walks back change by change, so ⌘Z / Ctrl+Z
   reverses them.

Error sentences you may see:
- **"Configuration error:"** — provider or model not properly set.
- **"Proposal validation failed."** — the provider's output could not be
  parsed or did not pass project-level checks (unknown activities, blank
  names, durations > 100%, etc.).
- **"Proposal request failed:"** — the provider request could not be
  completed.

The API key is never stored on disk and must be re-entered after a restart.
The assistant is consent-gated: it is off until the user explicitly enables
it and configures a provider.

Shortcut: there is no global chord for the assistant; use the view tab
selector or the **View** menu to reach the Assistant panel.

Reports live outside the views: `cadence report` writes Markdown and
`cadence print` writes a PDF, both from any project file.

## Examples

`cargo run -p cadence-app --example bridge_report` builds the sample bridge
project, prints its report, and checks a JSON round trip.
