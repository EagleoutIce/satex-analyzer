#!/usr/bin/env python3
"""Compares a random sample of the database's verdicts with what the real engines do: does the main file of a
package load, as its page says. No verdict comes from these runs.

    verdicts.py PACK [--sample N] [--seed N] [--seconds N]

PACK is a pack of `texdb.py pack`, or one JSON file of `{name: page}`. No program that a package asks for is run."""

import argparse
import json
import random
import re
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from pkgdb.loaders import document, headed
from pkgdb.pack import unpack

PROGRAMS = ("pdflatex", "lualatex", "xelatex")
AGREEMENT = 0.95  # the share of agreeing verdicts below which a warning is printed
ERROR = re.compile(r"^(! .*|.*:\d+: .*)$", re.M)


def pages_of(pack):
    """`{name: page}`."""
    if pack.is_file():
        return json.loads(pack.read_text(encoding="utf-8"))
    return unpack(pack)["pages"]


def verdicts(pages):
    """`(name, file, program, loads, preamble)` of each main file for which a page says `ok` or that it does not."""
    for name, page in sorted(pages.items()):
        main = page.get("main") or ""
        said = (page.get("own") or {}).get(main, {}).get("engines") or {}
        if not main.endswith((".sty", ".cls")):
            continue
        for program in PROGRAMS:
            if (kind := str(said.get(program, "")).split(":")[0]) in ("ok", "error", "fails"):
                yield name, main, program, kind == "ok", (page.get("via") or {}).get(main)
                break


def sample(found, size, seed):
    """Half of it packages said to load, half said not to, as far as there are both, in turns."""
    draw = random.Random(seed)
    parts = [[v for v in found if v[3] == loads] for loads in (True, False)]
    for part in parts:
        draw.shuffle(part)
    turns = [v for pair in zip(*parts) for v in pair]
    rest = [v for part in parts for v in part[min(map(len, parts)) :]]
    return (turns + rest)[:size]


def tried(folder, verdict, limit):
    """`(whether the engine loads it, its first error)`, None where the run says neither."""
    name, main, program, _, preamble = verdict
    text = f"{headed(preamble)}\n\\begin{{document}}\nx\n\\end{{document}}\n" if preamble else document(main)
    (folder / "v.tex").write_text(text, encoding="utf-8")
    (folder / "v.log").unlink(missing_ok=True)
    try:
        subprocess.run(
            [program, "-no-shell-escape", "-interaction=nonstopmode", "v.tex"],
            cwd=folder,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            timeout=limit,
        )
        log = (folder / "v.log").read_text(encoding="utf-8", errors="replace")
    except (subprocess.TimeoutExpired, OSError):
        return None
    error = ERROR.search(log)
    return not error, error[0][:120] if error else ""


def compare(found, seconds, run=tried):
    """`(compared, differences)` within `seconds`."""
    end, compared, differences = time.monotonic() + seconds, 0, []
    with tempfile.TemporaryDirectory() as tmp:
        for at, verdict in enumerate(found):
            left = end - time.monotonic()
            if left < 1:
                break
            folder = Path(tmp) / str(at)
            folder.mkdir()
            if (got := run(folder, verdict, min(left, 30))) is None:
                continue
            compared += 1
            if got[0] != verdict[3]:
                differences.append((verdict, got))
            shutil.rmtree(folder, ignore_errors=True)
    return compared, differences


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("pack", type=Path)
    ap.add_argument("--sample", type=int, default=200, help="verdicts to compare at most")
    ap.add_argument("--seed", type=int, default=7)
    ap.add_argument("--seconds", type=float, default=60, help="begin no run after this long")
    ap.add_argument("--at-least", type=float, default=AGREEMENT, help="warn where a smaller share agrees")
    args = ap.parse_args(argv)
    if not args.pack.exists():
        sys.exit(f"{args.pack}: no pack")
    found = list(verdicts(pages_of(args.pack)))
    compared, differences = compare(sample(found, args.sample, args.seed), args.seconds)
    if not compared:
        sys.exit(f"{args.pack}: no verdict could be compared")
    agree = compared - len(differences)
    print(f"{agree} of {compared} verdicts agree with the engines, of {len(found)} in the pack")
    if agree < args.at_least * compared:
        # GitHub shows this form as a warning of the run, which goes on
        print(f"::warning::only {agree / compared:.0%} of the verdicts agree, {args.at_least:.0%} expected", file=sys.stderr)
    for (name, file, program, loads, _), (_, error) in differences:
        said = "loads" if loads else "does not load"
        print(f"{name} ({file}, {program}): the page says it {said}, the engine says {error or 'it loads'}")


if __name__ == "__main__":
    main()
