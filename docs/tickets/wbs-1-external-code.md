# Ticket WBS-1 — External code on WbsNode + JSON round trip

## Objective

Add `external_code: Option<String>` to `WbsNode` (`crates/core/src/wbs.rs:28`)
with `#[serde(default)]`, thread it through `WbsTree::add` (new final
parameter, callers pass `None` for user-created nodes), normalise
empty/whitespace to `None`, and prove old-JSON compatibility.

## Target files

- `crates/core/src/wbs.rs` — struct field, `add()` signature, validation.
- `crates/core/src/model.rs` — call sites of `wbs.add(...)` (command layer).
- `crates/core/tests/` — new headless tests.
- Any `WbsTree::add` callers surfaced by grep (`crates/commands/`, `crates/ui-egui/`).

## Blocking dependencies

None (first ticket of the slice).

## Acceptance criteria (CI-verifiable)

- [ ] `WbsNode` serialises/deserialises with and without `external_code`;
      a JSON document written before this change deserialises with
      `external_code == None` (serde default test).
- [ ] `WbsTree::add` stores a non-blank code verbatim; `""` and `"   "` become
      `None`.
- [ ] All existing `cargo test --workspace` tests stay green; no call site
      left unwired (compiler-enforced by the new parameter).
- [ ] No dead code: the field is reachable from import (WBS-2) in the same
      merged stack — this ticket merges only as part of the slice branch.

## Notes

- Spec: `docs/specs/mspdi-wbs-preservation.md` §Design 1.
- Naming: guide II.28 — field name stays unprefixed inside the crate.
