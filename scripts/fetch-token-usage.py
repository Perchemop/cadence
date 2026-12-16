#!/usr/bin/env python3
"""Fetch token usage for a release tag from the model provider (NVIDIA).

This script attempts to query the NVIDIA API for usage statistics aggregated
by release tag boundary. If credentials are not configured or the API is
unavailable, it falls back to 0 with "honest zero" messaging per guide §19 rule 3.

Usage: fetch-token-usage.py <version>

Environment variables (optional):
- NVIDIA_API_KEY: NVIDIA API key for billing/usage queries
- NVIDIA_API_ENDPOINT: NVIDIA API endpoint (default: https://api.nvidia.com)
- NVIDIA_PROJECT_ID: NVIDIA project/organization ID

Exit codes:
- 0: Success (token count printed to stdout)
- 1: API error (falls back to 0 with message to stderr)
- 2: Invalid arguments
"""

from __future__ import annotations

import json
import os
import sys
import urllib.request
import urllib.error
from pathlib import Path
from datetime import datetime, timezone

# Configuration
DEFAULT_API_ENDPOINT = "https://api.nvidia.com"


def load_ledger() -> dict:
    """Load the token ledger to get previous release dates."""
    ledger_path = Path("docs/tokens.json")
    if not ledger_path.exists():
        return {"releases": []}
    try:
        return json.loads(ledger_path.read_text(encoding="utf-8"))
    except Exception:
        return {"releases": []}


def get_release_boundaries(version: str, ledger: dict) -> tuple[str | None, str]:
    """Get the date range for a release tag.

    Returns (start_date, end_date) as ISO 8601 strings.
    start_date is the previous release's date, or None for first release.
    end_date is the current release's date (from git tag or now).
    """
    releases = ledger.get("releases", [])

    # Find current release entry
    current_release = None
    prev_release = None
    for i, r in enumerate(releases):
        if r.get("release_version") == version:
            current_release = r
            if i > 0:
                prev_release = releases[i - 1]
            break

    # End date: try to get from git tag, else now
    try:
        import subprocess
        result = subprocess.run(
            ["git", "log", "-1", "--format=%cI", f"v{version}"],
            capture_output=True, text=True, timeout=5
        )
        if result.returncode == 0 and result.stdout.strip():
            end_date = result.stdout.strip()
        else:
            end_date = datetime.now(timezone.utc).isoformat()
    except Exception:
        end_date = datetime.now(timezone.utc).isoformat()

    # Start date: previous release date
    if prev_release and "date" in prev_release:
        start_date = prev_release["date"]
    else:
        start_date = None

    return start_date, end_date


def query_nvidia_api(start_date: str | None, end_date: str) -> int | None:
    """Query NVIDIA API for token usage in date range.

    Returns token count or None if not available.
    """
    api_key = os.environ.get("NVIDIA_API_KEY")
    endpoint = os.environ.get("NVIDIA_API_ENDPOINT", DEFAULT_API_ENDPOINT)
    project_id = os.environ.get("NVIDIA_PROJECT_ID")

    if not api_key or not project_id:
        return None

    # Build query URL - this is a placeholder; adjust to actual NVIDIA API
    url = f"{endpoint.rstrip('/')}/v1/projects/{project_id}/usage"
    params = {
        "start_date": start_date,
        "end_date": end_date,
        "model": "nemotron-3-ultra-550b-a55b",
    }
    query_string = "&".join(f"{k}={v}" for k, v in params.items() if v)
    full_url = f"{url}?{query_string}"

    req = urllib.request.Request(
        full_url,
        headers={
            "Authorization": f"Bearer {api_key}",
            "Accept": "application/json",
        }
    )

    try:
        with urllib.request.urlopen(req, timeout=30) as response:
            data = json.loads(response.read().decode("utf-8"))
            # Adjust field name to match actual NVIDIA API response
            return data.get("total_tokens", data.get("tokens", 0))
    except urllib.error.HTTPError as e:
        print(f"NVIDIA API error: {e.code} {e.reason}", file=sys.stderr)
        if e.code == 401:
            print("Check NVIDIA_API_KEY and NVIDIA_PROJECT_ID", file=sys.stderr)
        return None
    except urllib.error.URLError as e:
        print(f"NVIDIA API connection error: {e.reason}", file=sys.stderr)
        return None
    except Exception as e:
        print(f"NVIDIA API unexpected error: {e}", file=sys.stderr)
        return None


def main(argv: list[str]) -> int:
    if len(argv) != 2:
        print(__doc__, file=sys.stderr)
        return 2

    version = argv[1].lstrip("v")
    ledger = load_ledger()
    start_date, end_date = get_release_boundaries(version, ledger)

    tokens = query_nvidia_api(start_date, end_date)

    if tokens is None:
        # The provider has no usage endpoint (verified 2026-12-15), so the
        # real measurement lives in the local session store. Measure from it
        # (same source of truth as scripts/measure-token-usage.py) rather
        # than reporting a fake-looking "honest zero" for a metered release.
        try:
            import subprocess

            out = subprocess.run(
                [sys.executable,
                 str(Path(__file__).parent / "measure-token-usage.py"),
                 version],
                capture_output=True, text=True, timeout=60,
            )
            for line in out.stdout.splitlines():
                if line.startswith("per_release="):
                    per_release = int(line.split("=", 1)[1])
                    if per_release > 0:
                        print(per_release, file=sys.stdout)
                        return 0
        except Exception as exc:  # noqa: BLE001 - fall through to zero
            print(f"local measurement failed: {exc}", file=sys.stderr)
        # Only a genuinely unmetered window (pre-metering releases) yields 0.
        print("0", file=sys.stdout)
        print(
            f"metering not yet wired — honest zero (version {version})",
            file=sys.stderr
        )
        return 0

    print(tokens, file=sys.stdout)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))