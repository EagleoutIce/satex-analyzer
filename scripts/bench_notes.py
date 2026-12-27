#!/usr/bin/env python3
"""What a release's benchmark entries show against the release before: relative figures only.

  python3 scripts/bench_notes.py VERSION [--data doc/site/bench/data.json] [--compile doc/site/bench/compile.json]
        [--line] [--changelog CHANGELOG.md]

Prints a markdown section for the release notes. --line prints the one changelog line instead;
--changelog also writes that line into VERSION's section (once: a line already there is replaced).
Analysis figures compare the documents both entries measured and both ran to the end (geometric
mean of the ratios). Compile figures are `satex compile` against latexmk on the same machine.
"""
import argparse, json, math, re
from pathlib import Path

BANNER = "**Measured.**"


def geomean(xs):
    xs = [x for x in xs if x and x > 0]
    return math.exp(sum(map(math.log, xs)) / len(xs)) if xs else None


def entry(data, version):
    entries = json.loads(Path(data).read_text()) if Path(data).exists() else []
    now = next((e for e in entries if e["version"] == version), None)
    older = [e for e in entries if e["version"] not in (version, "unreleased") and now and e["date"] <= now["date"]]
    return now, max(older, key=lambda e: e["date"], default=None)


def change(ratio, less, more):
    """`ratio` new/old as words: `23% less CPU`, `1.4× more memory`."""
    if ratio is None or abs(ratio - 1) < 0.02:
        return None
    if ratio < 1:
        return f"{round((1 - ratio) * 100)}% {less}"
    return f"{ratio:.1f}× {more}" if ratio >= 1.5 else f"{round((ratio - 1) * 100)}% {more}"


def analysis(data, version):
    now, old = entry(data, version)
    if not now or not old:
        return None, []
    before = {(r["doc"], r["kernel"]): r for r in old["runs"] if r.get("end")}
    both = [(before[(r["doc"], r["kernel"])], r) for r in now["runs"] if r.get("end") and (r["doc"], r["kernel"]) in before]
    ends = lambda e: sum(1 for r in e["runs"] if r.get("end"))
    # times measured another way are not compared: 0.2.10 and older ran with satex's token counters on
    timed = both if now.get("timing") == old.get("timing") else []
    facts = [change(geomean([n["cpu"] / o["cpu"] for o, n in timed if o.get("cpu")]), "less CPU", "more CPU"),
             change(geomean([n["peak"] / o["peak"] for o, n in both if o.get("peak")]), "less memory", "more memory")]
    reached = ends(now) - ends(old)
    if reached:
        facts.append(f"{abs(reached)} {'more' if reached > 0 else 'fewer'} documents finish")
    return old["version"], [f for f in facts if f]


def compiled(data, version):
    """The edit build, what a writer waits for: against latexmk, and against the release before."""
    now, old = entry(data, version)
    edit = now and now["summary"]["speedup"].get("edit")
    if not edit:
        return []
    facts = [f"edits build {edit:.1f}× as fast as with latexmk"]
    was = old and old["summary"]["speedup"].get("edit")
    moved = was and change(was / edit, "less time", "more time")
    return facts + ([f"{moved} than {old['version']}"] if moved else [])


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("version")
    ap.add_argument("--data", default="doc/site/bench/data.json")
    ap.add_argument("--compile", default="doc/site/bench/compile.json")
    ap.add_argument("--line", action="store_true")
    ap.add_argument("--changelog")
    a = ap.parse_args()
    version = a.version.lstrip("v")
    since, facts = analysis(a.data, version)
    builds = compiled(a.compile, version)
    if not facts and not builds:
        return
    head = f"Against {since}: " if since and facts else ""
    line = f"- `perf` {BANNER} {head}{', '.join(facts + builds)}."
    if a.changelog:
        text = Path(a.changelog).read_text()
        at = re.search(rf"^## v?{re.escape(version)}\b.*$", text, re.M)
        if at:
            end = re.search(r"^## ", text[at.end():], re.M)
            body = text[at.end(): at.end() + end.start()] if end else text[at.end():]
            body = re.sub(rf"^- `perf` {re.escape(BANNER)}.*\n", "", body, flags=re.M)
            body = re.sub(r"^\n", f"\n{line}\n", body, count=1)
            Path(a.changelog).write_text(text[: at.end()] + body + (text[at.end() + end.start():] if end else ""))
    if a.line or a.changelog:
        print(line)
        return
    print("## Benchmarks\n")
    if facts:
        print(f"Analysis against {since}: {', '.join(facts)}.\n")
    if builds:
        print(f"`satex compile`: {', '.join(builds)}.\n")
    print("Full figures: the Benchmarks page of the site.")


if __name__ == "__main__":
    main()
