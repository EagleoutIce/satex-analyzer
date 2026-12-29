"""Numbers and comparisons over all packages."""

import collections
from pathlib import Path

from .package_pages import users_of
from .schema import PROGRAMS
from .tlpdb import ranked
from .tree import own_files


def bins(values):
    """Values relative to the median, counted below each upper bound."""
    bounds = (0.25, 0.5, 0.75, 1, 1.5, 2, 4, 8, 16)
    out = [[b, 0] for b in bounds] + [[None, 0]]
    for v in values:
        next(o for o in out if o[0] is None or v <= o[0])[1] += 1
    return out


def by_year(pages, years):
    """Per release, over the packages run in it: how many load, and how many raise an error in every engine tried. The
    rest raise one in pdfLaTeX and wait for the other engines. And the names of the bad ones."""
    out, bad = [None] * len(years), {}
    for i, y in enumerate(years):
        if ran := [n for n, p in pages.items() if y in p["ran"]]:
            said = {n: pages[n]["works"][str(y)] == "ok" for n in ran if str(y) in pages[n]["works"]}
            bad[str(y)] = sorted(n for n, ok in said.items() if not ok)
            out[i] = {"ok": sum(said.values()), "bad": len(bad[str(y)]), "packages": len(ran)}
            if y == years[-1] and all("lintAll" in pages[n] for n in ran):
                out[i]["findings"] = sum(pages[n]["lintAll"] for n in ran)
    return out, bad


def change_of(t):
    """What a package's update did to those who call it: a command went, else one is called otherwise, else all is
    new."""
    return next((k for k, of in (("lost", "gone"), ("altered", "sig"), ("grew", "new")) if t[of]), None)


COMMON = 50  # packages a plot over several releases stands on at least


def common(pages, years):
    """Numbers over several releases that all stand on the same packages, so that a difference is none of the choice,
    and the names of the packages behind each."""
    ran, out, names = {n: set(p["ran"]) for n, p in pages.items()}, {}, {}
    tried = sorted(set().union(*ran.values()) & set(years))
    same, kept = set(pages), []
    for y in reversed(tried):
        # a release only just begun would take most packages from the others
        if len(left := {n for n in same if y in ran[n]}) >= max(COMMON, len(same) / 2 if len(kept) > 1 else 0):
            same, kept = left, [y, *kept]
    if len(kept) > 1:
        said = {str(y): {n: pages[n]["works"].get(str(y)) for n in same} for y in kept}
        names |= {
            "loads": same,
            "bad": {y: [n for n, w in of.items() if w not in (None, "ok")] for y, of in said.items()},
            "open": {y: [n for n, w in of.items() if w is None] for y, of in said.items()},
        }
        out["loads"] = {
            "packages": len(same),
            "years": kept,
            "ok": [len(same) - len(names["bad"][y]) - len(names["open"][y]) for y in said],
            "bad": [len(names["bad"][y]) for y in said],
        }
    same, kept = set(pages), []
    for a, b in reversed([*zip(tried, tried[1:])]):
        if len(left := {n for n in same if pages[n]["tls"].get(str(a), {}).get("to") == b}) < max(
            COMMON, len(same) / 2 if kept else 0
        ):
            break
        same, kept = left, [(a, b), *kept]
    if len(kept) > 1:
        out["changes"] = {"packages": len(same), "pairs": []}
        names |= {
            "changes": same,
            "changed": {str(b): [n for n in same if change_of(pages[n]["tls"][str(a)])] for a, b in kept},
        }
        for a, b in kept:
            of = [pages[n]["tls"][str(a)] for n in same]
            did = collections.Counter(map(change_of, of))
            out["changes"]["pairs"].append(
                {
                    "from": a,
                    "to": b,
                    **{k: did[k] for k in ("lost", "altered", "grew")},
                    "gone": sum(len(t["gone"]) for t in of),
                    "added": sum(len(t["new"]) for t in of),
                }
            )
    return out, names


def defined_on(page, name):
    """The command `name` as `page` shows it, None where it does not."""
    return next((c for k in ("cmds", "changed") for c in page.get(k, ()) if c["n"] == name), None)


def place_of(page, command):
    """`[path, line]` of the definition of a [`defined_on`] command, None where the runs name none."""
    if not command or "f" not in command:
        return None
    return [page["files"][command["f"]], command.get("l")]


def nature(name, page, other):
    """How the definitions of a name in two packages stand to each other, by what the runs of both show: they are the
    `same` or it `differs`. `wraps`: one of the two loads the other, and their definitions were not compared: it may wrap the
    other's or replace it (bookmark and hyperref's `\\ReadBookmarks`). None: not known."""
    files = lambda p: {Path(f).name for f in p["files"]} | {p["main"]}
    loads = lambda p: {n + (".cls" if kind == "class" else ".sty") for kind, n, *_ in p.get("loads", ())}
    a, b = defined_on(page, name), defined_on(other, name)
    if loads(page) & files(other) or loads(other) & files(page):
        return "wraps"
    if not a or not b or "h" not in a or "h" not in b:
        return None
    return "same" if a["h"] == b["h"] else "differs"


def history(pages, rows):
    """`{command: [[row, came, went, [changed, …]]]}` for the commands that came, went or changed between the releases
    that were run, each as `[the release run before, the one that shows it]`, 0 where it did not. The first release run
    counts as the first for all of its own."""
    out = collections.defaultdict(list)
    for n, page in sorted(pages.items()):
        of, there = {}, [int(page["ran"][0])] * 2
        for year, t in sorted(page["tls"].items()):
            between = [int(year), int(t["to"])]
            for c in t["new"]:
                of.setdefault(c, [between, 0, []])
            for c in t["gone"]:
                of.setdefault(c, [there, 0, []])[1] = between
            for c, *_ in t["sig"]:
                of.setdefault(c, [there, 0, []])[2].append(between)
        for c, said in of.items():
            out[c].append([rows[n], *said])
    return dict(sorted(out.items()))


def by_engine(engines, rows):
    """`{program: {`[`Answer`]`: rows}}` in the order of [`PROGRAMS`], those that some package was given
    to."""
    out = {program: collections.defaultdict(list) for programs in PROGRAMS.values() for program in programs}
    for name, states in engines.items():
        for program, state in states.items():
            out[program][state.partition(":")[0]].append(rows[name])
    return {program: {k: sorted(v) for k, v in of.items()} for program, of in out.items() if of}


def listed(pages, clash, rows):
    """The packages behind each number of [`totals`], as row numbers."""
    out = {k: collections.defaultdict(set) for k in ("rules", "severity", "tagging", "broken")}
    for n, p in pages.items():
        for severity, rule, *_ in p.get("lint", []):
            out["rules"][rule].add(rows[n])
            out["severity"][severity].add(rows[n])
        if p.get("tagging"):
            out["tagging"][p["tagging"]].add(rows[n])
        for t in p["tls"].values():
            if t["gone"] or t["sig"]:
                out["broken"][str(t["to"])].add(rows[n])
    plain = {k: {x: sorted(v) for x, v in sorted(of.items())} for k, of in out.items()}
    return plain | {
        "clash": sorted({rows[o] for owners in clash.values() for o in owners}),
    }


def totals(pages, newest, clash, year):
    """The overview's numbers, each over the packages whose runs finished."""
    rules, severity = collections.defaultdict(lambda: [0, set()]), collections.Counter()
    broken = {}
    for n, p in pages.items():
        for s, rule, *_ in p.get("lint", []):
            rules[rule][0] += 1
            rules[rule][1].add(n)
            severity[s] += 1
        for a, t in p["tls"].items():
            b = broken.setdefault(
                (int(a), t["to"]),
                {"gone": 0, "sig": 0, "added": 0, "packages": 0, "lost": 0, "altered": 0, "grew": 0, "top": {}},
            )
            b["packages"] += 1
            b["gone"] += len(t["gone"])
            b["sig"] += len(t["sig"])
            b["added"] += len(t["new"])
            if change := change_of(t):
                b[change] += 1
            if t["gone"] or t["sig"]:
                b["top"][n] = len(t["gone"]) + len(t["sig"])
    rel = [p["run"]["rel"] for p in pages.values() if "run" in p]
    return {
        "cover": [len(pages), sum(bool(own_files(p)) for p in newest.values())],
        "tl": year,
        "times": {
            "note": (
                f"Time of `satex lint PACKAGE`, 1 is the median of {len(rel)} packages. Measured on a desktop with "
                f"other work running."
            ),
            "hist": bins(rel),
        },
        "linted": len(rel),
        "rules": sorted(([r, c, len(ps)] for r, (c, ps) in rules.items()), key=lambda x: (-x[1], x[0])),
        "severity": dict(severity),
        "tagging": dict(collections.Counter(p["tagging"] for p in pages.values() if p.get("tagging"))),
        "broken": [{"from": a, "to": b, **t, "top": ranked(t["top"])} for (a, b), t in sorted(broken.items())],
        "used": ranked({package: len(users) for package, users in users_of(pages, newest).items()}),
        "clash": [len(clash), len({o for os in clash.values() for o in os})],
    }
