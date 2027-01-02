"""All records of a package put together for its page."""

import collections
import itertools
import json
import re
from pathlib import Path

from .loaders import demand
from .models import history
from .one_run import CHECKED
from .programs import merged
from .schema import KERNEL, LATEX_OF, Answer, Depth, day, loading, public, takes, usage_of, usage_shape, version_of
from .tree import STYLE, extension, main_file, own_files


def settled(record):
    """Whether a load ran to its end without an error, so that a name it lacks is missing."""
    return bool(record) and "failed" not in record and not record["errors"]


def compared(old, new, kernel, years=("", "")):
    """What a file's commands for users lost, gained and take otherwise between two releases, None where one run says
    too little. A name another file or the kernel defines now is not gone."""
    if not settled(old) or not settled(new):
        return None
    # a name one of the two runs only saw pass by is no command there, and unconfirmed in the other
    if any(r.get("checked") and "passing" not in r for r in (old, new)) and old.get("checked") != new.get("checked"):
        return None
    passing = {*old.get("passing", ()), *new.get("passing", ())}
    a, b = map(str, years)
    if ("unexplained" in old or "unexplained" in new) and a not in new.get("still", {}):
        return None
    was, now = ({n: d for n, d in r["defs"].items() if public(n) and n not in passing} for r in (old, new))
    there = {*new["defs"], *new["others"], *kernel, *new.get("still", {}).get(a, ())}
    sig = []
    for n in sorted(was.keys() & now.keys()):
        a, b = was[n].get("effective"), now[n].get("effective")
        x, y = usage_shape(a), usage_shape(b)
        # `…` and `?` mark what the run could not tell
        if a and b and x != y and not set("…?") & set(x + y):
            sig.append([n, a, b])
    return {
        "gone": sorted(was.keys() - there),
        "sig": sig,
        "new": sorted(now.keys() - old["defs"].keys() - set(old["others"]) - set(new.get("redefines", ()))),
    }


def counted(finding):
    """Whether a lint finding says something about the package. satex's own notes on what it could not check do not,
    nor do calls with made-up arguments, nor hints. A package that declares a name anew means it, and so, until shown
    otherwise, one that defines in a group. `expl3-type` takes what a kernel function does inside, `\\seq_gpop:NN`,
    for the caller's doing."""
    severity, rule, category = finding[:3]
    return (
        severity in ("error", "warning")
        and category != "precision"
        and rule not in ("package-call-error", "new-redefines", "group-local-definition", "expl3-type")
    )


ENGINE = re.compile(r"(?i)\blua|\bxe\(?(la)?\)?tex|pdf\(?(la)?\)?tex|\bengine")  # a message about the engine
NAMED = re.compile(r"(?:Fatal )?(?:Package|Class) (\S+) Error:")


def own_refusal(record):
    """Whether TeX too stops where a file of the package raises an error of its own, not one about the engine: it
    loads only with what the message asks for. An error in another loaded package's name is that one's."""
    message = demand(record["errors"])
    if not (named := NAMED.match(message)) or record.get("tex") != "error" or ENGINE.search(message):
        return False
    own = record.get("files", ())
    others = {Path(n).stem for _, n, *_ in record.get("loads", ())} - {Path(f).stem for f in own}
    return Path(record["errors"][0][1] or "").name in {Path(f).name for f in own} and named[1] not in others


def unsettled(record):
    """Whether a run's error may come of what satex could not follow."""
    if not record["errors"]:
        return False
    said = record["said"]
    # one that refuses, or stops under TeX too, where another engine could not be followed may be made for that one
    stopped = demand(record["errors"]) or record.get("tex") == "error"
    other = stopped and not loading(record) and any(s["answer"] == Answer.OPEN for s in said.values())
    other = other and not own_refusal(record)
    return bool(other) or said[record["engine"]]["answer"] == Answer.OPEN


RAISING = (
    "raised-error",
    "undefined-control-sequence",
)  # findings that a load which works, or is not settled, contradicts


def stops(record):
    """Whether it is settled that a load ends in an error however the package is loaded."""
    return bool(record) and bool(record.get("errors")) and not unsettled(record)


def listed_first(cmds):
    """The commands the manual describes for users, then those of words, then signs, each by name."""
    return sorted(
        cmds.values(), key=lambda c: ("man" not in c, not re.match(r"\\[A-Za-z]", c["n"]), c["n"].lower(), c["n"])
    )


class PackageRuns:
    """The records `{(file, year, stage): record}` of one package."""

    def __init__(self, package, runs, years):
        self.package, self.years, self.newest, self.runs = package, years, years[-1], runs
        found = {f: r for (f, y, s), r in runs.items() if y == self.newest and s == "load" and "failed" not in r}
        for f, r in found.items():  # the further engines of a file for plain TeX have a run of their own
            if more := runs.get((f, self.newest, "engines"), {}).get("said"):
                found[f] = r | {"said": more | r["said"]}
        users = collections.Counter(f for g, r in found.items() for f in set(r["files"]) & found.keys() - {g})
        self.users = users
        # a file that fails by itself and that another one reads without error is a part of that one, no start; the
        # package's own name and a class are what a document asks for, however they end
        asked = lambda f: f.endswith(".cls") or Path(f).stem.lower() == package.lower()
        read = {f for r in found.values() if not r["errors"] for f in r["files"]}
        self.parts = {f for f in read & found.keys() if found[f]["errors"] and not asked(f)}
        self.main = main_file(package, sorted(found.keys() - self.parts), users)
        # the main file comes first: what two files say of one name is taken from it
        self.loaded = {f: found[f] for f in sorted(found, key=lambda f: (f != self.main, f))}

    @property
    def first(self):
        return self.loaded[self.main]

    def by_year(self, file):
        """The finished loads of a file, `(year, record)`."""
        for y in self.years:
            r = self.runs.get((file, y, "load"))
            if r and "failed" not in r:
                yield y, r

    def sets_anew(self, record, name):
        """Whether the package gives a name that is there before it another meaning. LaTeX has no before."""
        return self.package != KERNEL and name in record["redefines"]


def lint_of(runs):
    """The findings `[severity, rule, file, line, message]` about the package's own files. None: of some file satex did
    not say which of them are sure."""
    findings = []
    for (f, y, stage), r in sorted(runs.runs.items()):
        if y != runs.newest or stage != "lint" or "failed" in r:
            continue
        if r["lint"] is None:
            return None
        own = {Path(f).name, *r.get("own", ())}
        for finding in r["lint"]:
            severity, rule, _, file, line, message, _ = finding
            if rule in RAISING and not stops(runs.runs.get((f, y, "load"))):
                continue
            elif counted(finding) and file in own:
                findings.append([severity, rule, file, line, message])
    return findings


def described_as(name, entry, documented):
    """What a manual says a command does. `documented` is `{name without its backslash: [audience, text]}`."""
    if (entry.get("does_from") or "").endswith("manual"):
        return entry.get("does")
    audience, text = documented.get(name[1:], ("", ""))
    # a manual's lone bracket says nothing
    return text if audience == "user" and len(re.findall(r"[^\W\d_]{2,}", text)) > 1 else None


CREATED = 12  # names that a command creates, of all that it does, shown on its row


def command(name, entry, documented):
    """A command as a page shows it. A field that is not known is left out."""
    creates = entry.get("creates", [])
    creates = creates if isinstance(creates, list) else [creates]
    fields = {
        "n": name,
        "k": entry.get("tag"),
        "sig": entry.get("signature"),
        "use": usage_of(name, entry),
        "l": entry.get("l"),
        "args": entry.get("args"),
        "doc": described_as(name, entry, documented) or None,
        "man": 1 if documented.get(name[1:], ("",))[0] == "user" else None,
        "maybe": None if entry.get("certain", True) else 1,
        "fx": [x if isinstance(x, str) else json.dumps(x) for x in creates][:CREATED],
        "fam": entry.get("fam"),  # the families of `keys` its argument reads
        # for [`nature`], no page shows it
        "h": entry.get("h"),
    }
    return {k: v for k, v in fields.items() if v is not None and v != []}


def only_inside(runs, documented, known, files):
    """The commands that stand only inside an environment or a command's argument, by [`inside_run`]'s records: each
    with `in`, the places where it does, and `again` where the name means something else outside. A command of
    `known`, `{name: its row}`, that means something else inside gets `also`, those places."""
    found = {}
    for (_, y, stage), r in sorted(runs.runs.items(), key=lambda of: (of[0][0] != runs.main, of[0][0])):
        if y != runs.newest or stage != "inside" or "failed" in r:
            continue
        for name, entry in r.get("defs", {}).items():
            if name in known:
                if entry.get("again"):
                    also = known[name].setdefault("also", [])
                    also += [place for place in entry["in"] if place not in also]
                continue
            path = r["files"][entry["f"]]
            if path not in files:
                files.append(path)
            made = command(name, entry, documented) | {"f": files.index(path), "in": []}
            made = found.setdefault(name, made | ({"again": 1} if entry.get("again") else {}))
            made["in"] += [place for place in entry["in"] if place not in made["in"]]
    return found


def commands(runs, documented):
    """The commands the package defines, those it sets anew, and the files both are in."""
    own, changed, files, ended = {}, {}, [], set()
    # what the run of the file itself says of a command's arguments goes before what another file leaves open
    explained = lambda name, entry: "tag" in entry or not any(
        "tag" in r["defs"].get(name, ()) for r in runs.loaded.values()
    )
    for r in runs.loaded.values():
        for name, entry in r["defs"].items():
            anew = runs.sets_anew(r, name)
            if anew and r.get("checked") != CHECKED:
                continue  # whether its meaning is another one is not known yet
            ends = entry.get("tag") == "environment" and name.startswith("\\end") and "\\" + name[4:] in r["defs"]
            if ends and entry.get("by") == "\\newenvironment":
                ended.add("\\" + name[4:])  # it wrote both
            if ends or not public(name) or not explained(name, entry):
                continue
            path = r["files"][entry["f"]]
            if had := own.get(name) or changed.get(name):
                if files[had["f"]] == path:  # what this run tells of the same definition and the first one not
                    for field, value in command(name, entry, documented).items():
                        had[field] = had.get(field) or value
                continue
            if path not in files:
                files.append(path)
            (changed if anew else own)[name] = command(name, entry, documented) | {"f": files.index(path)}
    own |= only_inside(runs, documented, own | changed, files)
    for row in (*own.values(), *changed.values()):
        if row["n"] in ended:
            row.setdefault("k", "environment")
    return own, changed, files


def named_files(runs, kernels):
    """`{name: what its own page shows}` by name, of the styles and classes, what documents load by name."""

    def about(path, record):
        ident = record["ident"].get(Path(path).stem) or record["ident"].get(Path(path).name, "")
        facts = {"ident": ident, "loads": loaded_by(record), "engines": engines_of(record)}
        facts |= {k: v for k, v in releases_of(runs, path).items() if k in ("versions", "works", "ran")}
        facts["tls"] = {str(a): c for a, c in changes_of(runs, kernels, path) if c and any(map(c.get, CHANGES))}
        return {k: v for k, v in facts.items() if v}

    named = {Path(f).name: about(f, r) for f, r in sorted(runs.loaded.items()) if Path(f).suffix in STYLE}
    return dict(sorted(named.items()))


def with_owners(cmds, runs):
    """Adds to each command `o`, the places by name in [`named_files`] of those that define it without another that
    does."""
    loads = {f: r for f, r in sorted(runs.loaded.items()) if Path(f).suffix in STYLE}
    reads = {f: loads.keys() & set(r["files"]) - {f} for f, r in loads.items()}
    order = {name: i for i, name in enumerate(sorted({Path(f).name for f in loads}))}
    for command in cmds if len(order) > 1 else ():
        having = {f for f, r in loads.items() if command["n"] in r["defs"]}
        first = [f for f in having if not any(g in reads[f] and f not in reads[g] for g in having)]
        command["o"] = sorted({order[Path(f).name] for f in first})


def loaded_with(path, record):
    """The preamble that loads a file not loaded by its own name: the one its run needed, else that of what it extends."""
    extended = extension(path)
    return record.get("via") or (extended and extended[0])


AGAIN = "already-loaded", "reconfigured"  # asked for a file that is not read for it


def loaded_by(record):
    """`[kind, name, by, date, `[`load_state`]`]` of what a load reads beside plain files."""
    read = {(kind, n) for kind, n, _, _, status, *_ in record["loads"] if status == "read"}
    return [
        [kind, n, by or "", day(version), load_state(status, certain)]
        for kind, n, by, version, status, depth, certain in record["loads"]
        if n and depth and kind != "input" and (status not in AGAIN or (kind, n) in read)
    ]


def keys_of(runs):
    """The keys, each as the first file has it."""
    keys = {}
    for r in runs.loaded.values():
        for k in r.get("keys", []):
            keys.setdefault(k["key"], k)
    return [{"n": n} | {k: v for k, v in key.items() if k != "key"} for n, key in sorted(keys.items())]


def state(said, elsewhere):
    """An [`answer`] on a page, `ANSWER` or `ANSWER: MESSAGE`, with the file and line that raise the error.
    `elsewhere`: another engine loads the same file, so that it is this one that refuses it."""
    kind = Answer.REFUSES if said["answer"] == Answer.ERROR and elsewhere else said["answer"]
    place = " ({}, line {})".format(*said["at"]) if "at" in said else ""
    return f"{kind}: {on_one_line(said['error'], 200)}{place}" if "error" in said else str(kind)


def program(engine, form):
    """The program that runs a format in an engine."""
    return LATEX_OF[engine] if form == "latex2e" else engine if form == "plain" else form


def engines_of(record):
    """`{program: `[`state`]`}` of the engines a file was loaded in."""
    form, elsewhere = record["form"], bool(loading(record))
    return {program(engine, form): state(said, elsewhere) for engine, said in record["said"].items()}


def load_state(status, certain):
    """Whether a load of a run read its file. One on a path the run could not decide may not be made at all."""
    if status != "read" and status not in AGAIN:
        return "missing"
    return "read" if certain else "undecided"


def used_files(runs):
    """`{style or class: the option that loads it, "" where the run did}` of what the package's own files load."""
    own = {Path(f).stem for f, _, _ in runs.runs}
    ending = lambda kind: ".cls" if kind == "class" else ".sty"
    used, optional = set(), {}
    for r in runs.loaded.values():
        used |= {
            n + ending(kind)
            for kind, n, by, *_, certain in r["loads"]
            if by in own and certain and kind in ("class", "package")
        }
        for row in (r.get("model") or {}).get("rows", ()):
            optional |= {f: row["feature"] for f in row.get("loads", ()) if f.endswith((".sty", ".cls"))}
    return dict(sorted((optional | dict.fromkeys(used, "")).items()))


def loads_of(pages):
    """`{style or class: {package that loads it: the option that does, "" for none}}`, as satex's runs of the `pages`
    show."""
    found = collections.defaultdict(dict)
    for user, page in sorted(pages.items()):
        for file, option in page["uses"].items():
            found[file][user] = option
    return dict(found)


def users_of(pages, packages):
    """[`loads_of`] by the package that has the files, without its own loads."""
    holder = {}
    for name, package in packages.items():
        holder |= {Path(f).name: name for f in own_files(package) if Path(f).name not in holder}
    users = collections.defaultdict(dict)
    for file, loaded_by in loads_of(pages).items():
        for user, option in loaded_by.items():
            if (of := holder.get(file)) and of != user:
                users[of][user] = option if users[of].get(user, option) else ""
    return dict(users)


def history_of(runs):
    """[`releases_of`] a package: in each release its main file. Where that one has no run there, as a release from
    before it or one not yet reached, the file that would be the main one of those that have."""
    ran = collections.defaultdict(list)
    for f, y, stage in sorted(runs.runs):
        if stage == "load" and "failed" not in runs.runs[f, y, stage]:
            ran[y].append(f)
    mains = {
        y: runs.main
        if runs.main in ran[y]
        else main_file(runs.package, [f for f in ran[y] if f not in runs.parts] or ran[y], runs.users)
        for y in runs.years
        if ran[y]
    }
    # where the main file of a release says no version or date, the file of the package's name may
    named = {y: f for y, of in ran.items() for f in of if Path(f).stem.lower() == runs.package.lower()}
    said = {f: releases_of(runs, f) for f in {runs.main, *mains.values(), *named.values()}}
    out = {k: {} for k in said[runs.main] if k != "ran"}
    for y, f in mains.items():
        for k, of in out.items():
            for g in (f, named.get(y) if k in ("versions", "dates") else None):
                if g and str(y) in said[g][k]:
                    of[str(y)] = said[g][k][str(y)]
                    break
    return out | {"ran": list(mains)}


def analysis_of(runs):
    """Of what the facts are: `by` the program, `version` and `rev` of the package. `day`, that of the main
    file's load, and `took`, the seconds of all runs, tell of the collection: a pack keeps them apart. An old run
    without a day has none."""
    newest = [r for (_, y, _), r in runs.runs.items() if y == runs.newest and "failed" not in r]
    return {
        "by": runs.first.get("program"),
        "version": version_of(runs.first.get("ident", {}).get(Path(runs.main).stem, "")),
        "rev": runs.first.get("rev"),
        "day": runs.first.get("day"),
        "took": round(sum(r.get("s", 0) for r in newest), 1),
    }


CHANGES = ("gone", "sig", "new")


def changes_of(runs, kernels, file):
    """`(year, {to, gone, sig, new})` of a file, what changed up to the next release run, None where that is open."""
    years = [y for y in runs.years if (file, y, "load") in runs.runs]
    for a, b in itertools.pairwise(years):
        old, new = runs.runs[file, a, "load"], runs.runs[file, b, "load"]
        change = compared(old, new, kernels.get(b, ()), (a, b))
        yield a, None if change is None else {"to": b} | change


def changes(runs, kernels):
    """[`changes_of`] all files as `{year: …}`, without the years whose main file leaves it open."""
    found, unknown = {}, set()
    for f in runs.loaded:
        for year, change in changes_of(runs, kernels, f):
            if change is None:
                if f == runs.main:
                    unknown.add(str(year))
                continue
            all_files = found.setdefault(str(year), {"to": change["to"]} | {kind: [] for kind in CHANGES})
            # a file without a run in between spans more releases: the step reaches as far as its longest
            all_files["to"] = max(all_files["to"], change["to"])
            for kind in CHANGES:
                all_files[kind] += [n for n in change[kind] if n not in all_files[kind]]
    return {a: t for a, t in found.items() if a not in unknown}


def lint_run(runs):
    """What the lint of the main file cost and whether it came to its end, None without one."""
    r = runs.runs.get((runs.main, runs.newest, "lint"))
    if not r or "failed" in r or not r["stats"].get("cpu"):
        return None
    stats = r["stats"]
    run = {"steps": stats["steps"], "ms": max(1, round(stats["cpu"] * 1000)), "complete": not stats["exhausted"]}
    return run | ({"stopped": stats["stopped"]} if stats.get("stopped") else {})


def on_one_line(text, length):
    return re.sub(r"\s+", " ", text)[:length]


def releases_of(runs, file):
    """What the load of a file says in each release."""
    stem = Path(file).stem
    out = {k: {} for k in ("versions", "dates", "works", "years", "why")}
    for y, r in runs.by_year(file):
        year, ident = str(y), r.get("ident", {}).get(stem, "")
        out["versions"][year], out["dates"][year] = version_of(ident), day(ident)
        error = r["errors"][0][0] if r["errors"] else ""
        if not unsettled(r):
            out["works"][year] = on_one_line(error, 120) if error else "ok"
            count = sum(public(n) and not runs.sets_anew(r, n) for n in r["defs"])
            out["years"][year] = [not error, count]
        if out["works"].get(year) != "ok":
            out["why"][year] = [on_one_line(error, 100).strip(), takes(r), *([r["tex"]] if r.get("tex") else [])]
    return {k: {y: v for y, v in of.items() if v} for k, of in out.items()} | {
        "ran": [y for y, _ in runs.by_year(file)]
    }


def missing(page, first):
    """What no run found out of the package yet."""
    explained = first.get("depth", Depth.EXPLAINED) > Depth.LOADED
    if explained and first.get("unexplained"):
        explained = any("tag" in entry for entry in first["defs"].values())
    had = {"signatures": explained, "lint": page.get("lint") is not None}
    return [what for what, there in had.items() if not there]


def package_page(package, records, years, kernels, revisions={}):
    """The page data of one package from `{(file, year, stage): record}`, and the numbers the totals need.
    `revisions` has its revision in each."""
    runs = PackageRuns(package, records, years)
    if not runs.main:
        return None
    first, name, loaded = runs.first, Path(runs.main).name, runs.loaded.values()
    documented = {}
    for (_, y, stage), r in runs.runs.items():
        if y == runs.newest and stage == "inside":
            documented |= r.get("docs", {})
    for r in loaded:
        documented |= r.get("docs", {})
    own, changed, files = commands(runs, documented)
    with_owners([c for c in (*own.values(), *changed.values()) if "in" not in c], runs)
    effects = collections.Counter((f"catcode of {c}", what) for r in loaded for c, _, what in r["catcodes"] if c != "@")
    page = {
        "tl": runs.newest,
        "main": name,
        "ident": first["ident"].get(Path(name).stem, ""),
        "files": files,
        "cmds": listed_first(own),
        "changed": listed_first(changed),
        "unexplained": sum("k" not in command for command in (*own.values(), *changed.values())) or None,
        "internal": sum(not public(n) for r in loaded for n in r["defs"]),
        "loads": loaded_by(first),
        "own": named_files(runs, kernels),
        "redefines": sorted({n for r in loaded if r.get("checked") == CHECKED for n in r["redefines"]}),
        "effects": [[what, how, count] for (what, how), count in sorted(effects.items())],
        "uses": used_files(runs),
        "tagging": first["tagging"].get(name),
        "engines": engines_of(first),
        "shell": first["shell"] or None,
        "built": first.get("built"),
        "tls": changes(runs, kernels),
        "issues": [],
        "untried": sum(
            len(r.get("untried", ())) for (_, y, stage), r in runs.runs.items() if (y, stage) == (runs.newest, "inside")
        )
        or None,
        "unsure": package != KERNEL
        and any(r.get("checked") != CHECKED and any(map(public, r["redefines"])) for r in loaded),
    }
    page |= history_of(runs) | {
        "keys": keys_of(runs),
        "analyzed": analysis_of(runs),
        "models": history(records, revisions),
    }
    if run := lint_run(runs):
        page["run"] = run
        if (findings := lint_of(runs)) is not None:
            page |= {"lint": findings[:100], "lintAll": len(findings)}
    # how each file is loaded that is not loaded by its name, and what a file says it needs
    of_stage = lambda stage: [r for (_, y, s), r in records.items() if y == runs.newest and s == stage]
    page["programs"] = merged(of_stage("shell"), of_stage("inside"))
    page["via"] = {Path(f).name: how for f, r in runs.loaded.items() if (how := loaded_with(f, r))}
    page["demands"] = first.get("demanded") or (demand(first["errors"]) if not unsettled(first) else "") or None
    if first["engine"] != "pdftex":
        page["runsin"] = [LATEX_OF[engine] for engine in loading(first)]
        page["only"] = page["runsin"][0] if len(page["runsin"]) == 1 else None
    # a name one of the package's files lost and another has now did not go
    for t in page["tls"].values():
        if t["to"] == runs.newest:
            t["gone"] = [n for n in t["gone"] if n not in own and n not in changed]
    page["unchecked"] = missing(page, first) or None
    return page
