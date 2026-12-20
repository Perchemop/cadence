#!/usr/bin/env bash
#
# ponytail-audit.sh — deterministic slop/conciseness gate.
#
# Part of the mandatory pre-release gate (guide §12.1, owner directive
# 2026-12-16, D45). The ponytail principle is "delete first, stdlib wins":
# this script enforces the machine-checkable subset of that review, the parts
# that need no judgement call. Two tiers:
#
#   Zero-tolerance — any hit fails the gate:
#     - TODO/FIXME/XXX/HACK markers        unfinished work in a release tree
#     - dbg! macros                        debug leftovers
#     - commented-out code lines           deleted code belongs in git history
#
#   Budgeted — fails only when the count grows past the recorded budget:
#     - todo!()/unimplemented!() guards    placeholder behaviour (budget 5)
#     - #[allow(dead_code)] suppressions   unreachable code kept alive (budget 3)
#
# Budgets were measured against the tree of 2026-12-16 (the slice that
# introduced this gate). They are maximums and only ever move down; a PR that
# raises one must justify the added debt in its description (guide §12.1).
#
# Exit 0 = clean. Exit 1 = slop found. All output goes to the CI log.

set -euo pipefail
cd "$(git rev-parse --show-toplevel)"

FAIL=0
fail() {
    echo "::error::$*" >&2
    FAIL=1
}

# --- zero-tolerance checks --------------------------------------------------

check_zero() {
    local label="$1" pattern="$2" hits
    hits="$(git grep -nE "$pattern" -- 'crates/**/*.rs' || true)"
    if [ -n "$hits" ]; then
        echo "$hits"
        fail "ponytail: $label found — delete it or ship it"
    else
        echo "ponytail: $label — clean"
    fi
}

check_zero "TODO/FIXME/XXX/HACK markers" '\<(TODO|FIXME|XXX|HACK)\>'
check_zero "dbg! macros"                 '\<dbg!'
check_zero "commented-out code"          '^\s*//\s*(let [a-z_]+ *[:=]|fn [a-z_]+\(|pub fn |\}\);|\.clone\(\);|move \|\|?\s*\{)'

# --- budgeted checks --------------------------------------------------------

MAX_TODO_MACRO=5   # unimplemented match guards in the interchange codecs
MAX_DEAD_CODE=3    # compat shims kept for the legacy theme API

count() {
    git grep -nE "$1" -- 'crates/**/*.rs' || true | wc -l
}

budget() {
    local label="$1" pattern="$2" max="$3" n
    n="$(count "$pattern")"
    if [ "$n" -gt "$max" ]; then
        echo "::error::ponytail: $label count $n exceeds budget $max — pay the debt, do not raise the budget:" >&2
        git grep -nE "$pattern" -- 'crates/**/*.rs' >&2 || true
        fail "ponytail: budget exceeded for $label ($n > $max)"
    else
        echo "ponytail: $label — $n/$max (within budget)"
    fi
}

budget "todo!()/unimplemented!() guards" '\<(todo|unimplemented)!' "$MAX_TODO_MACRO"
budget "#[allow(dead_code)] suppressions" '\#\[allow\(dead_code\)\]' "$MAX_DEAD_CODE"

# --- verdict ----------------------------------------------------------------

if [ "$FAIL" -eq 1 ]; then
    echo "ponytail audit: FAILED" >&2
    exit 1
fi
echo "ponytail audit: PASS"