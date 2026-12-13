# AGENTS.md

Guidance for AI coding agents working on **Cadence**.

This repository is built under the local build guide (`guide.md` — kept outside
the repo and never committed). Read the repository's own records first:
`ROADMAP.md`, `IMPLEMENTATION_PLAN.md`, `PROGRESS.md`,
`REQUIREMENTS_TRACEABILITY.md`, `DECISIONS.md`, `CHANGELOG.md`, `README.md`.

- **Heavy work runs in GitHub Actions only.** Never run a build, test, lint or
  any `cargo` command on this machine — not even `cargo fmt`. Verify with
  `~/.config/opencode/scripts/ci.sh run "<description>"`.
- **Git actions are authored as** `Cadence Dev <dev@example.com>`. Every path to
  `main` — a direct push where allowed, a pull-request merge commit, or a tag —
  carries that identity. Never commit, tag or merge under a personal name or
  address, and never override the identity to make a push go through.
- **Every change lands on `main`, as `Cadence Dev`.** All work must end up on the
  default branch; never leave finished work stranded on a feature or
  `opencode/*` branch. **Every push and every merge to `main` is performed as the
  `Cadence Dev` identity — including the merge commit itself.** That covers the
  branch commits, the `ci.sh` push, the pull-request actions and the merge.
  Before any push or merge, verify the *repository-local* identity
  (`git config --local user.name` must be `Cadence Dev`, `git config --local
  user.email` must be `dev@example.com`); if either is missing or wrong, set it
  in the working repository — `git config --local user.name "Cadence Dev"` and
  `git config --local user.email "dev@example.com"` — never globally, then push
  or merge. `ci.sh` asserts the identity on every action and refuses a mismatch.
  Because `main` is branch-protected — the authoritative CI checks in
  `.ci-required.txt` are required and **direct pushes are disabled** (`guide.md`
  II.25) — "landing on main" means **merging the green pull request**, not a raw
  `git push origin main`, which GitHub rejects. Do not bypass, disable or weaken
  the branch protection to force a push. Flow: branch → `ci.sh run` → CI green →
  merge the PR → confirm `main`'s checks are green. GitHub still visually
  attributes the push/merge event to the pushing account (`guide.md` II.26.7);
  that is a recorded platform limit, not a reason to skip the identity or to use
  the personal account in commit metadata.
- **Suite standards (guide §12.1, audited 2026-11-04).** This app tracks token metrics
  in `docs/tokens.json`, references the ledger in release notes, verifies signatures
  + `SHA256SUMS.txt` before auto-update, shows version subtly in the bottom-right
  corner with a standard Release Notes popup, and refreshes README screenshots
  at v1.0 and every major release. The shared `crates/update-check` is a pinned git
  submodule.
- Suggested subagents live in `.opencode/agents/`; the `orchestrator` plans and
  delegates, and never edits code itself.

## Completion mandate (mandatory)

Every agent in this repository works **each slice and each step through to
overall completion of the application**, not to a convenient stopping point.

- The queue is the repository's own records: `ROADMAP.md`,
  `IMPLEMENTATION_PLAN.md`, `PROGRESS.md`, `REQUIREMENTS_TRACEABILITY.md`. If an
  in-scope item is unfinished, the work is unfinished.
- Do not pause between slices to ask whether to continue. Continue.
- Never present a summary as though the work were finished while items remain.
- The application is complete only when the quality gates pass (guide Part I §9,
  the §2.5 per-release legal checklist, and CI green on the default branch).

## Recommended Agent Skills

Load these Hermes skills autonomously when their triggers match:

| Skill | Trigger |
|---|---|
| `ci-verified-development` | cargo blocked locally — verify via `ci.sh` only, never run cargo locally |
| `surgical-patch` | Bug fix, small behavior change — narrowest layer, regression proof |
| `systematic-debugging` | Hard bug, performance regression — 4-phase root cause |
| `tdd` / `test-driven-development` | TDD, red-green-refactor, test-first |
| `test-audit` | Audit test suite — find low-value/duplicate tests |
| `review` | Review a diff, branch, or PR |
| `scope-creep-check` | Before opening/merging any PR |
| `verify-and-stop` | Prove work meets acceptance against real artifact |
| `ponytail` | Delete-first minimal-diff coding |
| `principle-fix-root-causes` | Debugging — trace symptom to root cause |
| `principle-prove-it-works` | Verify against real artifact |
| `principle-laziness-protocol` | Refactoring — bias toward deletion, smallest change |
| `principle-subtract-before-you-add` | Sequencing — remove dead code first |
| `principle-test-behavior-not-implementation` | Writing tests — assert user-visible behavior |

## Questions and user input — always via the question tool

If you need a decision, clarification, or input from the owner, **present it
with the `question` tool**. Never bury a question in prose, never assume an
answer, and never stall silently.

Ask only when genuinely blocked (an unconfirmed destructive action, two
readings of the requirement that imply different implementations, or a fact
that exists nowhere in the repo or the docs). Offer concrete options with a
recommendation first, then act on the answer and carry on.
