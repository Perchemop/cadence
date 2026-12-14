# Ticket WBS-4 — Persistence migration (schema v12) + UI display + docs

## Objective

1. Add `external_code` column to `wbs_nodes` table (schema v12) with migration v11→v12.
2. Update Table view and WBS panel to show `code · name` for coded nodes.
3. Update `docs/usage.md` MSPDI section, module doc in `mspdi.rs`, CAP-046 row, and gaps.md.

Follows `docs/specs/mspdi-wbs-preservation.md` §Design 6–8, §Acceptance criteria 7–11.

## Target files

- `crates/persistence/src/lib.rs` — schema v12, `ALTER TABLE wbs_nodes ADD COLUMN external_code TEXT NULL`, migration logic, save/load carry the column.
- `crates/ui-egui/src/design.rs` or view files — Table view WBS column renders `code · name` when present.
- `crates/ui-egui/src/` — WBS panel (if separate) renders external code.
- `docs/usage.md` — MSPDI section updated: WBS codes + hierarchy now carried; "use JSON for lossless WBS" caveat scoped to codes only when a file predates this feature.
- `crates/interchange/src/mspdi.rs` — module doc at line 53 rewritten to describe new behaviour (no stale limitation text).
- `docs/capability-inventory.md` — CAP-046 row updated to `implemented`.
- `docs/gaps.md` — P2 row moved to completed list with CI run ID.

## Blocking dependencies

- WBS-1 merged (model layer).
- WBS-2 merged (import populates codes).
- WBS-3 merged (export emits codes).

## Acceptance criteria (CI-verifiable)

- [ ] SQLite: v11 file migrates to v12 on load without error; v12 save/load preserves codes; `newer_schema_versions_are_rejected` still holds.
- [ ] JSON: old file without `external_code` loads (serde default); new file round-trips the code.
- [ ] Table view / WBS panel show `code · name` for coded nodes; coded import is visible in rendered evidence (Evidence CI artefact).
- [ ] `docs/usage.md` MSPDI section updated.
- [ ] Module doc in `mspdi.rs` line 53 rewritten.
- [ ] Capability inventory CAP-046 row updated; gaps.md P2 row moved to completed list with CI run ID.
- [ ] All existing `cargo test --workspace` tests stay green.

## Notes

- Spec: `docs/specs/mspdi-wbs-preservation.md` §Design 6–8, §Acceptance criteria 7–11.
- Migration: `ALTER TABLE wbs_nodes ADD COLUMN external_code TEXT NULL`; save/load carry the column both ways. Older files (v11) load with all codes `None`.
- UI integration: one display touchpoint each (Table view WBS column, WBS panel) — no new views.
- The WBS column in the Table view and the WBS tree panel render the external code in front of the node name (`A.01.03 · Piling`) when present.