"""The feature models: which options and keys a file of a package has in a release, and the rules between them."""

import collections
import itertools
from pathlib import Path

from .schema import NOT_RUN
from .tree import STYLE, extension

# what the document around it decides, and what `path` and `group` say already
LEFT_OUT = {"package", "file", "col", "value", "applied", "alternatives"}


def row_of(record):
    """A feature without its empty fields. A row without `effects` is exact: every other one says how sure it is."""
    row = {k: v for k, v in record.items() if k not in LEFT_OUT and v not in (None, False, "", [])}
    if row.get("effects") == "exact":
        del row["effects"]
    return row


def asked(runner, tree, path):
    """The document that asks for the model of `path` and the name it asks for. The document loads nothing, so satex
    keeps its run, but is the file itself where another has its name: the one in the folder of the document is found
    first. A file that extends a package is asked for as a style that loads it."""
    if extended := extension(path):
        style = runner.cache / "starts" / str(tree.year) / f"extends-{Path(path).name.replace('.', '-')}.sty"
        style.parent.mkdir(parents=True, exist_ok=True)
        style.write_text(extended[0].replace("\\usepackage", "\\RequirePackage") + "\n", encoding="utf-8")
        return style, style.name
    alone = runner.files_named(tree)[Path(path).name] == 1
    return runner.bare(tree, "latex2e") if alone else runner.start(tree, path), Path(path).name


def has_model(path):
    """Whether satex can be asked for the options and keys of a file: a style, a class, what extends a package."""
    return Path(path).suffix in STYLE or extension(path) is not None


def with_kernel(runner, tree, engine):
    """Builds the kernel the query needs, another than that of the loads, before a file's time limit has to pay for
    it."""
    key = (tree.year, engine, "feature-model")
    with runner.turn(*key):
        if key not in runner.warm:
            article = runner.bare(tree, "latex2e")
            query = ["query", "feature-model", article.name, "--format", "json", "-f", str(article)]
            runner.warm[key] = runner.run(tree, query, 900, {"cache.document": True, "engine": engine})


def feature_model(runner, tree, file, name, limit, settings):
    """`rows`, or `open`, why there is no whole model. `file` is the start of the run that asks."""
    with_kernel(runner, tree, settings["engine"])
    query = ["query", "feature-model", name, "--format", "json", "-f", str(file)]
    records, why, _ = runner.run(tree, query, limit, settings | {"cache.document": True})
    return {"rows": [row_of(r) for r in records]} if isinstance(records, list) else {"open": why[:300]}


def better(old, new):
    """A model made anew, or the `old` one where that is whole and the new one is not."""
    return old | {"again": new["open"]} if "open" in new and "rows" in (old or {}) else new


def due(path, record, longer):
    """Whether the load of the file `path` still lacks its model, or may have it with `longer` time."""
    if not has_model(path) or "defs" not in record:
        return False
    model = record.get("model")
    return model is None or "open" in model and longer


def history(runs, revisions):
    """`{file: {models, in, open, use}}` of a package's `{(file, year, stage): record}`: each model once, `in` the
    place of each release's in `models`, and `open`, why a release has none. Releases with the same of its
    `revisions`, `{year: number}`, have the same files and so one model, the newest. `use`: the [`extension`] a file
    is."""
    found = collections.defaultdict(dict)
    for (path, year, stage), record in sorted(runs.items()):
        if stage == "load" and has_model(path):
            found[Path(path).name][year] = record.get("model") or {"open": record.get("failed", NOT_RUN)}
    uses = {Path(path).name: extension(path) for path, _, _ in runs}
    files = {}
    for name, by_year in found.items():
        of = files[name] = {"models": [], "in": {}, "open": {}} | ({"use": uses[name]} if uses[name] else {})
        how_far = lambda model: ("rows" in model, model.get("open") != NOT_RUN)
        best = {}
        for year, model in by_year.items():
            files_of = revisions.get(year) or year
            best[files_of] = max(model, best.get(files_of, model), key=how_far)
        for year in by_year:
            model = best[revisions.get(year) or year]
            if "open" in model:
                of["open"][str(year)] = model["open"]
                if "satex" in model:
                    of.setdefault("cut", {})[str(year)] = model["satex"]
                continue
            if model["rows"] not in of["models"]:
                of["models"].append(model["rows"])
            of["in"][str(year)] = of["models"].index(model["rows"])
    return files


# what a reader compares. How far satex came with a feature is no change of the package
COMPARED = "type default choices implies applies sets loads passes excludes group initial usage".split()


def by_feature(rows, common):
    """`{feature: row}`, the `group` of each as the others of its choice that are in `common`: a reader sees them, not
    the group's name, and one that came or went is told of by itself."""
    members = collections.defaultdict(set)
    for row in rows:
        for group in row.get("group", ()):
            members[group].add(row["feature"])
    others = lambda row: sorted(set().union(*(members[g] for g in row.get("group", ()))) & common - {row["feature"]})
    return {row["feature"]: row | {"group": others(row) or None} for row in rows}


def steps(history):
    """What changed from one release with a whole model to the next, newest first: `{year, since, added, removed,
    changed}`, `changed` `{feature: {field: [before, after]}}`."""
    years, found = sorted(history["in"], key=int), []
    # in which order satex names what an option sets or loads is no fact about it
    same = lambda a, b: sorted(a) == sorted(b) if isinstance(a, list) and isinstance(b, list) else a == b
    rows = lambda year: history["models"][history["in"][year]]
    names = lambda year: {row["feature"] for row in rows(year)}
    for since, year in itertools.pairwise(years):
        if history["in"][since] == history["in"][year]:
            continue
        was, now = (by_feature(rows(y), names(since) & names(year)) for y in (since, year))
        differs = lambda name: {k: [was[name].get(k), now[name].get(k)] for k in COMPARED}
        changed = {n: {k: v for k, v in differs(n).items() if not same(*v)} for n in now if n in was}
        step = {
            "added": [n for n in now if n not in was],
            "removed": [n for n in was if n not in now],
            "changed": {n: of for n, of in changed.items() if of},
        }
        if any(step.values()):
            found.append({"year": year, "since": since} | step)
    return found[::-1]


def sure(rows):
    """`rows` without the errors of options given alone and the relations of those that raise one: satex tries a key
    without a value, so neither says what the option does. Stopgap until satex decides both."""
    failing = {row["feature"] for row in rows if row.get("errors")}
    kept = []
    for row in rows:
        row = {k: v for k, v in row.items() if k not in ("note", "errors")}
        for relation in ("excludes", "may_exclude", "implies"):
            others = [name for name in row.pop(relation, ()) if name not in failing]
            if others and row["feature"] not in failing:
                row[relation] = others
        kept.append(row)
    return kept


def shown(files):
    """The value of a package's page of [`history`]: `{file: {models, in, open, steps, use}}` of the [`sure`] rows,
    without files that have no options in any release."""
    page = {}
    for name, of in files.items():
        if any(of["models"]):
            of = of | {"models": [sure(rows) for rows in of["models"]]}
            page[name] = of | {"steps": steps(of)}
    return page


def parts(page):
    """`page` of [`shown`] as what a reader sees first, the model of each file's newest release with all else, and what
    is read later: the older models."""
    newest = {name: of["in"][max(of["in"], key=int)] for name, of in page.items()}
    first, later = {}, {}
    for name, of in page.items():
        sizes = [sum(map(is_option, rows)) for rows in of["models"]]
        first[name] = of | {"models": {newest[name]: of["models"][newest[name]]}, "sizes": sizes}
        if older := {at: rows for at, rows in enumerate(of["models"]) if at != newest[name]}:
            later[name] = {"models": older}
    return first, later


def is_option(row):
    """Whether it is one a reader can give, no value or family."""
    return row.get("kind") not in ("choice", "group")


def option_names(page):
    """The names a search finds a package's options and keys by, those of every release."""
    rows = [row for of in page.values() for rows in of["models"] for row in rows]
    # a key of pgfkeys has its whole path, any other the name of the package before it
    short = lambda name: name if name.startswith("/") else name.partition("/")[2]
    named = {short(row["feature"]) for row in rows if is_option(row)}
    return sorted(named - {"", "*"})
