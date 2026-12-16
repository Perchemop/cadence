#!/usr/bin/env python3
"""Measure token usage for a release from the local jcode session store.

Guide §6.4 / §24.1: release notes must carry *measured* per-release and
cumulative token usage. The NVIDIA integrate API has no public usage/metering
endpoint (probed 2026-12-15: /v1/usage, /v1/me/usage, /v1/billing, ... all
404), so the honest measured source is the agent runtime's own per-message
usage records.

Source: ``~/.jcode/sessions/*.json`` — every assistant message carries a
``token_usage`` object (``input_tokens``/``prompt_tokens`` + ``output_tokens``
from the provider response). This script sums:

- per-release: messages inside the release-tag window (previous release
  publication date .. this release publication date) in the project sessions
- cumulative: all recorded messages in the project sessions

Project sessions are those whose ``id`` is listed in ``PROJECT_SESSIONS``
below (the sessions that worked on this repo). Dates default to the published
timestamps of the surrounding GitHub releases and can be overridden via CLI.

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
from datetime import datetime, timezone

# Sessions that worked on this repository (coordinator + swarm workers).
# Add new worker session ids here when a release is staffed by new agents.
PROJECT_SESSIONS = {
    "session_dromedary_1797240516429_8804f2ab6b6b54a1",
    "session_hog_1797241721454_03a676c79081125d",
    "session_hare_1797319488749_4de6dddddff7da63",
    "session_vole_1797326074498_8724599955e793b2",
    "session_dragon_1797329945343_51cecfc2faa06388",
    "session_humpback_1797331201619_f8c76f59ddd0ca97",
    "session_guppy_1797364589320_66d943a53826f276",
    "session_nautilus_1797367488796_0fc3d2f1c9de6a77",
    "session_hatchling_1797367500789_3cba76194ca1862a",
}

DEFAULT_SESSIONS_DIR = os.path.expanduser("~/.jcode/sessions")

# Release publication boundaries (GitHub releases, UTC). v0.8.0 -> v0.8.1
# -> v0.8.2 -> v0.8.3 -> v0.8.4. The 0.8.4 end bound is a placeholder until
# the release is published: fill in the v0.8.4 publish time (GitHub release
# timestamp, UTC) and run `measure-token-usage.py 0.8.4` for the release
# notes token block.
RELEASE_WINDOWS = {
    "0.8.1": ("2026-12-13T12:00:07Z", "2026-12-14T11:55:03Z"),
    "0.8.2": ("2026-12-14T11:55:03Z", "2026-12-15T10:01:10Z"),
    "0.8.3": ("2026-12-15T10:01:10Z", "2026-12-15T12:18:42Z"),
    "0.8.4": ("2026-12-15T12:18:42Z", "2026-12-16T10:34:30Z"),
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
            print(f"error: no known release window for {args.version}; "
                  "pass --since/--until", file=sys.stderr)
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
