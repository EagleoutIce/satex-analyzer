"""Every name the last pack had and this one has not, unless what it was read from changed. The names are the pack's
own keys and what a list's entry is called, so that a new field is compared unasked."""

import json

from .one_run import JAPANESE
from .package_pages import CREATED

CALLED = ("n", "name", "feature", "id")  # what an entry of a list is called
NAMED = ("cmds", "keys", "changed")  # fields whose entries are one of a kind over all pages
# what says what is not done or wrong, or what one run cost: less of it is no loss
FAULTS = {"analyzed", "issues", "lint", "lintAll", "open", "run", "stopped", "unchecked", "unexplained", "unsure",
          "untried", "why", "missing", "failed", "still", "events", "note", "errors"}


def names(value, at=()):
    """The paths of what `value` holds: keys and entries' names down to a value. A value is named by its field, so that
    another one is no loss."""
    if isinstance(value, dict):
        for k, v in value.items():
            if k not in FAULTS:
                yield from names(v, (*at, str(k)))
    elif isinstance(value, list):
        for v in value:
            if isinstance(v, dict):
                called = next((str(v[k]) for k in CALLED if k in v), "")
                yield from names(v, (*at, called) if called else at)
            elif isinstance(v, list) and all(isinstance(x, str) for x in v):
                yield (*at, " ".join(v[:2]))  # a row without field names: its first two cells say which
            elif isinstance(v, str):
                yield (*at, v)
            else:
                yield from names(v, at)
    if at and value not in (None, "", [], {}):
        yield at


def lost(old, new):
    """The highest paths of `old` that `new` has not."""
    gone = set(names(old)) - set(names(new))
    # a field that lost all its entries is listed by them, so that each can be looked for elsewhere
    gone -= {p[:1] for p in gone if len(p) > 1}
    return sorted(p for p in gone if not any(p[:i] in gone for i in range(1, len(p))))


def step_of(path, page):
    """`(release, step, rest of the path, its tls's place)` of a path into a page's `tls`, also of one of its own files,
    else None."""
    at = ()
    if path[0] == "own" and len(path) > 2:
        at, page, path = path[:2], page["own"][path[1]], path[2:]
    if path[0] != "tls" or len(path) < 2:
        return None
    return path[1], page["tls"][path[1]], path[2:], at


def narrowed(path, was, now):
    """Whether a change up to a later release is now told of releases in between: one more of them has a run."""
    if not (found := step_of(path, was)):
        return False
    year, step, rest, at = found
    for key in at:
        now = now.get(key, {})
    inside = [s for y, s in now.get("tls", {}).items() if int(year) <= int(y) and s["to"] <= step["to"]]
    gone = [(kind, n) for kind in ("gone", "sig", "new") for n in step.get(kind, ()) if (kind, n)[: len(rest)] == rest]
    # at least one change has to be named and found: a path that names none is not explained by steps being there
    return bool(gone) and all(any(n in s.get(kind, ()) for s in inside) for kind, n in gone)


def unasked(path, now):
    """Whether `path` is an engine for Japanese, which is asked only where another engine loads the file."""
    if path[0] == "own" and len(path) > 2:
        now, path = now.get("own", {}).get(path[1], {}), path[2:]
    said = now.get("engines", {})
    if path[0] != "engines" or path[-1] not in JAPANESE.values() or not said:
        return False
    return not any(of.startswith("ok") for of in said.values())


def unread(path):
    """Whether `path` holds satex's mark of a text it could not tell, so no name."""
    return any("\x02" in part for part in path)


def closes(path, was, now):
    """Whether `path` is the `\\end…` command of an environment the page has: its other command is one, or was
    written with it, at the same line, as `\\newenvironment` does."""
    if path[0] != "cmds" or len(path) != 2 or not path[1].startswith("\\end"):
        return False
    begin = "\\" + path[1].removeprefix("\\end")
    at = {c["n"]: (c.get("f"), c["l"]) for c in was.get("cmds", ()) if "l" in c}
    written = begin in at and at[begin] == at.get(path[1])
    return any(c["n"] == begin and (written or c.get("k") == "environment") for c in now.get("cmds", ()))


def crowded(path, now):
    """Whether `path` is a name a command creates, of which the page shows only the first, and shows as many now."""
    if path[0] not in ("cmds", "changed") or len(path) != 4 or path[2] != "fx":
        return False
    return any(c["n"] == path[1] and len(c.get("fx", ())) == CREATED for c in now.get(path[0], ()))


def loads_first(path, was, now):
    """Whether no engine loaded the file of `path` and one does now: what a load says that stops at an error is no
    fact of the package, such as the catcodes of expl3 that it leaves on."""
    if path[0] == "own" and len(path) > 2:
        was, now, path = was["own"][path[1]], now.get("own", {}).get(path[1], {}), path[2:]
    loads = lambda page: "ok" in page.get("engines", {}).values()
    return path[0] not in ("engines", "works") and "engines" in was and not loads(was) and loads(now)


def explained(path, was, now):
    """Whether what a page's source is says why `path` is gone: a release's entry goes with that release's revision,
    everything else with the newest one, the archive or the commit."""
    revs, new = was.get("revs", {}), now.get("revs", {})
    year = next((k for k in path if k in revs or k in new), max(revs, default=None))
    read = {year}
    if found := step_of(path, was):  # what changed up to the next release is read from that one too
        read = {found[0], str(found[1]["to"])}
    elif path[0] == "models" and "in" in path:  # releases of one revision share a model, made from any of them
        read |= {y for y, rev in revs.items() if rev == revs.get(year)}
    return any(revs.get(y) != new.get(y) for y in read) or any(was.get(k) != now.get(k) for k in ("archive", "commit"))


def parts(got):
    """`(what it is, {name: value})` of a pack. Git's packages stand in a list."""
    for kind in ("pages", "ctan"):
        yield kind, got[kind]
    yield "git", {e["name"]: e["page"] or {} for e in got["git"]}
    yield "manuals", got["manuals"]
    for kind in ("catalogue", "containers"):
        for part, of in got.get(kind, {}).items():
            yield f"{kind}/{part}", of if isinstance(of, dict) else {part: of}
    for kind in ("kernel", "dates", "releases"):
        of = got["meta"]["releases"] if kind == "releases" else got.get(kind, {})
        yield kind, of if isinstance(of, dict) else dict.fromkeys(of, True)


def fields(of):
    """`{(field, its last key)}` of all entries of `of`: what a whole part of the pack has at all."""
    return {(path[0], path[-1]) for value in of.values() for path in keys(value)}


def keys(value, at=()):
    """The paths of [`names`] that end in a dict's key, so in no name of a list's entry."""
    if isinstance(value, dict):
        for k, v in value.items():
            if k not in FAULTS:
                yield from keys(v, (*at, str(k)))
    elif isinstance(value, list):
        for v in value:
            yield from keys(v, at) if isinstance(v, (dict, list)) else ()
    if at and value not in (None, "", [], {}) and not isinstance(value, (dict, list)):
        yield at


def vanished(old, new):
    """`(part, field)` of each field that no entry has any more: no change of a package does that."""
    have = dict(parts(new))
    out = []
    for kind, of in parts(old):
        now = have.get(kind, {})
        # git's few pages are made as TeX Live's are: a field those still have was not lost by the step that gives it
        missing = fields(of) - fields(now) - (fields(have["pages"]) if kind == "git" else set())
        if missing:  # none where each who had it is another source now
            missing &= {
                (path[0], path[-1])
                for name, was in of.items()
                for path in keys(was)
                if kind not in ("pages", "ctan", "git") or name not in now or not explained(path, was, now[name])
            }
        out += [(kind, "/".join(dict.fromkeys(field))) for field in sorted(missing)]
    return out


def compared(old, new):
    """`{what is gone: [who lost it]}` of two unpacked packs: grouped by the cause, so that it can be read."""
    found = {}
    said = lambda what, who: found.setdefault(what, []).append(who)
    left = {e["before"] or e["name"] for e in (new["news"] or {}).get("events", ()) if e["what"] in ("withdrawn", "renamed")}
    have = dict(parts(new))
    # a command or key that another page has now has moved
    stands = {
        tuple(path)
        for kind in ("pages", "ctan", "git")
        for page in have.get(kind, {}).values()
        for path in names(page)
        if len(path) == 2 and path[0] in NAMED
    }
    for kind, of in parts(old):
        for name, was in of.items():
            now = have.get(kind, {}).get(name)
            if now is None:
                if name not in left and not (kind == "ctan" and name in new["pages"]):
                    said(f"{kind}: the entry", name)
                continue
            if kind in ("pages", "ctan", "git"):
                for path in lost(was, now):
                    of_source = explained(path, was, now) or narrowed(path, was, now)
                    no_name = unasked(path, now) or unread(path) or closes(path, was, now)
                    no_loss = no_name or crowded(path, now) or loads_first(path, was, now)
                    if path not in stands and not of_source and not no_loss:
                        said(f"{kind}: {path[0]}", f"{name} {'/'.join(path[1:])}".strip())
            elif kind == "manuals":
                if was.get("rev") == now.get("rev"):
                    for path in lost(was, now):
                        said(f"manuals: {path[0]}", f"{name} {'/'.join(path[1:])}".strip())
            elif kind in ("kernel", "dates", "releases"):  # catalogue and containers are what their sources say
                for path in lost(was, now):
                    said(f"{kind}: {path[0]}", f"{name} {'/'.join(path[1:])}".strip())
    return found
