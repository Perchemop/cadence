#!/usr/bin/env python3
"""Measure token usage for a Cadence release from the jcode session store.

Companion convention to rubric-desktop's measure-token-usage.py: release
notes must carry *measured* per-release and cumulative token usage. The
NVIDIA integrate API has no public usage/metering endpoint, so the honest
measured source is the agent runtime's own per-message usage records.

Source: ``~/.jcode/sessions/*.json`` — every assistant message carries a
``token_usage`` object. The script sums:

- per-release: messages inside the release-tag window (previous release
  publication date .. this release publication date) in the project sessions
- cumulative: all recorded messages in the project sessions

Project sessions are those whose ``id`` is listed in ``PROJECT_SESSIONS``
below (the sessions that worked on this repo). Add coordinator/worker
session ids there as the release train is staffed. Dates default to the
published timestamps of the surrounding GitHub releases and can be
overridden via CLI.

Usage:
    measure-token-usage.py <version> [--since YYYY-MM-DDTHH:MM:SSZ] [--until ...] [--sessions-dir PATH]

Prints two lines:
    per_release=<int>
    cumulative=<int>
"""

from __future__ import annotations

import argparse
import glob
import json
import os
import sys
from datetime import datetime

DEFAULT_SESSIONS_DIR = os.path.expanduser("~/.jcode/sessions")

# Sessions that worked on this repository (coordinator + swarm workers),
# identified by their cwd pointing into a cadence repo/worktree. Add new
# worker session ids here when a release is staffed by new agents.
PROJECT_SESSIONS = {
    "session_duck_1798580607080_5830855e5780afd4",
    "session_goat_1798580712189_0a2d4786c0b915b6",
    "session_jaguar_1798532010502_67c31cb160f6406c",
    "session_lion_1798582019593_428666e8a5f5b267",
    "session_nautilus_1797711273249_155d614e917a9dcd",
    "session_parrot_1798532002017_5dbf4ece7cf048d7",
    "session_rabbit_1798531977772_15bd2e375c6a4882",
    "session_tigress_1797752493876_e270e1a505e7b5f5",
    "session_deer_1798545082510_3ce11592a0069c8d",
}

# Release publication boundaries (GitHub releases, UTC). v0.37.0's end bound
# is a placeholder until that release is published: fill in the v0.37.0
# publish time (GitHub release timestamp, UTC) and run
# `measure-token-usage.py 0.37.0` for the release notes token block.
RELEASE_WINDOWS = {
    "0.37.0": ("2026-12-29T00:00:00Z", "2026-12-31T12:00:00Z"),
}


def parse_ts(s: str) -> datetime:
    return datetime.fromisoformat(s.replace("Z", "+00:00"))


def msg_tokens(tu: dict) -> int:
    return (tu.get("prompt_tokens") or tu.get("input_tokens") or 0) + (
        tu.get("output_tokens") or 0
    )


def main(argv: list[str]) -> int:
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("version")
    p.add_argument("--since")
    p.add_argument("--until")
    p.add_argument("--sessions-dir", default=DEFAULT_SESSIONS_DIR)
    args = p.parse_args(argv[1:])

    since = parse_ts(args.since) if args.since else None
    until = parse_ts(args.until) if args.until else None
    if since is None or until is None:
        window = RELEASE_WINDOWS.get(args.version)
        if window is None:
            print(
                f"error: no known release window for {args.version}; "
                "pass --since/--until",
                file=sys.stderr,
            )
            return 2
        since = since or parse_ts(window[0])
        until = until or parse_ts(window[1])

    per_release = 0
    cumulative = 0
    for path in sorted(glob.glob(os.path.join(args.sessions_dir, "*.json"))):
        try:
            with open(path, encoding="utf-8") as fh:
                data = json.load(fh)
        except Exception:
            continue
        if data.get("id") not in PROJECT_SESSIONS:
            continue
        for m in data.get("messages", []):
            if not isinstance(m, dict):
                continue
            tu = m.get("token_usage")
            if not tu:
                continue
            t = msg_tokens(tu)
            cumulative += t
            ts = m.get("timestamp")
            try:
                when = parse_ts(ts)
            except Exception:
                when = None
            if when is not None and since <= when <= until:
                per_release += t

    print(f"per_release={per_release}")
    print(f"cumulative={cumulative}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
