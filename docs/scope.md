# Scope

## In scope for v1 (first major release)

- Hierarchical Work Breakdown Structure (WBS)
- Activities with full dependency logic: FS / SS / FF / SF, lag and lead
- Critical Path Method engine: forward/backward pass, total float, free
  float, critical path, cycle diagnostics
- Multiple calendars (working-week patterns, exceptions, per-activity
  selection)
- Constraints (ASAP/ALAP, date constraints)
- High-performance interactive Gantt chart with activity table and
  dependency editing
- Light and dark themes, keyboard-first UX, accessible design
- Resources: dictionary, assignments, usage histograms, basic leveling
- Multiple baselines and variance analysis
- Progress updating and basic earned-value metrics (SPI/CPI)
- Persistence: SQLite native project file; open interchange JSON, CSV, and a
  simple XML format
- Printing/PDF export and basic reports
- Example projects and documentation

## Out of scope for v1

- Multi-user collaboration / concurrent editing
- Cloud sync or any hosted component
- Mobile applications (iOS/Android)
- ERP / cost-accounting system integration
- Macros, scripting, or a plugin system
- File import from proprietary formats (MS Project, P6) — export to open
  formats only; native import may come post-v1

## Explicitly deferred (candidates for post-v1)

- Web build via WASM
- Multi-OS CI matrix
- Longest-path extraction as an alternative to total-float criticality
- Resource leveling beyond the basic algorithm

## Definition of finished

Cadence is finished when a planner can build, baseline, update, analyse, exchange
and report a defensible construction programme **without another application**.
Not when the planned features exist. The completion gates are in
[`docs/future-expansion.md`](docs/future-expansion.md) (D44).

## Product boundary

**Cadence owns** programme logic, timing, resources, progress, cost consequence
and schedule evidence: activities, WBS and dependency logic; calendars,
constraints and CPM calculations; baselines, forecasts and progress; resources,
cost loading and earned value; schedule risk, float erosion and delay scenarios;
programme reports and interchange; required-by dates and the schedule
consequences of issues, variations and procurement.

**Cadence does not own** PDF markup or drawing measurement, BIM authoring or 3D
model creation, accounting or supplier payments, CRM and sales routing,
contractual interpretation, crane lift engineering, or mandatory cloud
collaboration.

**Product test:** a feature belongs in Cadence if it improves programme logic,
timing, resources, progress, cost consequence or schedule evidence. If it mainly
captures drawing evidence, sells work, renders a model, moves money or runs
another business process, it belongs elsewhere.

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

Three directions were previously approved for expansion on 2026-10-27 and are
already shipped, so they remain part of the product rather than pending scope:
the programme audit tool, the lookahead/field-planning work and the optional AI
integration. The AI direction is now off the critical path and deferred in
scope: document ingestion and AI status updates wait for the gates.
