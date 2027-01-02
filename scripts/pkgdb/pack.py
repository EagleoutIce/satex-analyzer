"""Writes, reads and checks the pack that `doc/site/texdb/README.md` describes."""

import collections
import dataclasses
import datetime
import hashlib
import json
import lzma
import os
import re
import sys
from pathlib import Path

import texwords

from .begin import satex_of
from .gone import compared, unspaced, vanished
from .jobs import parts_after, parts_of
from .machine import read_kept
from .one_run import lost
from .package_pages import ENGINE, NAMED, package_page, unsettled
from .running import KILLED, STEPS
from .schema import NOT_RUN, ONLY, PACK_PARTS, SCHEMA, shard_of
from .tlpdb import place, releases_of
from .tree import starts


def records(folder, name_of):
    """{(file, year, stage): record} of a folder's runs. `name_of(record, file name)` gives the key, or None to skip
    it."""
    runs = {}
    for f in folder.glob("*.json.gz"):
        if (record := read_kept(f)) and (key := name_of(record, f.name.removesuffix(".json.gz"))):
            runs[key] = record
    return dict(sorted(runs.items(), key=lambda r: tuple(map(str, r[0]))))


LEFT = ("withdrawn", "renamed")  # events after which a name has no page
DATE = re.compile(r"\d{4}[-/]\d\d[-/]\d\d")  # a LaTeX release, not the `\fmtversion` of another format
UNSETTLED = "its error is not settled"  # a result, if one that says little


def open_runs(runs, year, stages):
    """{stage: why} for the runs of a package in a release that have no result: what nobody may take for a fact."""
    out = {}
    for stage in stages:
        of = [r for (_, y, s), r in runs.items() if y == year and s == stage]
        if not any("failed" not in r for r in of):
            out[stage] = next((r["failed"][:100] for r in of), NOT_RUN)
        elif stage == "load" and all("failed" in r or unsettled(r) for r in of):
            out[stage] = UNSETTLED
        elif of[0].get("again"):
            out[stage] = f"kept from an older revision: {of[0]['again'][:100]}"
    return out


NO_CATALOGUE = {"packages": {}, "people": {}}


class Kept:
    """The files a collection keeps in `out`."""

    def __init__(self, out):
        self.out = Path(out)

    def packed(self, name, other):
        """The value of a gzipped file, `other` where there is none."""
        at = self.out / name
        return read_kept(at) if at.exists() else other

    def plain(self, name, other):
        at = self.out / name
        return json.loads(at.read_text(encoding="utf-8")) if at.exists() else other


class Seen:
    """What the runs of TeX Live's packages tell of the collection: with which program and clock, in how much time,
    under which LaTeX, and what is still open."""

    def __init__(self):
        self.programs, self.clocks, self.kernels = set(), {}, {}
        self.seconds, self.open = {}, {}
        self.loads = {}  # release: {file: whether its record says what others write}
        self.elsewhere = {}  # release: {writing file: keys}

    def add(self, name, year, record, file=None):
        """`file`: that of a load."""
        year = str(year)
        if file:  # one kept after a later try failed has had its run
            self.loads.setdefault(year, {})[file] = "elsewhere" in record or "again" in record
            written = self.elsewhere.setdefault(year, {})
            for writer, keys in record.get("elsewhere", {}).items():
                written.setdefault(writer, set()).update(keys)
        self.programs.add(record.get("program", ""))
        self.clocks[year] = max(self.clocks.get(year, ""), record.get("clock", ""))
        kernel = record.get("kernel", "")
        self.kernels[year] = max(self.kernels.get(year, ""), kernel if DATE.match(kernel) else "")
        of = self.seconds.setdefault(year, {})
        of[name] = of.get(name, 0) + record.get("s", 0)


def with_older(runs, kernels):
    """Adds to each load `still`, what it lacks of the release before and has from elsewhere."""
    loads = {(f, y): r for (f, y, stage), r in runs.items() if stage == "load" and "defs" in r}
    for (f, y), r in loads.items():
        older = max((b for a, b in loads if a == f and b < y), default=None)
        if older is None:
            continue
        gone = lost(loads[f, older], r)
        if not gone or "there" in r and y in kernels:
            r["still"] = {str(older): sorted(gone & {*kernels.get(y, ()), *r.get("there", ())})}


def origin(releases, newest, last, name, revision, waits):
    """`of`, the `last` release that has a package, `now` its revision there where the runs had an older one, and
    `why` a run of the newest release has no result, None also for one that was not made: `unchecked` names those."""
    now = releases[last][name].get("rev", 0)
    why = waits.get(str(newest), {}).get(name, {}) if last == newest else {}
    said = next((f"{stage}: {reason}" for stage, reason in why.items() if reason != NOT_RUN), None)
    return {"of": last, "now": now if revision and revision < now else None, "why": said}


def tree_pages(kept, releases, kernels):
    """`{package: page}` of TeX Live's packages, and what is [`Seen`] of their runs."""
    years, pages, seen = sorted(releases), {}, Seen()

    def key(_, name):
        path, year, stage = name.rsplit(".", 2)
        return (path.replace("~", "/"), int(year), stage) if int(year) in releases else None

    for name in sorted(set().union(*releases.values())):
        have = [y for y in years if name in releases[y] and starts(releases[y][name])]
        if not have:
            continue
        # a record of a file that no run begins with any more is an old one: it is not read
        files = {y: set(starts(releases[y][name])) for y in have}
        runs = {k: r for k, r in records(kept.out / "raw" / name, key).items() if k[0] in files.get(k[1], ())}
        for (file, year, stage), record in runs.items():
            seen.add(name, year, record, file if stage == "load" else None)
        with_older(runs, kernels)
        for y in have:
            if why := open_runs(runs, y, ("load", "lint") if y == years[-1] else ("load",)):
                seen.open.setdefault(str(y), {})[name] = why
        until = [y for y in years if y <= have[-1]]
        revisions = {y: releases[y][name].get("rev") for y in have}
        page = package_page(name, runs, until, kernels, revisions) if runs else None
        if page:
            page["analyzed"] |= origin(releases, years[-1], have[-1], name, page["analyzed"]["rev"], seen.open)
            pages[name] = page | {"revs": {str(y): rev for y, rev in revisions.items()}}
    return pages, seen


def ctan_only_pages(kept, year, kernels):
    pages = {}
    for folder in sorted((kept.out / "ctan").glob("*")):
        runs = records(folder, lambda r, _: (r["at"][0], year, r["at"][2]) if "at" in r else None)
        page = package_page(folder.name, runs, [year], kernels) if runs else None
        if page:
            done = kept.packed(f"ctan/{folder.name}/done.json.gz", {})
            page["analyzed"]["of"] = done.get("version")
            pages[folder.name] = page | {k: done[k] for k in ("archive", "version") if k in done}
    return pages


def git_entries(kept, kernel):
    """The packages from elsewhere, each with its page. Its tags stand for the years, by their place in the list."""
    entries = []
    for e in kept.plain("extra/list.json", []):
        tags, name = [r["tag"] for r in e["releases"]], e["name"]
        key = lambda r, _: (r["at"][0], tags.index(r["at"][1]), r["at"][2]) if r["at"][1] in tags else None
        runs = records(kept.out / "extra" / name.replace("/", "~") / "raw", key)
        years = range(len(tags))
        page = package_page(name.split("/")[1], runs, years, dict.fromkeys(years, kernel)) if runs else None
        if page:
            page["analyzed"]["of"] = tags[-1]
        entries.append(e | {"page": page, "styles": sorted({Path(f).name for f, *_ in runs})})
    return entries


def timing_of(kept, seen, pages, only, git):
    """What tells of the machine and not of the packages, taken out of the pages."""
    every = {"pages": pages, "ctan": only, "git": {e["name"]: e["page"] for e in git if e["page"]}}
    ms = {k: {name: page["run"].pop("ms") for name, page in of.items() if "run" in page} for k, of in every.items()}
    days = {
        k: {name: [page["analyzed"].pop("day"), page["analyzed"].pop("took")] for name, page in of.items()}
        for k, of in every.items()
    }
    costs = {y: {n: round(s, 1) for n, s in sorted(of.items())} for y, of in sorted(seen.seconds.items())}
    return {
        "machine": kept.plain("machine.json", ""),
        "ms": ms,
        "costs": costs,
        "days": days,
    }


def news_of(kept, seen, releases, only):
    """The last check of CTAN and TeX Live, None before the first. `failed` `{at: {package: why}}` are those that it
    asked for, or that failed before, and that have no result of now."""
    state = kept.packed("news.json.gz", None)
    if not state or "asked" not in state:
        return state
    newest = max(releases)

    def of_texlive(name):
        if releases[newest].get(name, {}).get("rev", 0) < state["texlive"].get(name, 0):
            return "the release that was run has an older revision"
        why = seen.open.get(str(newest), {}).get(name, {}).get("load", "")
        return "" if why == UNSETTLED else why

    def of_ctan(key):
        return kept.packed(f"ctan/{key}/done.json.gz", {"failed": NOT_RUN}).get("failed", "") if key in only else ""

    failed = {}
    for at, why in (("texlive", of_texlive), ("ctan", of_ctan)):
        names = sorted({*state["asked"][at], *state["failed"].get(at, ())})
        failed[at] = {name: reason for name in names if (reason := why(name))}
    about = {k: v for k, v in state.items() if k not in ("asked", "jobs")}
    return about | {"failed": failed, "parts": parts_after(kept.out, state)}


def digest_of(release):
    """Of a release's package list: which packages, in which revisions."""
    listed = json.dumps(sorted((n, p.get("rev", 0)) for n, p in release.items()))
    return hashlib.sha256(listed.encode()).hexdigest()[:16]


def gathered(out, releases):
    """What the runs kept in `out` show, one value of plain JSON: all of [`export`]'s input, and what [`pack`] writes.
    It is read from the kept files alone, so that any machine makes the same of them."""
    kept, years = Kept(out), sorted(releases)
    newest = years[-1]
    kernels = {y: set(names) for y in years if (names := kept.plain(f"kernel-{y}.json", None))}
    pages, seen = tree_pages(kept, releases, kernels)
    only, git = ctan_only_pages(kept, newest, kernels), git_entries(kept, kernels.get(newest, set()))
    about = lambda y: {
        "clock": seen.clocks.get(str(y), ""),
        "kernel": seen.kernels.get(str(y), ""),
        "list": digest_of(releases[y]),
    }
    catalogue = kept.packed("catalogue.json.gz", NO_CATALOGUE)
    placed = place(catalogue["packages"], releases, catalogue["packages"])
    return {
        "news": news_of(kept, seen, releases, {key for key, (where, _) in placed.items() if where == ONLY}),
        "timing": timing_of(kept, seen, pages, only, git),
        "pages": pages,
        "open": seen.open,
        "ctan": only,
        "git": git,
        "kernel": sorted(kernels.get(newest, ())),
        "dates": {y: date for y, date in sorted(seen.kernels.items()) if date},
        "meta": {
            "schema": SCHEMA,
            "satex": sorted(seen.programs),
            "waiting": waiting_keys(seen.loads.get(str(newest), {}), seen.elsewhere.get(str(newest), {})),
            "steps": STEPS,
            "releases": {str(y): about(y) for y in years},
        },
        "catalogue": catalogue,
        "manuals": texwords.shared(kept.packed(f"manuals-{newest}.json.gz", {})),
        "containers": containers(newest, releases[newest]),
    }


def waiting_keys(loads, elsewhere):
    """The keys whose writing file has a run that does not yet show them as its package's. `loads` are `{file: whether
    its record says what others write}` of a release, `elsewhere` `{writing file: keys}` of what records say."""
    return sorted(set().union(*(keys for file, keys in elsewhere.items() if not loads.get(file, True))))


def cut_off(why):
    """Whether a run ended before it could tell anything of its package."""
    return why.startswith((NOT_RUN, KILLED, "stopped after")) or "satex: stopped:" in why


def kept_models(page, was, satex):
    """Gives each release of `page` whose feature model was cut off the one `was` has of the same files, and says in
    `kept` which satex made it and which was first cut off. Once another one is cut off too, it is kept no more."""
    same = all(page.get(k) == was.get(k) for k in ("archive", "commit"))
    for name, of in page.get("models", {}).items():
        last = was.get("models", {}).get(name)
        for year, why in list(of["open"].items()):
            if not (same and last and year in last["in"] and cut_off(why)):
                continue
            if page.get("revs", {}).get(year) != was.get("revs", {}).get(year):
                continue
            mark = last.get("kept", {}).get(year) or {"satex": satex, "cut": None}
            cut = of.get("cut", {}).get(year)
            if cut and mark["cut"] and cut != mark["cut"]:
                continue
            rows = last["models"][last["in"][year]]
            if rows not in of["models"]:
                of["models"].append(rows)
            of["in"][year] = of["models"].index(rows)
            of.setdefault("kept", {})[year] = mark | {"cut": mark["cut"] or cut}
            del of["open"][year]


def kept_keys(got, last, waiting, satex):
    """Puts back the keys of `waiting` that stand on no page now: the runs that would show them are yet to be made."""
    pages = [page for kind in ("pages", "ctan") for page in got[kind].values()]
    stands = {unspaced(key["n"]) for page in pages for key in page.get("keys") or ()}
    waiting = {unspaced(key) for key in waiting} - stands
    for kind in ("pages", "ctan"):
        for name, page in got[kind].items():
            rows = last[kind].get(name, {}).get("keys") or ()
            if gone := [{"kept": satex} | row for row in rows if unspaced(row["n"]) in waiting]:
                have = {row["n"] for row in page.get("keys") or ()}
                page["keys"] = [*(page.get("keys") or ()), *(row for row in gone if row["n"] not in have)]


def containers(year, packages):
    """Where a package that is not installed comes from: `packages` `{name: [revision, bytes, SHA-512]}` of its
    container `archive/NAME.rREVISION.tar.xz` below a mirror's tlnet folder (`NAME.tar.xz` in a frozen release), and
    `files` `{file name: package, or several}` for what TeX and BibTeX read. A sum is of its revision only: a rolling
    release has another soon."""
    files = collections.defaultdict(set)
    for name, p in packages.items():
        for f in p["run"]:
            if re.match(r"texmf-dist/(?:tex|bibtex)/", f):
                files[f.rsplit("/", 1)[-1]].add(name)
    return {
        "release": year,
        "packages": {n: [p.get("rev"), p.get("size"), p["sum"]] for n, p in sorted(packages.items()) if p.get("sum")},
        "files": {f: min(of) if len(of) == 1 else sorted(of) for f, of in sorted(files.items())},
    }


def pack(got, to):
    """Writes [`gathered`]'s value as a few xz files below `to`: the same runs give the same bytes."""
    parts = [{"pages": {}, "ctan": {}} for _ in range(PACK_PARTS)]
    for kind in ("pages", "ctan"):
        for name, page in got[kind].items():
            parts[shard_of(name, PACK_PARTS)][kind][name] = page
    files = {f"pages-{i:02}.json.xz": part for i, part in enumerate(parts)} | {
        f"{k}.json.xz": got[k] for k in ("catalogue", "manuals", "news")
    }
    files["rest.json.xz"] = {k: got[k] for k in ("git", "kernel", "dates", "open")}
    files["timing.json.xz"], files["containers.json.xz"] = got["timing"], got["containers"]
    to.mkdir(parents=True, exist_ok=True)
    for name, value in files.items():
        (to / name).write_bytes(
            lzma.compress(
                json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":")).encode(),
                preset=9 | lzma.PRESET_EXTREME,
            )
        )
    # read first, to know whether the rest can be read at all
    (to / "meta.json").write_bytes(
        (json.dumps(got["meta"], ensure_ascii=False, sort_keys=True, indent=1) + "\n").encode()
    )
    files["meta.json"] = None
    return {name: (to / name).stat().st_size for name in files}


def unpack(folder):
    """The value [`pack`] wrote."""
    folder = Path(folder)
    def read(name):
        try:
            return json.loads(lzma.decompress((folder / name).read_bytes()))
        except (lzma.LZMAError, ValueError) as why:  # not one to fall back from: the pack is damaged
            raise RuntimeError(f"{folder / name}: damaged, {why}") from why

    try:
        meta = json.loads((folder / "meta.json").read_text(encoding="utf-8"))
    except FileNotFoundError:
        sys.exit(f"{folder}: no pack with a meta.json, make one with `texdb.py pack`")
    if meta["schema"] != SCHEMA:
        sys.exit(f"{folder}: a pack of schema {meta['schema']}, this reads {SCHEMA}")
    parts = ("catalogue", "manuals", "news", "timing")
    got = {k: read(f"{k}.json.xz") for k in parts if (folder / f"{k}.json.xz").exists()} | read("rest.json.xz")
    got = {"manuals": {}} | got | {"meta": meta, "pages": {}, "ctan": {}}
    for i in range(PACK_PARTS):
        for kind, pages in read(f"pages-{i:02}.json.xz").items():
            got[kind] |= pages
    return got


def results(folder, releases):
    """The runs' results in `folder`, where [`collect`] keeps them or as a [`pack`]. None: there are none."""
    folder = Path(folder)
    if (folder / "raw").is_dir():
        return gathered(folder, releases)
    return unpack(folder) if (folder / "rest.json.xz").exists() else None


def not_lost(got, last):
    """Puts the pages of the `last` pack back into `got` that wait for a run: a package with a release that nothing was
    run of yet, one of CTAN without any run. They go when the new ones have all that they had."""
    never = lambda name, year: got["open"].get(year, {}).get(name, {}).get("load") == NOT_RUN
    waits = {
        "pages": lambda name, page: any(
            year not in got["meta"]["releases"] or never(name, year) for year in page.get("works", ())
        ),
        "ctan": lambda name, _: name not in got["ctan"] | got["pages"] and name in got["catalogue"]["packages"],
    }
    for kind, waiting in waits.items():
        for name, page in last[kind].items():
            if waiting(name, page):
                got[kind][name] = page
                for of in ("ms", "days"):
                    if name in last["timing"][of][kind]:
                        got["timing"][of][kind][name] = last["timing"][of][kind][name]
    for k in ("git", "kernel", "manuals"):
        if not got[k] and last[k]:
            got[k] = last[k]
            got["meta"].setdefault("stale", []).append(k)
    satex = ", ".join(last["meta"]["satex"])
    for kind in ("pages", "ctan"):
        for name, page in got[kind].items():
            if name in last[kind]:
                kept_models(page, last[kind][name], satex)
    kept_keys(got, last, got["meta"].get("waiting", ()), satex)
    got["dates"] = {y: d for y, d in last["dates"].items() if DATE.match(d)} | got["dates"]
    got["meta"]["releases"] = last["meta"]["releases"] | got["meta"]["releases"]
    got["meta"]["satex"] = sorted({*got["meta"]["satex"], *last["meta"]["satex"]})
    return got


def packed(args):
    releases = releases_of(satex_of(args.satex), args.lists or args.out / "lists")
    got = gathered(args.out, releases)
    sizes = pack(not_lost(got, unpack(args.last)) if args.last else got, args.to)
    print(*(f"{n} {s}" for n, s in sizes.items()), f"{sum(sizes.values())} bytes in all", sep="\n")


PLACE = re.compile(
    r"(?:^|[\s\"'(=])(/(?:home|usr/local|tmp|root|Users|nix|github|__w|var/folders)/[^\s\"')]*)|[A-Za-z]:\\\\Users"
)


def lacking(got):
    """Of the parts of the last run those where more packages have no run than its jobs said they had no time for."""
    news = got["news"] or {}
    for part, last in news.get("parts", {}).items():
        never = sum(runs.get("load") == NOT_RUN for runs in got["open"].get(part, {}).values())
        if last["ran"] == news["checked"] and last["missing"] is not None and never > last["missing"]:
            yield f"{part}: {never} packages have no run, its jobs had no time for {last['missing']}"


def progress(got):
    """How far the collection is, a line for each release and place: what has a result, of how many, and what the next
    runs go on with."""
    for year in got["meta"]["releases"]:
        waits = got["open"].get(year, {})
        never = {name for name, runs in waits.items() if runs.get("load") == NOT_RUN}
        ran = got["timing"]["costs"].get(year, {}).keys() - never
        lints = sum(runs.get("lint") == NOT_RUN for runs in waits.values())
        then = [f"{n} wait for their {of}" for n, of in ((len(never), "first run"), (lints, "lint")) if n]
        yield f"TeX Live {year}: {len(ran)} of {len(ran | never)} packages run{''.join(f', {t}' for t in then)}"
    known = len(got["catalogue"]["packages"])
    yield f"CTAN: {len(got['ctan'])} packages run that TeX Live does not have, {known} known in all"
    yield f"Elsewhere: {sum(bool(e['page']) for e in got['git'])} packages run"
    parts = (got["news"] or {}).get("parts", {})
    todo = [part for part, last in parts.items() if last["missing"] != 0]
    unseen = [part for part in parts_of(map(int, got["meta"]["releases"])) if part not in parts]
    if waiting := sorted({*todo, *unseen}):
        yield f"Not done yet, the next run goes on with: {', '.join(waiting)}"


@dataclasses.dataclass(frozen=True)
class Fault:
    package: str
    releases: str
    reason: str
    todo: str
    broken: bool = False  # the pack is not to be published


def gone_names(got, old):
    """A fault for each cause under which [`compared`] finds names gone, all of them printed. A field that nothing has
    any more breaks the pack."""
    for kind, field in vanished(old, got):
        yield Fault("-", "all", f"{kind}: nothing has `{field}` any more", "see which step stopped giving it", True)
    for what, names in sorted(compared(old, got).items()):
        if what.endswith(("s: the entry", "n: the entry", ": works", ": years")) and what.startswith(("pages", "ctan")):
            continue  # [`check`] says of each of these pages why
        print(f"{what} gone:", *(f"  {n}" for n in names), sep="\n")
        some = ", ".join(names[:5]) + (f" and {len(names) - 5} more, all in the log" if len(names) > 5 else "")
        yield Fault("-", "all", f"{what} gone: {some}", "see what changed, the source did not")


def changed_since(got, day):
    """The packages TeX Live changed on `day` or later, counted from 1970 as the timing of a pack does."""
    first = (datetime.date(1970, 1, 1) + datetime.timedelta(days=day)).isoformat()
    events = (got["news"] or {}).get("events", ())
    return {e["name"] for e in events if e["at"] == "texlive" and e["date"] >= first}


def lost_releases(got, name, now, years, was, changed):
    """`(faults, notes)` of a package that had results of `years` on its page `was` which its page `now` has not. None
    is lost where it has no file that a run begins with, where the result was the error it still has, and in the newest
    release if it loads a package that `changed`."""
    there = now.get("revs", dict.fromkeys(years))  # only TeX Live's pages say in which releases they have a file
    none = [y for y in years if y not in there]
    notes = [f"{name}: nothing to run in {', '.join(none)}, no file of it there"] if none else []
    by_reason = collections.defaultdict(list)
    newest = max(got["meta"]["releases"], default=None)
    loads = sorted(changed & {loaded for _, loaded, *_ in was.get("loads", ())})
    for y in years:
        if y in there:
            said = now.get("why", {}).get(y, [""])[0]
            if said and was["works"][y].startswith(said):
                notes.append(f"{name}: {y} ends with the error it had, which is not settled now: {said}")
            elif said and y == newest and loads:
                notes.append(f"{name}: {y} ends with an error since {', '.join(loads)} changed: {said}")
            elif int(y) in now.get("ran", ()):
                by_reason[f"its error is not settled: {said}" if said else "its error is not settled"].append(y)
            else:
                run = got["open"].get(y, {}).get(name, {}).get("load", "no run of it was kept")
                by_reason[f"no finished run: {run}"].append(y)
    todo = f"load {name} of that release with satex and fix what stops it"
    return [Fault(name, ", ".join(of), why, todo) for why, of in by_reason.items()], notes


def kind_of(error):
    """What an error that is not settled asks of whoever reads it."""
    if ENGINE.search(error):
        return "asks for another engine, whose load satex could not follow"
    if error.startswith(("LaTeX Error: File `", "I can't find file")):
        return "a file is missing"
    if NAMED.match(error):
        return "a package or class refuses"
    return "may be satex's own fault"


def left_open(got):
    """`{kind: [(package, releases, error)]}` of the loads that are not settled, with the error of the newest one."""
    of = collections.defaultdict(list)
    for year, waits in sorted(got["open"].items()):
        for name, runs in waits.items():
            if runs.get("load") == UNSETTLED:
                of[name].append(year)
    out = collections.defaultdict(list)
    for name, years in sorted(of.items()):
        page = got["pages"].get(name) or got["ctan"].get(name) or {}
        error = page.get("why", {}).get(years[-1], [""])[0]
        out[kind_of(error)].append((name, ", ".join(years), error))
    return out


def one_line(text):
    """For a workflow command and a cell of a table."""
    return re.sub(r"\s+", " ", text).replace("%", "%25")


def report(faults, notes, lines, left):
    """Prints how far the collection is, the notes and each fault as an annotation of GitHub, and writes all of it as
    the step's summary. GitHub shows few annotations of a step, the table has all. `left` of [`left_open`] is one
    warning with the counts and a table: what was not settled before is no fault."""
    print(*lines, sep="\n")
    for note in notes:
        print(f"::notice::{one_line(note)}")
    counts = [f"{len(of)} {kind}" for kind, of in sorted(left.items(), key=lambda k: -len(k[1]))]
    if left:
        print(f"::warning::{one_line(f'{sum(map(len, left.values()))} packages not settled: ' + '; '.join(counts))}")
    for f in faults:
        print(f"::error::{one_line(f'{f.package}, release {f.releases}: {f.reason}. To do: {f.todo}')}")
    if at := os.environ.get("GITHUB_STEP_SUMMARY"):
        cell = lambda text: re.sub(r"\s+", " ", text).replace("|", "\\|")
        text = ["## Package database", "", *(f"- {line}" for line in lines), ""]
        if faults:
            text += [f"### {len(faults)} faults", "", "| package | release | reason | to do |", "|---|---|---|---|"]
            text += [f"| {' | '.join(map(cell, (f.package, f.releases, f.reason, f.todo)))} |" for f in faults]
        if left:
            text += ["", "### Not settled", "", *(f"- {c}" for c in counts), ""]
            text += ["| package | release | kind | error |", "|---|---|---|---|"]
            text += [f"| {' | '.join(map(cell, (n, y, k, e)))} |" for k, of in sorted(left.items()) for n, y, e in of]
        if notes:
            text += ["", "### No faults", "", *(f"- {cell(note)}" for note in notes)]
        with open(at, "a", encoding="utf-8") as out:
            print(*text, sep="\n", file=out)


def check(args):
    """Ends with an error where a pack is not whole: a place on the machine that made it, what is [`lacking`], or a
    package of the pack `--was` that has less than it had there and is not named as open with the reason. Where the pack
    may be published all the same, the step's output `whole` says so."""
    got = unpack(args.folder)
    faults = [
        Fault("-", part.split(":")[0], part.split(": ", 1)[1], "see the logs of that release's jobs")
        for part in lacking(got)
    ]
    notes = []

    def walk(value, at):
        if isinstance(value, str):
            if m := PLACE.search(value):
                reason = f"the path {(m[1] or m[0])[:80]}"
                faults.append(Fault(at, "-", reason, "`finished` in records.py must take it out", True))
        elif isinstance(value, dict):
            for k, v in value.items():
                walk(k, at), walk(v, f"{at}/{k}")
        elif isinstance(value, list):
            for v in value:
                walk(v, at)

    # an error message of a package may name a file of the user, `/home/me/x.tex`: only what satex or this program
    # wrote counts
    for kind in ("pages", "ctan"):
        for name, page in got[kind].items():
            walk(
                {k: v for k, v in page.items() if k in ("files", "main", "loads", "revs", "sums", "works", "engines")},
                f"{kind}/{name}",
            )
    walk({k: got[k] for k in ("meta", "dates")}, "")
    tried = lambda runs: any(why != NOT_RUN for why in runs.values())
    waits = {name for of in got["open"].values() for name, runs in of.items() if tried(runs)}
    waits |= {e["before"] or e["name"] for e in (got["news"] or {}).get("events", ()) if e["what"] in LEFT}
    for part in got["meta"].get("stale", ()):
        faults.append(Fault("-", "all", f"{part}: this run made none, the last pack's stay", "see which job made none"))
    if args.was and (args.was / "rest.json.xz").exists():
        old = unpack(args.was)
        faults += gone_names(got, old)
        for kind in ("pages", "ctan"):
            for name, page in old[kind].items():
                now, years = got[kind].get(name), set(page.get("works", ()))
                if not now:
                    todo = "see why no run of it loads in the newest release"
                    name in waits or faults.append(Fault(name, ", ".join(sorted(years)), "had a page, has none", todo))
                elif name not in waits:
                    if gone := sorted(years - set(now.get("works", ()))):
                        day, _ = old["timing"].get("days", {}).get(kind, {}).get(name, (None, 0))
                        changed = changed_since(got, day) if day else set()
                        lost_, said = lost_releases(got, name, now, gone, page, changed)
                        faults += lost_
                        notes += said
    elif args.was:  # nothing to compare with: what is there at all
        print(f"::warning::no last pack at {args.was}: nothing to compare with")
        for what in ("pages", "ctan", "manuals", "containers"):
            if not got.get(what):
                faults.append(Fault("-", "all", f"no {what} at all", "see which jobs made none", True))
    report(faults, notes, list(progress(got)), left_open(got))
    if not any(f.broken for f in faults) and (at := os.environ.get("GITHUB_OUTPUT")):
        with open(at, "a", encoding="utf-8") as out:
            print("whole=true", file=out)
    if faults:
        sys.exit(f"{len(faults)} faults")


def first_with_results(*folders):
    """The first of `folders` [`results`] reads something from, else None."""
    return next((f for f in map(Path, folders) if (f / "raw").is_dir() or (f / "rest.json.xz").exists()), None)
