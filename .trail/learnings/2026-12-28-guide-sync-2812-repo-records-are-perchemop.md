---
title: "guide-sync-2812: repo records are the working record when the guide status is stale"
author: Perchemop
date: 2026-12-28
branch: bookkeeping/v034-progress-record
id: l-48587813
scope: repo
status: active
src: agent
touches:
  - AGENTS.md
  - opencode.json
  - opencode.jsonc
  - deny.toml
  - crates/ui-egui/src/lib.rs
  - docs/next-steps.md
  - docs/inspiration.md
---

## Decided

- game-guide.md 28/12 update reviewed in full (1198 lines, design v6 unchanged); deltas applied to repo records: runtime is OpenCode (owner switched back from jcode 27/12, guide §Runtime); AGENTS.md status section now reflects the recorded Q7 greybox approval and steps 1–2 complete; eight reel inspiration notes recorded at capability level in docs/inspiration.md.
- The guide file itself is owner-owned: its stale "No build approved" Status line is flagged with proposed replacement text in DECISIONS.md 2026-12-28; agents never edit the guide.
- Trail adoption completed for the OpenCode runtime: AGENTS.md trail block + opencode.json (trail MCP) committed; per-user/generated trail artefacts stay ignored (.git/info/exclude, .trail/.gitignore).

## Tried and ruled out

- (nothing new this session)

## Watch out

- Subagent follow-up via the sessionID parameter arrives truncated as "ses" (error: "Subagent session not found: ses"). Spawn a fresh subagent with full context in the prompt instead of following up.
- Trail indexes bash only: `trail skeleton scripts/domain/movement.gd` returns "no definitions indexed"; use read + file:line citations for Godot code.
