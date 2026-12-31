#!/usr/bin/env python3
"""Every test that exists was run, by name: the parts of a suite together cover all of it.

    scripts/ci-ran.py WANT RAN...   WANT: a name per line; RAN: libtest logs, results.json of doc/site/e2e
Names each wanted test or scenario that no RAN has (skipped, ignored, filtered, in no part) and is red then.
"""

import json
import re
import sys
from pathlib import Path


def ran(path):
    text = path.read_text(errors="replace")
    if path.suffix == ".json":
        return {r["name"] for r in json.loads(text)}
    # (an ignored test says `ignored`: it did not run)
    return set(re.findall(r"^test (\S+)(?: - should panic)? \.\.\. (?:ok|FAILED)\b", text, re.M))


def main(want, logs):
    wanted = set(Path(want).read_text().split())
    if not wanted or not logs:
        sys.exit(f"::error title=did not run::{'no test is wanted by ' + want if not wanted else 'no log of a run'}")
    missing = sorted(wanted - set().union(*(ran(Path(p)) for p in logs)))
    for name in missing:
        print(f"::error title=did not run::{name}")
    print(f"{len(wanted) - len(missing)} of {len(wanted)} ran")
    sys.exit(1 if missing else 0)


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2:])
