#!/usr/bin/env python3
"""The released versions the benchmark data has no entry for.

  python3 scripts/bench_releases.py [--check] [--changelog CHANGELOG.md] [--data doc/site/bench/data.json]

Releases older than the first measured one do not count. --check fails (exit 1) where one is missing;
without it the versions are only named. Measure one with the Bench workflow (`ref` and `version` = its tag).
"""
import argparse, json, re, sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def released(changelog):
    """(version, date) of every release heading of the changelog, newest first."""
    return re.findall(r"(?m)^## v?(\d[\w.-]*) \((\d{4}-\d\d-\d\d)\)", changelog)


def missing(changelog, data):
    """The releases since the first measured one that have no entry with runs, oldest first."""
    have = {e["version"] for e in data if e.get("runs")}
    since = min((e["date"] for e in data if e.get("runs")), default=None)
    return [v for v, date in reversed(released(changelog)) if since and date > since and v not in have]


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--check", action="store_true")
    ap.add_argument("--changelog", default=ROOT / "CHANGELOG.md")
    ap.add_argument("--data", default=ROOT / "doc/site/bench/data.json")
    a = ap.parse_args()
    lost = missing(Path(a.changelog).read_text(), json.loads(Path(a.data).read_text()))
    if lost:
        print(f"no benchmark entry for the releases {', '.join(lost)}", file=sys.stderr)
    return 1 if lost and a.check else 0


if __name__ == "__main__":
    sys.exit(main())
