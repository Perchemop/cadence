#!/usr/bin/env python3
"""Record one release's token metrics in the CI-managed ledger (guide §12.1).

Usage: update-token-ledger.py <version> <tokens> [date]

The ledger at ``docs/tokens.json`` uses the §24 / D34-D36 schema that CI
validates (see the "Token ledger consistency" step in
``.github/workflows/ci.yml``). Each entry in ``releases`` is:

    {
      "version": "<x.y.z>",
      "date": "<YYYY-MM-DD>",
      "tokens_this": <int>,
      "tokens_cumulative": <int>,
      "tokens_direct": <int>
    }

with the top-level app-reader keys ``total_tokens_since_start``,
``release_tokens``, ``release_version`` and ``current_version`` kept in
sync, plus the two-tier attribution keys ``total_tokens_direct``,
``tokens_unreleased`` and ``tokens_direct_unreleased``.

Invariant enforced (matches CI): for every release,
``tokens_cumulative == previous cumulative + tokens_this``, and
``total_tokens_since_start == last release cumulative + tokens_unreleased``.

Running this script for a version that is already present updates that entry
instead of duplicating it, then rebuilds the cumulative chain and the
markdown table so the two committed files stay mutually consistent. It is
therefore safe to re-run (idempotent), which matters when a release workflow
is retried.

``tokens_direct`` for the recorded release defaults to 0 unless the entry
already carries one; the script never invents direct-attribution numbers.
"""

from __future__ import annotations

import json
import re
import sys
from collections import OrderedDict
from datetime import date as _date
from pathlib import Path

LEDGER = Path("docs/tokens.json")
LEDGER_MD = Path("docs/tokens.md")

VERSION_RE = re.compile(r"^\d+\.\d+\.\d+$")
DATE_RE = re.compile(r"^\d{4}-\d{2}-\d{2}$")
MD_ROW_RE = re.compile(
    r"^\|\s*v(\d+\.\d+\.\d+)\s*\|\s*(\d{4}-\d{2}-\d{2})\s*\|"
    r"\s*([\d,]+)\s*\|\s*([\d,]+)\s*\|\s*([\d,]+)\s*\|\s*(.*?)\|\s*$"
)


def _version_key(version: str):
    return tuple(int(part) for part in version.split("."))


def load(path: Path = LEDGER) -> dict:
    if not path.exists():
        return {"total_tokens_since_start": 0, "releases": []}
    data = json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=OrderedDict)
    data.setdefault("total_tokens_since_start", 0)
    data.setdefault("releases", [])
    return data


def record(data: dict, version: str, tokens: int, release_date: str) -> dict:
    if not VERSION_RE.fullmatch(version):
        raise ValueError(f"version must be x.y.z, got {version!r}")
    if not DATE_RE.fullmatch(release_date):
        raise ValueError(f"date must be YYYY-MM-DD, got {release_date!r}")

    releases = [r for r in data.get("releases", []) if r.get("version") != version]
    # Preserve any existing tokens_direct for this version; never invent one.
    existing = next(
        (r for r in data.get("releases", []) if r.get("version") == version), {}
    )
    tokens_direct = existing.get("tokens_direct", 0)
    releases.append(
        OrderedDict(
            [
                ("version", version),
                ("date", release_date),
                ("tokens_this", tokens),
                ("tokens_cumulative", 0),  # rebuilt below
                ("tokens_direct", tokens_direct),
            ]
        )
    )
    releases.sort(key=lambda r: _version_key(r["version"]))

    # Rebuild the cumulative chain so CI's per-release invariant holds.
    cumulative = 0
    for rel in releases:
        cumulative += int(rel.get("tokens_this", 0))
        rel["tokens_cumulative"] = cumulative
    data["releases"] = releases

    unreleased = int(data.get("tokens_unreleased", 0))
    total = releases[-1]["tokens_cumulative"] + unreleased
    data["total_tokens_since_start"] = total

    # Two-tier direct attribution totals (D36).
    direct_sum = sum(int(r.get("tokens_direct", 0)) for r in releases)
    if "total_tokens_direct" in data:
        data["total_tokens_direct"] = direct_sum + int(
            data.get("tokens_direct_unreleased", 0)
        )

    # App-reader headline keys (guide §24 build-time release-notes reader).
    data["release_version"] = version
    data["release_tokens"] = tokens
    data["current_version"] = releases[-1]["version"]
    return data


def rebuild_markdown(data: dict, path: Path = LEDGER_MD) -> None:
    """Rewrite the §24 table rows in docs/tokens.md from the JSON releases."""
    if not path.exists():
        return
    text = path.read_text(encoding="utf-8")
    lines = text.splitlines()

    def fmt_row(rel) -> str:
        notes = rel.get("notes", "")
        return (
            f"| v{rel['version']} | {rel['date']} | {rel['tokens_this']:,} | "
            f"{rel['tokens_cumulative']:,} | {rel.get('tokens_direct', 0):,} | {notes}|"
        )

    out = []
    in_table = False
    first_row_done = False
    for line in lines:
        if line.startswith("| Version |"):
            in_table = True
            out.append(line)
            continue
        if in_table and line.startswith("|---"):
            out.append(line)
            continue
        if in_table:
            m = MD_ROW_RE.match(line)
            if m:
                if not first_row_done:
                    # Replace the first existing row with the full rebuilt table.
                    out.extend(fmt_row(r) for r in data["releases"])
                    first_row_done = True
                # Skip the remaining original rows; they are re-emitted above.
                continue
            # Non-row line ends the table (blank line, next section, etc.).
            in_table = False
            out.append(line)
            continue
        out.append(line)

    if not first_row_done:
        raise ValueError("docs/tokens.md has no §24 table rows to replace")

    path.write_text("\n".join(out) + "\n", encoding="utf-8")


def main(argv: list[str]) -> int:
    if len(argv) not in (3, 4):
        print(__doc__, file=sys.stderr)
        return 2
    version = argv[1].lstrip("v")
    try:
        tokens = int(argv[2])
    except ValueError:
        print(f"error: tokens must be an integer, got {argv[2]!r}", file=sys.stderr)
        return 2
    if tokens < 0:
        print("error: tokens must not be negative", file=sys.stderr)
        return 2
    release_date = argv[3] if len(argv) == 4 else _date.today().isoformat()

    try:
        data = record(load(), version, tokens, release_date)
    except ValueError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 2

    LEDGER.write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")
    rebuild_markdown(data)
    print(
        f"ledger: {version} ({release_date}) -> {tokens} tokens; "
        f"cumulative {data['total_tokens_since_start']}"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
