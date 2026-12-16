# Vision

## In one paragraph

Cadence is a free, offline scheduling application for construction and
capital-project work. It does what professional scheduling tools do — work
breakdown structures, dependency logic, critical-path calculations, resources,
calendars, baselines and earned value — without a subscription, without an
account, and without sending your project anywhere. It exists so that a
planner whose employer will not buy or host a commercial tool can still produce
a defensible schedule, on a laptop, with a file they own.

## Who it is for

- Planners and project-controls engineers on construction and capital projects.
- Small consultancies and site teams with no enterprise scheduling licence.
- Anyone who must keep project data on their own machine.

## What makes it different

- **Genuinely offline.** No telemetry, no account, no network call in the
  scheduling, persistence, reporting or interchange paths.
- **Open file formats.** Files are documented and readable: a versioned SQLite
  project file, MSPDI (Microsoft Project XML) and MPX import/export, plus
  Markdown and PDF reports. Nothing is locked behind a proprietary reader.
- **Original and open source.** A clean-room implementation under MIT OR
  Apache-2.0, so it can be audited, extended and embedded.

## Goals

1. A complete, correct CPM engine: full precedence logic (FS/SS/FF/SF with
   lag), constraints, calendars, float and critical path.
2. A usable desktop UI for that engine: activity table, Gantt, resources,
   baselines, calendars.
3. Interchange and reporting that a project controls team can actually send to
   someone else.
4. Honest behaviour: the schedule never invents data, and every limitation is
   documented.

## Non-goals

Explicitly *not* planned, so that "no" stays impersonal (see
[`GOVERNANCE.md`](GOVERNANCE.md)):

- Cloud collaboration, multi-user editing, or a hosted service.
- Mobile or web clients.
- Enterprise resource planning, cost accounting or procurement.
- Oracles, solvers, or optimising (rather than greedy) resource leveling.
- Macros, scripting or a plugin SDK.
- Reading or writing proprietary/project-file formats that require reverse
  engineering — see the clean-room rule in [`CONTRIBUTING.md`](CONTRIBUTING.md).

## Product boundary

Cadence owns programme logic, timing, resources, progress, cost consequence and
schedule evidence (D44, [`docs/future-expansion.md`](docs/future-expansion.md)):

- Activities, WBS and dependency logic
- Calendars, constraints and CPM calculations
- Baselines, forecasts and progress
- Resources, cost loading and earned value
- Schedule risk, float erosion and delay scenarios
- Programme reports and interchange
- Required-by dates and schedule consequences of issues, variations and
  procurement

Cadence does not own PDF markup or drawing measurement, BIM authoring or 3D
model creation, accounting or supplier payments, CRM and sales routing,
contractual interpretation, crane lift engineering, or mandatory cloud
collaboration.

**Product test:** a feature belongs in Cadence if it improves programme logic,
timing, resources, progress, cost consequence or schedule evidence. If it mainly
captures drawing evidence, sells work, renders a model, moves money or runs
another business process, it belongs elsewhere.

## Definition of finished

Cadence is finished when a planner can build, baseline, update, analyse, exchange
and report a defensible construction programme **without another application**.
Not when the planned features exist. The thirteen completion gates behind that
sentence — scheduling correctness, baseline integrity, progress workflow,
resources and earned value, interchange trust, project integrity, performance,
accessibility, packaging, documentation, quality, real use and standalone value
— are listed in [`docs/future-expansion.md`](docs/future-expansion.md).

## Future expansion (deferred, recorded 2026-12-16)

The owner decided on 2026-12-16 (D44) to finish Cadence as a standalone offline
scheduling application first. Rubric integration, enterprise connectors and AI
automation are **not** built into the core until the completion gates are met.
The options are recorded so current architecture decisions do not block them,
not as current development scope.

After the gates, in the owner's recommended order:

1. External references and evidence links (C1)
2. Location, zone and element mapping (C2)
3. Programme visualisation and 4D export (C3)
4. RFI, variation and defect schedule impact (C4)
5. Site diary and progress actuals (C5)
6. Procurement, purchase orders and delivery risk (C6)
7. Steel, crane and logistics sequencing (C7)
8. Tender programme support (C8)
9. Quote support and freight load planning as separate modules (C9, C10)
10. Optional enterprise connectors (C11) and the Rubric integration bundle

Selection is by user demand and maintenance capacity, not by that list.

The optional AI assistant remains off by default and never on the critical path.
It may draft diary text or propose actuals, but it cannot change logic,
durations, dates, baselines, progress or costs without explicit planner
approval, and Cadence stays fully useful with AI disabled.

## Roadmap

[`ROADMAP.md`](ROADMAP.md) is the living plan: stage labels, feature breadth,
ready-for-work markers and semver milestones. This document states intent;
the roadmap states current readiness, and the roadmap wins on detail.

## How to grow into leadership, and how decisions are made

See [`GOVERNANCE.md`](GOVERNANCE.md).

## Open questions recorded for the maintainer

These are deliberately unresolved, because only the human owner can settle
them:

| # | Question | Why it matters |
|---|---|---|
| N1 | **Name conflict.** "Cadence" is also the name of a large EDA company (Cadence Design Systems), and the word appears in other software. Has the name been checked against the [WIPO Global Brand Database](http://www.wipo.int/branddb/en/) and package registries? | A later takedown request is expensive; a rename later is worse |
| N2 | **Canonical home URL and handles.** Which domain/handle is the single canonical home for the project (GitHub Pages or otherwise)? | Marketing and update-check endpoints need one stable URL |
| N3 | **Employer / IP policy.** Has the maintainer's employer policy been checked for rights over this work (third-party material, trade secrets, patents, trademarks, data, AI-model terms, SBOM obligations)? | The answer decides whether the work can be licensed and published as it stands; recorded in [`docs/assumptions-and-questions.md`](docs/assumptions-and-questions.md) |
| N4 | **Admin bus factor.** At least two admins with multi-factor authentication are wanted, for least privilege and continuity. Is there a second trusted admin? | Losing sole access loses the project |
| N5 | **MFA and account security.** Is multi-factor authentication enabled on the owner account and any account with write access? | Account takeover of a maintainer is the highest-impact attack on a project; it can put malware into a release |
