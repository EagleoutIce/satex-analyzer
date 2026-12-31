#!/usr/bin/env python3
"""A deployment must not make the live site worse (pages.yml `publish`): the one place that decides.

    scripts/ci-gate.py WANT BEFORE SITE RESULTS...
WANT: the scenarios to run, a name per line, `alive` after those without which the site does not work at all.
BEFORE: a folder with e2e.json and names.json.gz of the live site (missing: nothing to compare with, only a site that
does not work is stopped). SITE: the new site, whose names.json.gz build.py wrote; its e2e.json is written here.
RESULTS: results.json of doc/site/e2e. Exit 1: do not deploy. A scenario that did not run has failed; a name the live site
has and the new one lacks blocks unless its source dropped it (scripts/site_names.py) or a person who started the run named
it in $REMOVED, separated by commas.
Prints what blocks, what is red but deployed, new and better; writes `red=NAMES` to $GITHUB_OUTPUT.
"""

import gzip
import json
import os
import sys
from pathlib import Path

import site_names


def statuses(results):
    """name -> pass, flaky (failed, then passed alone), known (in known-red.json) or fail."""
    said = {"pass": "pass", "green-known": "pass", "FLAKY": "flaky", "known-red": "known"}
    return {r["name"]: said.get(r["status"], "fail") for path in results for r in json.loads(path.read_text())}


def judge(want, before, now):
    """(e2e.json of this site, what blocks it, what is red) for the wanted `(name, alive)`."""
    site = {name: now.get(name, "did not run") for name, _ in want}
    green = ("pass", "flaky")
    blocks = [f"{n}: the site does not work ({site[n]})" for n, alive in want if alive and site[n] not in green]
    if not any(alive for _, alive in want):
        blocks.append("no scenario says whether the site works")
    blocks += [f"{n}: passes on the live site, now: {s}" for n, s in site.items() if before.get(n) in green and s not in green]
    return site, blocks, [n for n, s in site.items() if s not in (*green, "known")]


def names(folder):
    path = folder / site_names.NAME
    return json.loads(gzip.decompress(path.read_bytes())) if path.is_file() else None


def on_purpose(lost, said):
    """`lost` without the names `said` lists, and those of them that were lost."""
    said = {n.strip() for n in said.split(",")} - {""}
    called = lambda name: name.split("\t")[0]
    kept = {part: left for part, names in lost.items() if (left := [n for n in names if called(n) not in said])}
    return kept, sorted({called(n) for names in lost.values() for n in names} & said)


def table(rows):
    """`| what | how many | which |`, the first twenty names of each."""
    out = ["| | n | names |", "|---|---|---|"]
    out += [f"| {what} | {len(which)} | {', '.join(which[:20])}{' …' if len(which) > 20 else ''} |".replace("\n", " ") for what, which in rows]
    return "\n".join(out)


def main():
    want, before, site_dir, *results = map(Path, sys.argv[1:])
    wanted = [(f[0], f[1:] == ["alive"]) for line in want.read_text().splitlines() if (f := line.split())]
    if not wanted:
        sys.exit("::error title=not deployed::no scenario is wanted")
    old = json.loads((before / "e2e.json").read_text()) if (before / "e2e.json").is_file() else {}
    site, blocks, red = judge(wanted, old, statuses(results))
    (site_dir / "e2e.json").write_text(json.dumps(site, sort_keys=True))
    new, live = names(site_dir), names(before)
    if new is None:
        blocks.append(f"{site_names.NAME}: the new site has none")
    lost, removed = on_purpose(site_names.gone(new, live) if new and live else {}, os.environ.get("REMOVED", ""))
    for part, missing in lost.items():
        print(f"gone from {part}:", *missing, sep="\n  ")
        blocks.append(f"{part}: {len(missing)} names of the live site are gone, {', '.join(n.split(chr(9))[0] for n in missing[:3])}")
    green = ("pass", "flaky")
    fresh = [n for n in site if n not in old]
    fresh += [f"{part}: {len(n)}" for part in (new or {}) if live and part != site_names.SOURCES
              and (n := set(new[part]) - set(live.get(part, ())))]
    text = table([("blocked by", blocks), ("red but deployed" if not blocks else "red", red), ("removed on purpose", removed), ("new", fresh),
                  ("better", [n for n, s in site.items() if s in green and old.get(n) not in (None, *green)]),
                  ("flaky", [n for n, s in site.items() if s == "flaky"])])
    print(text)
    for said in blocks:
        print(f"::error title=not deployed::{said}")
    for variable, line in (("GITHUB_STEP_SUMMARY", text), ("GITHUB_OUTPUT", f"red={' '.join(red)}")):
        if path := os.environ.get(variable):
            with open(path, "a") as f:
                f.write(line + "\n")
    sys.exit(1 if blocks else 0)


if __name__ == "__main__":
    main()
