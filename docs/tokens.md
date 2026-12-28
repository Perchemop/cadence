# Token usage ledger

Measured record of model-token consumption for Cadence development
(guide §24). Measured-only rule: every number below comes from the
local OpenCode usage records — never estimated, never invented.

- **Data source:** the local OpenCode session store (SQLite, typically
  `~/.local/share/opencode/opencode.db`), read by
  `scripts/token-ledger.py`. The script reads only numeric usage
  columns and path/timestamp/ID metadata; it never reads message
  content.
- **Attribution (two tiers, D36).** *Tier A — direct:* sessions whose
  own directory is this repository's checkout, a `cadence-*` sibling
  worktree, or a directory the store's `worktree` table lists for
  this repository — the strict path-attributable floor, shown in the
  Direct (Tier A) column. *Tier A+B — orchestration-inclusive:*
  Tier A plus every ancestor session (the orchestrators that spawned
  direct sessions) and every descendant session (further subagents),
  transitively over the store's parent links. Release rows and
  `total_tokens_since_start` report the Tier A+B headline; the
  Direct (Tier A) column reports the strict subset.
- **Tier S (operator-asserted seeds).** Sessions launched from the
  home directory carry the home project in the store, so recent
  Cadence work is invisible to path attribution. The operator
  asserts specific session IDs via ``--seed``; they join Tier A
  and pull in their descendants (never their ancestors — those
  may be unrelated multi-repo work). Their measured mass is
  reported as ``tokens_operator_seeded``; the strict Direct (Tier
  A) column stays path-attributable only. Selection rule and the
  invoking command are recorded in PROGRESS.md.
- **Known caveat (conservative over-attribution).** An orchestrator
  session that worked across multiple repositories attributes wholly
  to Cadence under the ancestor rule — the store records no
  per-repository split inside a single session. Tier A+B therefore
  leans high; the direct column is the strict lower bound. Both are
  measured figures; nothing is estimated or interpolated.
- **Privacy.** The script opens the store read-only and touches only
  numeric usage columns and opaque path/ID/timestamp metadata
  (including the parent links used for attribution); message and
  part tables, message JSON and session titles are never read.
- **Regenerate:** run `python3 scripts/token-ledger.py --seed ID...`
  before tagging a release (seed IDs per the PROGRESS.md record);
  it rewrites this file and `docs/tokens.json` together.

| Version | Date | Tokens this release | Tokens cumulative | Direct (Tier A) | Notes |
|---------|------|--------------------:|------------------:|----------------:|-------|
| v0.1.0 | 2026-10-24 | 11,802 | 11,802 | 11,802 | |
| v0.1.1 | 2026-10-24 | 7,070 | 18,872 | 7,070 | |
| v0.3.0 | 2026-10-28 | 1,125,404,657 | 1,125,423,529 | 13,333 | |
| v0.8.0 | 2026-11-01 | 0 | 1,125,423,529 | 0 | |
| v0.9.0 | 2026-11-02 | 3,479,360 | 1,128,902,889 | 3,479,360 | |
| v0.10.0 | 2026-11-02 | 0 | 1,128,902,889 | 0 | |
| v0.11.0 | 2026-11-06 | 579,494,770 | 1,708,397,659 | 0 | |
| v0.12.0 | 2026-11-07 | 0 | 1,708,397,659 | 0 | |
| v0.12.1 | 2026-11-07 | 0 | 1,708,397,659 | 0 | |
| v0.13.0 | 2026-11-15 | 3,279,251 | 1,711,676,910 | 3,279,251 | |
| v0.14.0 | 2026-11-16 | 0 | 1,711,676,910 | 0 | |
| v0.15.0 | 2026-11-19 | 0 | 1,711,676,910 | 0 | |
| v0.16.0 | 2026-11-20 | 0 | 1,711,676,910 | 0 | |
| v0.16.1 | 2026-11-20 | 0 | 1,711,676,910 | 0 | |
| v0.16.2 | 2026-11-20 | 0 | 1,711,676,910 | 0 | |
| v0.17.0 | 2026-11-21 | 0 | 1,711,676,910 | 0 | |
| v0.17.1 | 2026-11-21 | 0 | 1,711,676,910 | 0 | |
| v0.18.1 | 2026-11-24 | 0 | 1,711,676,910 | 0 | |
| v0.18.2 | 2026-11-25 | 0 | 1,711,676,910 | 0 | |
| v0.18.3 | 2026-11-25 | 0 | 1,711,676,910 | 0 | |
| v0.19.0 | 2026-11-28 | 0 | 1,711,676,910 | 0 | |
| v0.20.0 | 2026-11-30 | 0 | 1,711,676,910 | 0 | |
| v0.21.0 | 2026-12-02 | 0 | 1,711,676,910 | 0 | |
| v0.22.0 | 2026-12-13 | 0 | 1,711,676,910 | 0 | |
| v0.23.0 | 2026-12-15 | 0 | 1,711,676,910 | 0 | |
| v0.24.0 | 2026-12-15 | 0 | 1,711,676,910 | 0 | |
| v0.28.0 | 2026-12-19 | 0 | 1,711,676,910 | 0 | |
| v0.29.0 | 2026-12-19 | 0 | 1,711,676,910 | 0 | |
| v0.30.0 | 2026-12-20 | 0 | 1,711,676,910 | 0 | |
| v0.31.0 | 2026-12-20 | 17,386,780 | 1,729,063,690 | 0 | |
| v0.32.0 | 2026-12-21 | 9,884,430 | 1,738,948,120 | 0 | |
| v0.33.0 | 2026-12-22 | 144,966,103 | 1,883,914,223 | 0 | |
| v0.34.0 | 2026-12-27 | 231,907,590 | 2,115,821,813 | 0 | |
| v0.35.0 | 2026-12-28 | 95,564,110 | 2,211,385,923 | 0 | |
| v0.36.0 | 2026-12-28 | 6,720,899 | 2,218,106,822 | 0 | |
