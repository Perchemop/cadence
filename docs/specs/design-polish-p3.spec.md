# Feature Specification: P3 Design Polish — Radius Variety & Balanced Headlines

**Version:** 1.0
**Status:** Draft — pending human approval
**Target Release:** v0.25.0 (after v0.24.0 release preparation)
**Author:** Feature Forge workshop
**Date:** 2026-12-15

---

## 1. Overview

### 1.1 Problem Statement

Cadence's UI currently exhibits two design anti-patterns identified in the design audit backlog:

1. **Uniform large border-radius (Design Anti-Pattern XI.1.19)** — Every panel, button, input, and dialog uses the same soft radius, creating an indistinct "AI aesthetic" that lacks visual hierarchy and editorial intent.

2. **Unbalanced multi-line headlines (High-Quality Pattern XI.2.17)** — Window titles, view labels, and inspector headings that wrap to multiple lines leave single short words (orphans) on the last line, looking unfinished and unpolished.

### 1.2 User Value

- **Visual hierarchy**: Intentional radius variety distinguishes primary from secondary surfaces, interactive from static elements, creating a more professional, "designed" feel.
- **Typography quality**: Balanced headlines eliminate orphans, making the application feel crafted rather than generated.
- **Premium perception**: These are the final P3 items blocking a fully polished v1.0 candidate.

### 1.3 Target Users

- Construction schedulers using Cadence daily (primary)
- Project managers reviewing schedules (secondary)
- Field engineers on site (tertiary — benefits from clearer visual hierarchy)

### 1.4 Priority

**Nice-to-have (P3)** — Design polish items that don't block functionality but elevate the product to "paid application" quality per owner direction (2026-10-28: "looks and performs nothing like a paid application").

### 1.5 Scope

**In scope:**
- Radius token system redesign (mixing sharp + soft radii intentionally)
- Manual line-break review for all multi-line headlines in the UI
- Application across all three themes (Light, Dark, High Contrast)

**Out of scope:**
- New components or views
- Animation/motion changes
- Font changes (Inter + Phosphor already established)
- Layout restructuring

---

## 2. Functional Requirements (EARS Format)

### 2.1 Radius Variety

| ID | Requirement |
|----|-------------|
| FR-RV-01 | The system shall define a radius token scale with at least 4 distinct values: `radius.sharp` (0–2px), `radius.subtle` (4px), `radius.soft` (8px), `radius.rounded` (12–16px). |
| FR-RV-02 | Where a panel is a primary content surface (Table, Gantt, Resources, Audit, Lookahead, Diary, Production, Calendars, Baselines), the system shall apply `radius.subtle` or `radius.soft` to its outer container. |
| FR-RV-03 | Where a button is a primary action, the system shall apply `radius.subtle` (4px); secondary/ghost buttons shall use `radius.sharp` (0–2px) or `radius.subtle` for distinction. |
| FR-RV-04 | Where an input field or combo box appears, the system shall apply `radius.subtle` (4px) consistently. |
| FR-RV-05 | Where a dialog or popover appears, the system shall apply `radius.soft` (8px) for visual prominence over background panels. |
| FR-RV-06 | Where a tooltip or toast appears, the system shall apply `radius.subtle` (4px). |
| FR-RV-07 | Where a status badge or pill indicator appears, the system shall apply `radius.rounded` (12–16px) for full pill shape. |
| FR-RV-08 | The system shall apply the radius token system consistently across all three theme variants (Light, Dark, High Contrast). |
| FR-RV-09 | The system shall not use a single uniform radius value across all component types. |

### 2.2 Balanced Headlines

| ID | Requirement |
|----|-------------|
| FR-BH-01 | The system shall identify all multi-line headlines in the UI: window titles, view tab labels, inspector section headings, dialog titles, empty state headings, error dialog titles. |
| FR-BH-02 | Where a headline wraps to multiple lines, the system shall insert manual soft line breaks (`\n`) to avoid orphans (single short words on the last line). |
| FR-BH-03 | The system shall prefer balanced line lengths where the last line is at least 60% of the width of the longest line. |
| FR-BH-04 | The system shall apply headline balancing consistently across all three theme variants. |
| FR-BH-05 | The system shall not rely on CSS `text-wrap: balance` (not available in egui); all balancing is manual string editing. |

---

## 3. Non-Functional Requirements

| ID | Requirement |
|----|-------------|
| NFR-01 | **Visual consistency**: Radius tokens must be defined in the design token module (`cadence-ui-egui::design::tokens`) and referenced by semantic role, never hard-coded. |
| NFR-02 | **Contrast compliance**: All radius changes must pass existing WCAG AA contrast tests (4.5:1 text, 3:1 UI boundaries) in all three themes. |
| NFR-03 | **Accessibility**: Focus rings (3:1 minimum) must remain visible and correctly sized with new radius values. |
| NFR-04 | **Performance**: No measurable impact on frame render time; radius is a style property. |
| NFR-05 | **Maintainability**: Adding a new component type should require choosing from the token scale, not inventing new values. |
| NFR-06 | **Backwards compatibility**: No breaking changes to public APIs; purely visual. |

---

## 4. Acceptance Criteria (Given/When/Then)

### 4.1 Radius Variety

| Scenario | Given | When | Then |
|----------|-------|------|------|
| AC-RV-01 | The application is running in Light theme | User opens the Table view | The activity table panel has `radius.subtle` (4px) corners |
| AC-RV-02 | The application is running in Dark theme | User opens a primary action button (e.g., "New Activity") | The button has `radius.subtle` (4px) corners |
| AC-RV-03 | The application is running in High Contrast theme | User opens a secondary/ghost button (e.g., "Cancel" in dialog) | The button has `radius.sharp` (0–2px) corners |
| AC-RV-04 | The application is running | User opens an input field (e.g., activity name in inspector) | The input has `radius.subtle` (4px) corners |
| AC-RV-05 | The application is running | User opens a dialog (e.g., "New Project") | The dialog has `radius.soft` (8px) corners |
| AC-RV-06 | The application is running | User hovers a status badge (e.g., "Critical" in Audit view) | The badge has `radius.rounded` (12–16px) — full pill |
| AC-RV-07 | The application is running | User views a tooltip or toast | The tooltip/toast has `radius.subtle` (4px) corners |
| AC-RV-08 | The design token file is inspected | Reviewer reads `cadence-ui-egui/src/design/tokens.rs` | At least 4 distinct radius tokens are defined and used by semantic role |

### 4.2 Balanced Headlines

| Scenario | Given | When | Then |
|----------|-------|------|------|
| AC-BH-01 | The application is running | User views the window title with a long project name | No orphan words (single short word on last line) |
| AC-BH-02 | The application is running | User views the "Work Breakdown Structure" view tab label | The label wraps with balanced line lengths (last line ≥ 60% of longest) |
| AC-BH-03 | The application is running | User opens the Activity Inspector with a long activity name | The inspector heading has no orphans |
| AC-BH-04 | The application is running | User triggers an error dialog (e.g., "Failed to open project") | The dialog title has balanced line breaks |
| AC-BH-05 | The application is running in Dark theme | User views any multi-line headline | Balanced headlines render correctly (no theme-specific breakage) |
| AC-BH-06 | The application is running in High Contrast theme | User views any multi-line headline | Balanced headlines render correctly |

---

## 5. Error Handling

| Error Condition | Detection | Response |
|-----------------|-----------|----------|
| Radius token not defined for a component | CI grep gate (`! grep -rn 'CornerRadius::from'` outside theme module) | Build fails with clear error message |
| Headline orphan detected in review | Visual inspection / AccessKit test | Manual fix; add `\n` in string literal |
| Theme variant missing radius mapping | Contrast test failure in HC theme | Fix token mapping for that variant |
| Focus ring contrast failure with new radius | `focus_ring_meets_nontext_contrast_on_both_themes` test fails | Adjust focus ring width or radius token |

---

## 6. Implementation TODO Checklist

### 6.1 Radius Variety (Phase 1)

- [ ] **Audit**: Map all current `CornerRadius` usages in `crates/ui-egui/src/` — panels, buttons, inputs, dialogs, tooltips, badges
- [ ] **Design**: Define 4-token radius scale in `cadence-ui-egui/src/design/tokens.rs`
  - `radius.sharp` = 0–2px
  - `radius.subtle` = 4px
  - `radius.soft` = 8px
  - `radius.rounded` = 12–16px (full pill)
- [ ] **Apply**: Update panel containers (Table, Gantt, Resources, Audit, Lookahead, Diary, Production, Calendars, Baselines) → `radius.subtle` or `radius.soft`
- [ ] **Apply**: Update primary buttons → `radius.subtle`; secondary/ghost buttons → `radius.sharp`
- [ ] **Apply**: Update all input fields, combo boxes → `radius.subtle`
- [ ] **Apply**: Update dialogs, popovers → `radius.soft`
- [ ] **Apply**: Update tooltips, toasts → `radius.subtle`
- [ ] **Apply**: Update status badges, pills → `radius.rounded`
- [ ] **Verify**: Run contrast tests for all three themes (`cargo test --package cadence-ui-egui contrast`)
- [ ] **Verify**: Run AccessKit focus ring tests (`cargo test --package cadence-ui-egui a11y`)
- [ ] **Verify**: CI grep gate passes (no hard-coded radii outside theme module)

### 6.2 Balanced Headlines (Phase 2)

- [ ] **Audit**: List all multi-line headline strings in codebase (window titles, view labels, inspector headings, dialog titles, empty states, error dialogs)
- [ ] **Edit**: Add manual `\n` line breaks to eliminate orphans in each string
- [ ] **Verify**: Visual review in Light, Dark, High Contrast themes
- [ ] **Verify**: No layout overflow or clipping introduced by line breaks

### 6.3 Release Preparation

- [ ] Update `CHANGELOG.md` with Added/Changed entries
- [ ] Update `docs/design/ui-polish-audit.md` — mark S3 items closed
- [ ] Run full CI via `ci.sh run "P3 design polish: radius variety + balanced headlines"`
- [ ] Create PR from Dev account with template checklist
- [ ] Merge after green CI, tag next release

---

## 7. Dependencies & Blockers

- **v0.24.0 release must complete first** (current ROADMAP next slice)
- **Design token module** (`cadence-ui-egui/src/design/tokens.rs`) must exist and be the single source of truth
- **Contrast test infrastructure** must be functional (already in place per II.30.7.1)

---

## 8. Success Metrics

| Metric | Target |
|--------|--------|
| Radius token count | ≥ 4 distinct semantic tokens |
| Hard-coded radius occurrences | 0 (outside theme module) |
| Headline orphans | 0 across all views |
| Contrast test pass rate | 100% (all 3 themes) |
| AccessKit focus ring tests | 100% pass |
| CI green | All 4 platforms (Linux x86/ARM, macOS, Windows) |

---

## 9. References

- `docs/gaps.md` — P3 items: Radius variety, Balanced headlines
- `docs/design/ui-polish-audit.md` — Design audit backlog
- `docs/design/brand.md` — Design tokens and visual system
- Guide §II.20 (Design Anti-Patterns) — XI.1.19 "Soft corner radius"
- Guide §II.21 (High-Quality UI Patterns) — XI.2.17 "Balanced headlines"
- Guide §II.30.6 — One token source, semantic roles
- Guide §II.30.7 — Accessibility as code (contrast, focus rings)

---

## 10. Approval

**Human approval required before implementation.**

- [ ] Scope confirmed
- [ ] Priority confirmed (P3 nice-to-have)
- [ ] Token scale design approved
- [ ] Headline list approved for editing
- [ ] Target release: v0.25.0 (after v0.24.0)

**Approved by:** ________________ **Date:** ________________