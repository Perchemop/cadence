# Ticket WBS-3 — MSPDI writer: emit WBS / OutlineNumber / OutlineLevel for every task

## Objective

Implement MSPDI export that emits `WBS`, `OutlineNumber`, and `OutlineLevel` for every task, preferring the stored `external_code` on the node and falling back to the computed dotted outline number. Follows `docs/specs/mspdi-wbs-preservation.md` §Design 4.

## Target files

- `crates/interchange/src/mspdi.rs` — writer logic for `Task/WBS`, `Task/OutlineNumber`, `Task/OutlineLevel`.
- `crates/interchange/src/mspdi.rs` — helper to compute depth and dotted path from `WbsTree`.
- `crates/interchange/tests/` — new headless export tests + round-trip tests (with WBS-2).

## Blocking dependencies

- WBS-1 merged (provides `WbsNode.external_code`, `WbsTree::add` with `external_code` parameter).
- WBS-2 merged (populates `external_code` on import).

## Acceptance criteria (CI-verifiable)

- [ ] Export emits `WBS`/`OutlineNumber`/`OutlineLevel` for every task.
- [ ] `WBS` falls back to the dotted outline number when no external code exists on the node.
- [ ] `OutlineLevel` = node depth (root = 0, level-1 = 1).
- [ ] `OutlineNumber` = dotted position path (`1.2.1`).
- [ ] Round-trip test: import→export→import preserves hierarchy depth, order, and every `WBS` string byte-identically (with WBS-2).
- [ ] All existing `cargo test --workspace` tests stay green.

## Notes

- Spec: `docs/specs/mspdi-wbs-preservation.md` §Design 4.
- The writer walks the `WbsTree` in preorder to compute depth and dotted path.
- All three elements are always emitted for every task, matching the MSPDI schema's expectations for schedulable files.