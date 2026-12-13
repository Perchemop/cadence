# Spec — MSPDI WBS string codes and outline hierarchy preservation

Roadmap item: P2 gap in `docs/gaps.md` ("MSPDI WBS string codes and hierarchy",
CAP-046). Closes the limitation recorded in `crates/interchange/src/mspdi.rs`
module docs ("`Task/WBS`, `Task/OutlineNumber` and `Task/OutlineLevel` are
ignored") and the PR #226/#227 review finding that numeric mapping discarded
valid codes such as `A.01.03`.

## Goal (client language)

When you open a Microsoft Project XML file, Cadence today throws away the
outline structure and the WBS codes: every task lands flat in one list and a
code like `A.01.03` is dropped. After this slice the import rebuilds the
indentation hierarchy exactly as the source file had it, keeps each task's
WBS code string attached to the right node, and writes both back on export so
a Cadence → MSPDI → Cadence round trip no longer loses structure.

## Current model (verified in the tree)

- `WbsNode { id, name, parent: Option<WbsId>, children: Vec<WbsId> }`
  (`crates/core/src/wbs.rs:28`) — no place for an external code string.
- `WbsTree` enforces one root, no cycles/orphans; deletion rules in D7.
- `Activity.wbs: Option<WbsId>` links an activity to a node.
- MSPDI reader assigns every task `wbs: None`; the tree stays at root only
  (`crates/interchange/src/mspdi.rs:53`, test
  `unsupported_wbs_does_not_create_dangling_references` at line 951).
- MSPDI writer emits no `WBS`/`OutlineNumber`/`OutlineLevel` for tasks.
- Persistence schema v11 (`crates/persistence/src/lib.rs:30`); `wbs_nodes`
  table has `id, name, parent_id, preorder` (line 67-74).
- JSON interchange is serde-based; format versioned (v4+).

## Design

1. **External code on the node.** `WbsNode` gains
   `external_code: Option<String>` with `#[serde(default)]`, so old JSON
   files deserialise unchanged. Validation: empty/whitespace codes are
   normalised to `None`; no uniqueness constraint (codes come from foreign
   tools and may legitimately repeat or be absent).
2. **Hierarchy from `OutlineLevel`.** The reader groups tasks by
   `OutlineLevel` (1-based). A task at level *N* becomes a child of the most
   recently seen task at level *N-1*; level-1 tasks hang off the root. A task
   without `OutlineLevel` is treated as level 1 (matches MSPDI behaviour for
   hand-written files). A level jump deeper than +1 (e.g. level 1 followed by
   level 3) clamps to parent+1 rather than inventing phantom parents.
   `Task/OutlineNumber` is ignored on read: it is derivable from the
   hierarchy, and trusting it would let a malformed file fight the levels.
3. **Code storage.** `Task/WBS` is stored verbatim as `external_code` on the
   task's node. A `WBS` value equal to the generated outline number (e.g.
   `1.2` where the hierarchy already yields `1.2`) is still stored — the
   writer prefers the stored code, so round trips are byte-stable.
4. **Writer.** For each exported task: `OutlineLevel` = node depth
   (root = 0, level-1 = 1), `OutlineNumber` = dotted position path (`1.2.1`),
   `WBS` = `external_code` when present, otherwise the same dotted path. All
   three elements are always emitted for every task, matching the MSPDI
   schema's expectations for schedulable files.
5. **Node naming.** An imported parent level (a task that has children) is
   both a summary task and a WBS node — Cadence's model already allows an
   activity to sit on a node that has children, so no synthetic nodes are
   created. Node names come from `Task/Name`.
6. **Persistence (schema v12).** `wbs_nodes` gains `external_code TEXT NULL`.
   Migration v11→v12 is `ALTER TABLE wbs_nodes ADD COLUMN external_code
   TEXT NULL`; save/load carry the column both ways. Older files (v11) load
   with all codes `None`.
7. **Integration (no dead data).** The WBS column in the Table view and the
   WBS tree panel render the external code in front of the node name
   (`A.01.03 · Piling`) when present, via the existing cell/text builders —
   one display touchpoint each, no new view.
8. **Commands.** No new user command in this slice: codes arrive via import
   and are preserved by save/load. Editing a code is a separate, later slice
   if a client asks; nothing here ships an unusable stub.

## Interface contracts

- `WbsNode.external_code: Option<String>` (serde default `None`).
- `WbsTree::add` grows an `external_code: Option<String>` parameter; the
  command layer passes `None` for user-created nodes.
- MSPDI round trip: import then export preserves, for every task, its
  `OutlineLevel`, its dotted `OutlineNumber`, and a byte-identical `WBS`
  string when the source had one.
- JSON round trip: `external_code` survives save/load on every format
  version from this change forward; files written before it load with
  `external_code = None`.
- SQLite: v11 files open read-only-equivalent (no code loss on load), v12 is
  the new floor; `SCHEMA_VERSION = 12`.

## Non-goals

- Editing external codes from the UI (later slice if requested).
- Mapping external codes onto Cadence's own generated numbering — both live
  side by side; no rewriting of `A.01.03` into `1.2.3`.
- MPX/CSV carrying codes (their formats have no equivalent field; documented
  as-is).
- Resource/assignment cost rates and custom fields — still ignored by the
  MSPDI reader.

## Acceptance criteria

- [ ] Import of a file whose tasks carry `WBS A.01.03` + `OutlineLevel 2`
      yields a two-level tree with the code stored on the level-2 node
      (headless test in `crates/interchange`).
- [ ] Import→export→import preserves hierarchy depth, order, and every
      `WBS` string byte-identically (round-trip test).
- [ ] Tasks without `OutlineLevel` import flat at level 1 and schedule.
- [ ] A level jump (1 → 3) clamps to child-of-level-1; no phantom parents,
      no panic, file still loads.
- [ ] Export emits `WBS`/`OutlineNumber`/`OutlineLevel` for every task;
      `WBS` falls back to the dotted path when no external code exists.
- [ ] JSON: old file without `external_code` loads (serde default); new
      file round-trips the code.
- [ ] SQLite: v11 file migrates to v12 on load without error; v12 save/load
      preserves codes; `newer_schema_versions_are_rejected` still holds.
- [ ] Table view / WBS panel show `code · name` for coded nodes; coded
      import is visible in rendered evidence.
- [ ] `docs/usage.md` MSPDI section updated: WBS codes + hierarchy now
      carried; the "use JSON for lossless WBS" caveat is scoped to codes
      only when a file predates this feature.
- [ ] Module doc in `mspdi.rs` line 53 rewritten to describe the new
      behaviour (no stale limitation text).
- [ ] Capability inventory CAP-046 row updated; gaps.md P2 row moved to the
      completed list with CI run ID.
