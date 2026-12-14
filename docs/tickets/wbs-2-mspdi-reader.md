# Ticket WBS-2 — MSPDI reader: hierarchy from OutlineLevel + WBS code storage

## Objective

Implement MSPDI import that rebuilds the WBS hierarchy from `OutlineLevel` and stores each task's `WBS` string as `external_code` on the corresponding `WbsNode`. Follows `docs/specs/mspdi-wbs-preservation.md` §Design 2–3, 5.

## Target files

- `crates/interchange/src/mspdi.rs` — reader logic for `Task/WBS`, `Task/OutlineLevel`, hierarchy construction.
- `crates/interchange/src/mspdi.rs` — `unsupported_wbs_does_not_create_dangling_references` test becomes the round-trip base.
- `crates/interchange/tests/` — new headless import tests.
- `crates/core/src/wbs.rs` — helper to build tree from level-ordered nodes (if needed).

## Blocking dependencies

- WBS-1 merged (provides `WbsNode.external_code`, `WbsTree::add` with `external_code` parameter).

## Acceptance criteria (CI-verifiable)

- [ ] Import of a file whose tasks carry `WBS A.01.03` + `OutlineLevel 2` yields a two-level tree with the code stored on the level-2 node (headless test in `crates/interchange`).
- [ ] Import→export→import preserves hierarchy depth, order, and every `WBS` string byte-identically (round-trip test — export uses WBS-3, but import alone can test against a hand-written fixture that includes expected tree).
- [ ] Tasks without `OutlineLevel` import flat at level 1 and schedule.
- [ ] A level jump (1 → 3) clamps to child-of-level-1; no phantom parents, no panic, file still loads.
- [ ] `Task/OutlineNumber` is ignored on read (derivable from hierarchy); no trust of malformed values.
- [ ] An imported parent level (a task that has children) is both a summary task and a WBS node — no synthetic nodes created; node names come from `Task/Name`.
- [ ] All existing `cargo test --workspace` tests stay green.

## Notes

- Spec: `docs/specs/mspdi-wbs-preservation.md` §Design 2–3, 5.
- The reader groups tasks by `OutlineLevel` (1-based). Level N → child of most recent level N-1; level 1 → root.
- Code validation: empty/whitespace → `None`; no uniqueness constraint.
- Test fixture: hand-written MSPDI XML with named calendars, WBS codes, OutlineLevel, and a level-jump case.