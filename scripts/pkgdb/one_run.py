"""What one run says of one file of a package, reduced to the kept record."""

import collections
import json
from pathlib import Path

from .loaders import demand, document, format_file, met, preamble_of, preceded, tex_says
from .machine import Cut
from .running import RAISED, left, meaning
from .schema import KERNEL, PROGRAMS, Answer, public
from .tree import extension, opening

BRIEF = 30  # seconds of computing for the question what a few names mean


PROMPTED = "! LaTeX Error: File "
AT_ONCE, FIRST, LAST = (
    32,
    12,
    45,
)  # commands of one question, its seconds at first, and those of a single command at the end


# the ends of the sentence by which satex says that it dropped a path, after the error that path raised
DROPPED = tuple(
    f"{how} was dropped: the document is assumed to compile" for how in ("", " (approximated: may be spurious)")
)


def raised(got, sure=False):
    """The errors of a run, as `[message, file, line]`, `sure` those alone that come of no approximation, without those of a path satex dropped, the document assumed to
    compile: what it met there stays among the occurrences."""
    dropped = {
        (r.get("file"), r.get("line"), r["message"])
        for r in got.get("diagnostics", ())
        if r.get("code") == "assumed-compiles"
    }
    out = []
    for r in got["occurrences"]:
        if r["kind"] != "message" or sure and r.get("possible"):
            continue
        message = r["key"]
        if r.get("detail") not in RAISED:
            # LaTeX asks for a file that is not there in a prompt, not with `\errmessage`
            if not message.lstrip().startswith(PROMPTED):
                continue
            message = message.strip().removeprefix("! ").split("\n")[0]
        if any((r["file"], r.get("line"), f"a path raising {r['key']}{end}") in dropped for end in DROPPED):
            continue
        out.append([message[:300], r["file"], r.get("line") or 0])
    return out


LUA = ("lua-output", "lua-function")  # what satex says where it cannot tell what Lua gives
UNKNOWN = "\x02"  # stands in a message for a value satex could not tell


def doubt(got):
    """What satex could not follow in a run whose errors may come of that alone, None if nothing."""
    errors = raised(got)
    lines = {(file, line) for _, file, line in errors}
    for r in got["diagnostics"]:
        near = r.get("code", "").startswith("undecided-") and (r.get("file"), r.get("line")) in lines
        if near or r.get("code") in LUA:
            return r["message"]
    if any(UNKNOWN in message for message, *_ in errors):
        return "a value in the message is not known"
    return None if raised(got, sure=True) else f"may raise: {errors[0][0].splitlines()[0]}"


def answer(got, why=""):
    """What a run says of its file under its engine, `why` where it did not end."""
    if got is None:
        return {"answer": Answer.OPEN, "error": why[:300]}
    if not (errors := raised(got)):
        return {"answer": Answer.LOADS}
    if unknown := doubt(got):
        return {"answer": Answer.OPEN, "error": unknown}
    message, file, line = raised(got, sure=True)[0]
    return {"answer": Answer.ERROR, "error": message, "at": [file, line]}


def reduced(got, own, kernel, dist):
    """A load's records cut to the facts of the package's `own` files: what it defines, and what it changes besides."""
    rel = lambda r: (r.get("path") or "").removeprefix(f"{dist}/")
    mine = lambda r: rel(r) in own
    files, others, defs, redefined = [], set(), {}, set()
    # the keys that a load made and another file of the tree writes, by that file: its package's page shows them
    elsewhere = collections.defaultdict(set)
    for r in got.get("keys", []):
        writer = r.get("defined") or {}
        if writer and not mine(writer) and not r.get("internal") and rel(writer) != (writer.get("path") or ""):
            elsewhere[rel(writer)].add(r["key"])
    for r in got["side-effects"]:
        name = r["name"]
        if r["tag"] == "variable-definition":
            if not mine(r):
                others.add(name)
                continue
            if rel(r) not in files:
                files.append(rel(r))
            if name in others:
                redefined.add(name)
            defs[name] = {"f": files.index(rel(r)), "l": r["line"]}
    for r in got.get("definitions", []):
        if mine(r):
            if rel(r) not in files:
                files.append(rel(r))
            d = defs.setdefault(r["name"], {"f": files.index(rel(r)), "l": r["line"]})
            if public(r["name"]) and r.get("body") is not None:  # the last one counts
                d["h"] = meaning(r)
    files += [rel(r) for r in got["files"] if mine(r) and rel(r) not in files]
    # how deep a load is depends on what satex had in its caches, whether the document asked for it does not
    # a hook's load has no depth either, but does not stand where the run's first load, its own, does
    start = next((r["file"] for r in got["dependencies"]), None)
    nested = lambda r: int(bool(r.get("depth")) or r["file"] != start)
    return {
        "files": files,
        "defs": defs,
        "redefines": sorted(redefined | defs.keys() & kernel),
        "others": sorted(others - kernel - set(defs)),
        "ident": {r["key"]: r["detail"] for r in got["occurrences"] if r["kind"] == "identification"},
        "errors": raised(got),
        "loads": [
            [r["kind"], r["name"], r["by"], r.get("provided") or "", r["status"], nested(r), int(r["certain"])]
            for r in got["dependencies"]
        ],
        "catcodes": [[r["key"], r["kind"], r["detail"]] for r in got.get("catcodes", [])],
        "keys": [
            {k: r[k] for k in ("key", "kind", "default", "choices", "argument") if r.get(k)}
            for r in got.get("keys", [])
            # `defined` is where it is written, `path` may be the load that made it
            if mine(r.get("defined") or r) and not r.get("internal")
        ],
        "elsewhere": {file: sorted(keys) for file, keys in sorted(elsewhere.items())},
        "tagging": {r["name"]: r["detail"] for r in got.get("tagging", []) if r["kind"] == "status"},
    }


EXPLAINED = (
    "tag",
    "args",
    "does_from",
    "parameters",
    "signature",
    "effective",
    "usage",
    "takes",
    "certain",
    "does",
    "documentation",
    "types",
    "error",
    "when",
    "creates",
    "expands",
    "value",
    "redefined",
    "by",
    "fam",
)


def with_families(queries, names):
    """`queries` and the one for the key families that the arguments of `names` read, `fam` of each by [`explained`]."""
    return [*queries, {"type": "options", "names": names}]


def explained(got):
    """The rows of `explain`, each with its key families."""
    families = {}
    for r in got.get("options", []):
        families.setdefault(r["for"], []).append(r["family"])
    return [r | ({"fam": families[r["name"]]} if r["name"] in families else {}) for r in got["explain"]]


def definition(record, name):
    """A name with the file that defines it: the same in every run that loads this file."""
    return name, record["files"][record["defs"][name]["f"]]


def told_before(record, before):
    """`{name: what it is}` of the commands `before` explained and `record` has with the same definition."""
    old = (before or {}).get("defs", {})
    same = [n for n, d in record["defs"].items() if "tag" in old.get(n, ()) and d.get("h") == old[n].get("h")]
    return {n: {k: v for k, v in old[n].items() if k in EXPLAINED} for n in same}


def explain(runner, tree, full, own, record, limit, root, dirs=(), batches=(), engine="pdftex", known=(), before=None):
    """Adds what each command for users is, documented ones first, then those of the first files, for `limit` seconds
    of computing. The number left out is `unexplained`. What another file's run explained is `known`,
    as [`definition`]s. What the record `before` of the same files tells of a command is asked last, and stays where the
    time ends first: how far a run gets is no fact of the package."""
    manual, defs = record.get("docs", {}), record["defs"]
    said = {n for n in defs if definition(record, n) in known}
    told = told_before(record, before)
    todo = sorted(
        (n for n in defs if public(n) and "tag" not in defs[n] and n not in said),
        key=lambda n: (n in told, n[1:] not in manual, n in record["redefines"], defs[n]["f"], n),
    )
    # small parts, and little time at first: one command can take longer than all the others of its package
    parts, dear, used = [todo[i : i + AT_ONCE] for i in range(0, len(todo), AT_ONCE)], [], 0
    while (parts or dear) and used < limit:
        names, seconds = (parts.pop(0), FIRST) if parts else ([dear.pop(0)], LAST)
        more, _, cpu = runner.ask(
            tree,
            full,
            with_families([{"type": "explain", "names": names}], names),
            engine,
            min(seconds, limit),
            dirs=dirs,
            batches=batches,
            probe=True,
        )
        used += cpu
        if more is None:
            if len(names) > 1:
                size = max(1, len(names) // 4)
                parts[:0] = [names[i : i + size] for i in range(0, len(names), size)]
            elif seconds == FIRST:
                dear.append(names[0])
            continue
        for r in explained(more):
            at = (r.get("path") or "").removeprefix(f"{root}/")
            # a command only the preamble may use has a second record, the error it is in the document
            if r["name"] in defs and "tag" in r and "tag" not in defs[r["name"]] and at in own:
                if at not in record["files"]:
                    record["files"].append(at)
                defs[r["name"]] |= {"f": record["files"].index(at), "l": r["line"]} | {
                    k: r[k] for k in EXPLAINED if r.get(k) not in (None, "", [])
                }
        for n in names:  # one the file may define on another path, or that another file has taken over since
            if "tag" not in defs[n]:
                del defs[n]
    found = any("tag" in defs.get(n, ()) for n in todo if n not in told)
    record["ended"] = not (parts or dear) or not found
    for n in told.keys() & defs.keys():
        if "tag" not in defs[n]:
            defs[n] |= told[n]
    left(record, sum(public(n) and "tag" not in d for n, d in defs.items() if n not in said))


def sure(findings):
    """The findings of a lint that hold whatever the run could not decide. None: this satex does not say which."""
    if any("unsure" not in f for f in findings):
        return None
    return [
        [f["severity"], f["code"], f["category"], f["file"], f["line"], f["message"][:400], f["name"]]
        for f in findings
        if not f["unsure"]
    ]


def linted(got, err):
    """A lint run's findings and, from its last line of stderr, what it cost."""
    line = next((l for l in reversed(err.splitlines()) if l.startswith("{")), "{}")
    stats = json.loads(line)
    return {
        "stats": {
            k: stats.get(k) for k in ("steps", "seconds", "exhausted", "stopped", "forks", "limits_hit", "phases_ms")
        },
        "lint": sure(got),
    }


def cost(got, err, cpu):
    """A lint run's facts, its cost as processor time: the clock says how busy the machine was."""
    record = linted(got, err)
    record["stats"]["cpu"] = round(cpu, 3)
    return record


CHECKED = 2  # what [`confirm`] does, counted up when it does more
ASKED = 2  # what a load that fails is asked again, counted up when it is asked more: such a record is made anew


def made_last(got):
    """`(name, file)` of each name a run leaves, the file the one that defined it last, "" where none did."""
    last = {r["name"]: r.get("path") or "" for r in got["definitions"]}
    return [(r["name"], last.get(r["name"], "")) for r in got["scope"]]


def confirm(runner, tree, path, own, record, scope=()):
    """Keeps of the names a load seems to define those that are the package's behind it, and of the ones it seems to
    redefine those whose meaning is another one there: a `\\providecommand` of a name there is does nothing, and what
    is set for a while or in a group is gone. `scope`, what the load left, tells most of it: only the meaning of a
    command there was before takes a second run. Leaves the record as it is where that did not end."""
    full, defs, engine = runner.start(tree, path), record["defs"], record["engine"]
    again = [n for n in record["redefines"] if public(n)]
    unseen = [n for n, d in defs.items() if public(n) and n not in again and "tag" not in d]
    after, before = {}, {}
    left_in = {n: f.removeprefix(f"{tree.dist}/") for n, f in scope}
    names = again + unseen
    if scope:
        after = {n: "" for n in unseen if left_in.get(n) in own}
        names = [n for n in again if left_in.get(n) in own] + [n for n in unseen if left_in.get(n) == ""]
    if names:
        got, _, _ = runner.ask(tree, full, [{"type": "explain", "names": names}], engine, BRIEF)
        if got is None:
            return
        for r in got["explain"]:
            if (r.get("path") or "").removeprefix(f"{tree.dist}/") in own and r.get("tag") != "undefined":
                after.setdefault(r["name"], meaning(r))
        before = runner.meanings(tree, engine, again, opening(path)[0]) if again else {}
    record["redefines"] = [n for n in again if n in after and after[n] not in before.get(n, [])]
    gone = {n for n in again if n not in record["redefines"]} | {n for n in unseen if n not in after}
    for n in gone:
        defs.pop(n, None)
    record["others"] = sorted({*record["others"], *again} - set(defs))
    record |= {"checked": CHECKED, "passing": sorted(gone)}


def lost(old, new):
    """The commands for users of one release's record that another's does not define."""
    return (
        {n for n, d in old["defs"].items() if public(n) and ("l" in d or "tag" in d)}
        - set(new["defs"])
        - set(new["others"])
    )


def described(runner, tree, package, path, record, limit):
    """Adds the manual's words on the commands. One that was cut off is not there, and asked again."""
    if "docs" in record:
        return
    asked = [{"type": "docs", "filter": f"from={package}"}]
    if got := runner.ask(tree, runner.start(tree, path), asked, record["engine"], limit)[0]:
        record["docs"] = {r["name"]: [r["audience"], (r.get("text") or "")[:300]] for r in got["docs"]}


def lint_run(runner, tree, path, own, limit):
    """The kept record of a lint, in the engine and with the settings of its load."""
    full, form = runner.start(tree, path), opening(path)[0]
    settings = {"engine": runner.engines.get(str(full), "pdftex"), "kernel": form} | runner.setup.get(str(full), {})
    got, err, cpu = runner.run(tree, ["lint", "--format", "json", "--stats-json", "-f", str(full)], limit, settings)
    if got is None:
        return {"failed": err[:300]}
    record = cost(got, err, cpu)
    if record["stats"]["exhausted"]:
        return {"failed": "stopped at a limit"}
    return record | {"own": sorted({f["file"] for f in got} & {Path(f).name for f in own})}


LOAD = ("side-effects", "files", "occurrences", "dependencies", "diagnostics")


JAPANESE = {"eptex": "platex", "euptex": "uplatex"}  # each with the folder of the LaTeX made for it


def engines_of(tree):
    """The engines beside pdfTeX that satex can load a LaTeX file in."""
    return ["xetex", "luatex", *(e for e, folder in JAPANESE.items() if (tree.dist / "tex" / folder / "base").is_dir())]


def elsewhere(ask, engines, here, every=True):
    """`{engine: `[`answer`]`}`, `here` that in pdfTeX, `ask(engine)` a run in another. A file that no engine before
    them loads is not asked in those of Japanese. Without `every` the first engine that loads it is the last."""
    said = {"pdftex": here}
    for engine in engines:
        works = any(of["answer"] == Answer.LOADS for of in said.values())
        # one that refuses may well be made for another format
        if works and not every or not works and engine in JAPANESE and not demand([[here.get("error", "")]]):
            break
        got, why, _ = ask(engine)
        said[engine] = answer(got, why)
    return said


SHELL = {"shell_escape": "full"}
ERRORS = [{"type": "occurrences"}]  # what [`answer`] goes by


def engines_run(runner, tree, path, loaded, limit):
    """The answers for a file for plain TeX under each engine that runs that format and that its load has not asked,
    `loaded` the load's record. An engine without a kernel gets no answer: it is not analyzed yet. None is left out
    for what another says, a file may be made for pTeX alone."""
    full, form = runner.start(tree, path), opening(path)[0]
    settings = SHELL if loaded.get("shell") else {}
    said = {}
    for engine in PROGRAMS[form]:
        if engine in loaded.get("said", {}):
            continue
        try:
            runner.kernel(tree, engine, form)  # built before, on no file's time
        except Cut:
            continue
        got, why, _ = runner.ask(tree, full, ERRORS, engine, limit, more=settings)
        said[engine] = answer(got, why)
    return {"form": form, "said": said}


def by_a_document(runner, tree, path, said, settings, limit):
    """`said` with `ok` for each engine in which the file fails by itself and loads from a document, as TeX reads it:
    satex run on the file has its name for `\\jobname`."""
    at = runner.written(tree, path.replace("/", "~") + "~doc", "latex2e", document(path))
    for engine, of in said.items():
        if of["answer"] == Answer.ERROR:
            got = runner.ask(tree, at, ERRORS, engine, limit, more=settings)[0]
            if got is not None and not raised(got):
                said[engine] = {"answer": Answer.LOADS}
    return said


def tried(runner, tree, full, form, queries, limit):
    """`(rows, engine, settings, `[`elsewhere`]`)` of a load in pdfTeX, with a shell where it raises an error without
    one, else in the first other engine that loads the file. The rows are the reason where there are none."""
    ask = lambda engine, settings, asked=queries: runner.ask(tree, full, asked, engine, limit, more=settings)
    got, why, _ = ask("pdftex", {})
    if got is None:
        return why, "pdftex", {}, {}
    settings, shelled = {}, {}
    if raised(got):
        with_shell, why, _ = ask("pdftex", SHELL)
        if with_shell is not None and not raised(with_shell):
            got, settings = with_shell, SHELL
        else:  # kept: the error without a shell may ask for one, which tells nothing of what stops the load with it
            shelled = {"shell": answer(with_shell, why)}
    said = {"pdftex": answer(got) | shelled}
    if form == "latex2e":
        brief = lambda engine: ask(engine, settings, ERRORS)
        said = elsewhere(brief, engines_of(tree), said["pdftex"], tree.year == runner.newest)
    loads = next((engine for engine, of in said.items() if of["answer"] == Answer.LOADS), "pdftex")
    if loads != "pdftex" and (there := ask(loads, settings)[0]):
        return there, loads, settings, said
    return got, "pdftex", settings, said


def load_run(runner, tree, package, path, own, limit):
    """The kept record of a load, as it is [`tried`]."""
    full, form = runner.start(tree, path), opening(path)[0]
    # the whole scope looks up each name's description, four times the work of the load
    queries = [{"type": q} for q in (*LOAD, "definitions")] + [{"type": "scope", "lean": True}]
    if tree.year == runner.newest:
        queries += [{"type": q} for q in ("catcodes", "keys", "tagging")]
    got, engine, settings, said = tried(runner, tree, full, form, queries, limit)
    via = runner.via.get((tree.year, path)) or (extended := extension(path)) and extended[0]
    asked, used = None, None
    # one that does not load is loaded once more, with what it asks for where satex names that, or after what its
    # message names
    if not isinstance(got, str) and (errors := raised(got)) and not via:
        wish = demand(errors)
        text = met(runner, tree, path, wish, limit) if wish and path.endswith((".sty", ".cls")) else None
        if text := text or preceded(runner, path, errors[0][0]):
            full = runner.written(tree, path.replace("/", "~") + "~met", form, text)
            again = tried(runner, tree, full, form, queries, limit)
            if not isinstance(again[0], str) and not raised(again[0]):
                (got, engine, settings, said), via, asked, used = again, preamble_of(text), wish or errors[0][0], text
    names, kernel = runner.kernel(tree, engine, form)
    if isinstance(got, str):
        return {"kernel": kernel, "failed": got[:300]}
    loads_so = False
    if raised(got) and not via and not demand(raised(got)) and path.endswith((".sty", ".cls")):
        by_a_document(runner, tree, path, said, settings, limit)
        loads_so = said[engine]["answer"] == Answer.LOADS
    record = {"kernel": kernel, "form": form, "engine": engine, "said": said, "shell": bool(settings)}
    record |= reduced(got, own, names, tree.dist) | {"met": True}
    record |= {"via": via} if via else {}
    record |= {"demanded": asked} if asked else {}
    record |= {"errors": []} if loads_so else {}
    record["asked"] = ASKED
    if record["errors"] and path.endswith(".tex") and format_file(runner, tree, path, settings, limit):
        record |= {"errors": [], "built": True}
        said[engine] = {"answer": Answer.LOADS}
    if record["errors"]:
        text = used or opening(path)[1] or document(path)  # what satex reads: None is a style or class by itself
        if verdict := tex_says(runner, tree, text, engine, form, BRIEF):
            record["tex"] = verdict
    set_up(runner, tree, path, record)
    if package != KERNEL:
        confirm(runner, tree, path, own, record, made_last(got))
        # what else is there, however it came: an older release's command among it is not gone
        left_over = {r["name"] for r in got["scope"] if public(r["name"])} - {*record["defs"], *record["others"]}
        record["there"] = sorted(left_over - names)
    left(record, sum(public(n) for n in record["defs"]))
    return record


def set_up(runner, tree, path, record):
    """Gives the further runs of a file the engine and the settings of its kept load."""
    full = str(runner.start(tree, path))
    if via := record.get("via"):
        runner.via[tree.year, path] = via
        full = str(runner.start(tree, path))
    runner.engines[full] = record["engine"]
    if record["shell"]:
        runner.setup[full] = SHELL
