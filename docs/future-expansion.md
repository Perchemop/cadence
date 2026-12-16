# Future Expansion Report

**Prepared:** 16 December 2026
**Status:** Owner decision, binding on planning. Recorded as D44 in
[`DECISIONS.md`](../DECISIONS.md).

## Decision

Finish Cadence as a standalone offline construction scheduling application
first. Do not build Rubric integration, enterprise connectors or AI automation
into the core until Cadence is complete, stable and useful without them.

Future expansion options are recorded here so current architecture decisions do
not block them, **not** as current development scope.

## Current base

Cadence already provides:

- Offline pure-Rust construction scheduling
- Work breakdown structure
- Dependency logic and a from-scratch Critical Path Method engine
- Interactive Gantt chart
- Resources and calendars
- Baselines
- Earned-value metrics
- Versioned SQLite project file
- MSPDI and MPX import/export
- CSV and lossless JSON interchange
- Markdown and PDF reports
- Command-line operation
- No account, telemetry or network requirement in core scheduling,
  persistence, reporting or interchange paths

## Definition of fully finished

Cadence should not be considered finished merely because planned features
exist. It is finished when **a planner can build, baseline, update, analyse,
exchange and report a defensible construction programme without another
application**.

## Completion gates

| Gate | What must be true |
|---|---|
| **Scheduling correctness** | CPM forward/backward pass, float, critical path, constraints, calendars, lags, leads and dependency types are tested against known schedules and edge cases. |
| **Baseline integrity** | Baselines are immutable snapshots. Progress and forecast changes never rewrite baseline history. |
| **Progress workflow** | Actual starts, actual finishes, remaining duration, percent complete, data date and out-of-sequence progress behave predictably. |
| **Resources and earned value** | Resource allocation, calendars, cost loading and earned-value calculations are reconciled against worked examples. |
| **Interchange trust** | MSPDI, MPX, CSV and lossless JSON round trips preserve the fields Cadence claims to preserve and report any loss clearly. |
| **Project integrity** | SQLite schema migrations, backup, recovery and corrupt-file handling are tested. |
| **Performance** | Large programmes remain responsive on modest hardware, on supported low-powered laptops. |
| **Accessibility** | Keyboard operation, themes, contrast, focus order and screen-reader behaviour meet the project's stated commitments as far as the platform allows. |
| **Packaging** | Supported platform builds install and run cleanly, with checksums and release documentation. |
| **Documentation** | User guide, scheduling method, file formats, interchange limits, privacy behaviour and contributor instructions are current. |
| **Quality** | Formatting, linting, unit tests, integration tests and release checks pass. Known defects are triaged and release blockers are closed. |
| **Real use** | At least one complete construction programme has been built, baselined, updated and reported end to end, with issues found fed back into the product. |
| **Standalone value** | Cadence remains fully useful with no Rubric, no AI provider, no account and no network connection. |

Only after these gates are met should the expansion options below be
prioritised for implementation.

## Product boundary

### Cadence owns

- Activities, WBS and dependency logic
- Calendars, constraints and CPM calculations
- Baselines, forecasts and progress
- Resources, cost loading and earned value
- Schedule risk, float erosion and delay scenarios
- Programme reports and interchange
- Required-by dates and schedule consequences of issues, variations and
  procurement

### Cadence does not own

- PDF markup or drawing measurement
- BIM authoring or 3D model creation
- Accounting, supplier payments or payroll
- CRM, lead generation or sales routing
- Contractual interpretation or legal claim advice
- Crane lift engineering or safety certification
- Mandatory cloud collaboration

## Future expansion options

The following are options after Cadence is finished. They are not commitments
and should be selected by user demand and maintenance capacity.

### C1 — External references and evidence links

**Purpose:** let an activity point to the document, RFI, variation, defect or
diary entry that explains it, without importing another app's whole workflow.

**Possible scope:**

- Generic external reference records: type, UUID, label, source, document,
  revision and page where relevant
- Activity inspector showing linked evidence and blockers
- Broken-reference and superseded-revision warnings
- CSV/JSON import and export of references
- Reports for blocked activities, overdue information and unassessed variations

**Acceptance if built:**

- Importing references never changes logic, durations, dates or costs
- References remain readable if the source application is unavailable
- Removing a reference does not alter schedule history

**Priority:** highest expansion option because it is small and foundational.

### C2 — Location, zone and element mapping

**Purpose:** connect activities to physical parts of the job.

**Possible scope:**

- Location hierarchy: project, building, level, zone, room/unit and element
- Trade and responsible-party tags
- Many-to-many activity-to-location and activity-to-element mapping
- Bulk mapping tools and templates
- Coverage checks for unmapped activities, empty locations and duplicate mappings
- Progress by floor, room, unit, zone and trade
- Out-of-sequence warnings by location

This mapping is the valuable asset behind programme-to-3D. A viewer without
reliable mapping is only a presentation trick.

**Priority:** high.

### C3 — Programme visualisation and 4D export

**Purpose:** show who is where, what is next and what is out of order.

**Possible scope:**

- Daily or weekly lookahead snapshots
- Current, next-period ghost, late, blocked and complete states
- Trade colours supported by labels or patterns, not colour alone
- Floor, zone and unit filters
- Static image and PDF sequence export for meetings and tenders
- Open 4D export containing activity dates, status, locations, elements and trade
- Optional lightweight viewer later if it can consume the export without making
  Cadence depend on BIM authoring

Tender visual mode should use baseline dates, name the programme revision and
state that the visual is illustrative.

**Priority:** high after location mapping.

### C4 — RFI, variation and defect schedule impact

**Purpose:** assess time impact without corrupting the baseline.

**Possible scope:**

- Issue and variation registers created in Cadence or imported from files
- Affected activities, required-by dates and responsible parties
- Fragnet builder in a scenario copy
- Comparison of baseline, current forecast and impact scenario
- Finish-date, critical-path, float-erosion and milestone movement reporting
- Approval state separate from calculation state
- Extension-of-time evidence pack with instruction dates, diary links, affected
  activities, scenario results and assumptions
- Defect rectification activities and due dates

**Guardrail:** an approved variation does not rewrite history. Baseline,
forecast and claim scenario remain separate.

**Priority:** high for construction project management.

### C5 — Site diary and progress actuals

**Purpose:** turn daily site records into reliable progress and delay evidence.

**Possible scope:**

- Diary import from CSV, Markdown, structured JSON or reviewed voice transcript
- Labour, plant, weather, deliveries, visitors, work completed and delay causes
- Proposed actual starts, finishes and percent complete for planner review
- Progress update wizard comparing diary claims with the current forecast
- Weather-delay flags linked to calendar exceptions only after approval
- Photo and document evidence references
- Weekly progress report by area, trade and critical path

AI may draft diary text or propose actuals. It must not post progress directly.

**Priority:** medium-high.

### C6 — Procurement, purchase orders and delivery risk

**Purpose:** connect required-on-site dates to ordering and delivery risk.

**Possible scope:**

- Procurement register linked to activities, cost accounts and suppliers
- Lead-time chain for approval, manufacture, delivery, inspection and
  installation readiness
- Required order date calculated from need date and user-entered lead times
- Purchase-order reference and status import from CSV or an ERP adapter
- Delivery booking, laydown location and unloading constraints
- Late-delivery impact scenario
- Pack dimensions, mass, stackability, crushability and drop order for later
  freight planning

Cadence tracks timing, commitment state and schedule risk. The ERP or
accounting system remains the financial record.

**Priority:** medium-high, especially for long-lead construction items.

### C7 — Steel, crane and logistics sequencing

**Purpose:** test erection and site-stage sequences before work starts.

**Possible scope:**

- Lift activities with element, mass, crane, pick/set locations and
  exclusion-zone references
- Sequence checks for supporting work, access, crane stage, delivery arrival and
  exclusion-zone clearance
- Crane relocation and site-logistics stage activities
- Resource conflict views for crane, hoist, loading zone and key trades
- Out-of-sequence warnings with reasons

Engineering checks such as crane capacity, ground bearing and lift design
remain outside Cadence unless separately engineered and validated.

**Priority:** medium.

### C8 — Tender programme support

**Purpose:** build a defensible tender programme from checked obligations and
constraints.

**Possible scope:**

- Import milestones, access dates, working hours, long-lead items and programme
  obligations from structured files
- Draft activity and constraint creation for planner review
- Tender baseline snapshot
- Programme narrative report covering logic, calendars, resources, float and key
  risks
- Visual sequence export tied to the tender programme revision

Cadence should not silently convert extracted tender text into logic or
durations. The planner remains responsible.

**Priority:** medium.

### C9 — Quote and cost support

**Purpose:** support pricing from quantities, resources and programme duration
without prematurely building a full estimating suite.

**Possible scope after procurement and evidence links are proven:

- Rate-library import with unit, source and date
- Quantity and rate lines linked to activities
- Labour and plant cost from resource-loaded activities
- Preliminaries driven by programme duration and site-stage dates
- Exclusions, allowances and unresolved items carried into the quote
- Scenario comparison when duration or sequence changes

If this grows into full estimating, split it into a separate application or
module.

**Priority:** low-medium. Commercial rules expand scope quickly.

### C10 — Freight load planning module

**Purpose:** plan truck loads by drop sequence, height, mass and crushability.

This should be a separate module or application, not Cadence core. It could
consume:

- Delivery activities
- Purchase-order items
- Pack dimensions and mass
- Stackability and crushability
- Vehicle limits
- Drop order and site access constraints

Cadence supplies timing and delivery need. The freight module owns packing
optimisation and load plans.

**Priority:** low for Cadence; potentially valuable as a separate product.

### C11 — Optional enterprise connectors and automation

Possible adapters after file exchange is proven:

- Aconex for RFIs, defects, documents and transmittals
- Microsoft Business Central for purchase orders, suppliers, commitments and
  actual costs
- Office 365 for controlled file exchange and report delivery
- Improved Primavera or MS Project interchange where user demand proves a gap
- Scheduled command-line workflows for validation, reports and connector dry-runs

Each connector needs preview, field mapping, idempotency, retry limits, audit
events, error reporting and disconnect. No connector runs in the background by
default.

**Priority:** low until standalone workflows and file exports are mature.

## Future Rubric integration option

Rubric integration is a later expansion, not a reason to delay finishing
Cadence.

If both applications are finished and integration is approved, Cadence could
import a versioned bundle containing:

- Project identity
- Document and revision references
- Markup and evidence references
- Checked quantities
- RFI, clash, defect and variation records
- Location or zone tags
- Attachments with SHA-256 hashes
- Proposal and approval provenance

Cadence could return activity references, required-by dates, blocked status,
forecast dates and progress-by-area states for display in Rubric.

**Rules if built:**

- Import is preview-first
- UUIDs identify shared records
- Conflicts are shown, not resolved by timestamp alone
- Importing an issue never changes logic, duration or dates automatically
- Planner-approved patches are recorded separately from imported evidence
- Both apps remain fully usable without the other

## AI governance for any future AI option

- AI is optional: local model, user-supplied key or enterprise provider
- The user previews schedule data, documents and metadata before anything leaves
  the machine
- Provider, model, template version, input hashes and output are recorded
- Structured output must validate before display
- Confidence means model confidence, not truth
- AI proposals may suggest mappings, diary actuals, risk flags or fragnets
- AI cannot change logic, durations, dates, baselines, progress or costs without
  explicit planner approval
- Evaluation uses completed programmes with known outcomes and measures false
  warnings, missed risks, mapping accuracy and planner time saved
- Cadence remains fully useful with AI disabled

## Security and privacy

- No telemetry, account or background network activity in the core
- Connector credentials stay in the operating-system keyring
- Export preview warns about rates, margins, claim material, personal details
  and commercially sensitive fields
- Redaction profiles may be added for client, subcontractor, tender and internal
  issue
- Import validation covers malformed files, duplicate UUIDs, unsupported schema
  versions, oversized attachments and unsafe paths
- Issued exports include a SHA-256 manifest where practical

## Testing required before expansion

Before adding major expansion options, Cadence should have:

- CPM and calendar tests against known schedules
- Baseline immutability tests
- Progress and data-date tests
- Resource and earned-value worked examples
- MSPDI, MPX, CSV and JSON round-trip tests
- SQLite migration, backup and recovery tests
- Large-programme performance tests
- Accessibility checks
- Packaging tests on supported platforms
- Regression tests for every fixed scheduling or data-loss defect

Expansion features then add their own tests. For example, impact scenarios must
not alter the baseline, and imported evidence must not alter logic or dates.

## Risks

| Risk | Control |
|---|---|
| Scope creep: Cadence becomes a construction ERP. | Control through the product boundary. |
| False AI confidence: polished visuals or fluent risk text hide wrong logic. | Control with evidence, assumptions and planner approval. |
| Mapping burden: activity-to-element mapping takes time. | Control with bulk tools, templates and proposals. |
| Baseline corruption: claims and variations rewrite history. | Control with immutable baselines and scenario copies. |
| Connector fragility: enterprise APIs and permissions change. | Control with file exchange first and isolated adapters. |
| Commercial sensitivity: rates, margins and claim strategy leak through exports. | Control with preview and redaction. |
| Performance: large programmes slow modest hardware. | Control with indexing, incremental calculation where safe and performance budgets. |
| Legal overclaim: delay analysis is mistaken for legal advice. | Label method, assumptions and planner responsibility. |

## Recommended order after Cadence is finished

1. External references and evidence links
2. Location, zone and element mapping
3. Progress by area and lookahead visualisation
4. RFI, variation and defect impact scenarios
5. Site diary actuals
6. Procurement and delivery risk
7. Steel, crane and logistics sequencing
8. Tender programme support and visual export
9. Optional AI proposal layer where deterministic tools are insufficient
10. Aconex and Business Central adapters
11. Rubric integration bundle
12. Quote support or freight planning as separate modules if demand proves them

## Explicit non-goals

- Lead generation, CRM or sales routing
- PDF markup or drawing measurement
- BIM authoring or photorealistic rendering
- Full accounting, payroll or ERP replacement
- Real-time multi-user cloud editing
- Automatic contractual interpretation or legal claim advice
- Crane lift engineering or safety certification
- AI-only scheduling, progress posting or delay assessment
- Mandatory accounts, subscriptions, telemetry or hosted storage

## Product test

A feature belongs in Cadence if it improves programme logic, timing, resources,
progress, cost consequence or schedule evidence.

If it mainly captures drawing evidence, sells work, renders a model, moves
money or runs another business process, it belongs elsewhere.
