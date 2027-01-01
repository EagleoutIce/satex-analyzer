"""The commands a package has only inside one of its environments, or inside the argument of one of its commands.

The places are its environments, those of the packages it loads, which it may add to (an `axis` in a picture), and
its commands with a braced argument. A document enters each place and satex says what stands there. A name belongs
there if the package's files define it there and it has no meaning before the place (`in`), or another one that a
manual names (`again`). Every place gets a run of its own: what satex says of a later position may still hold what
an earlier group defined, and one that fails can spoil what follows. `explain --at` gives a name that means something
outside that meaning at every place, so what a name means inside is then taken from the `definitions` made there."""

import collections
import hashlib
import re
from pathlib import Path

from .loaders import headed
from .one_run import EXPLAINED, explained, raised, with_families
from .programs import allowed_by, allows, programs_of, together
from .running import meaning
from .schema import public
from .tree import extension

RECIPE = 2  # another number makes every record of this step again
PROBE_LINE = "x"
MOST_FOREIGN = 30  # environments of other packages that are tried
MOST_COMMANDS = 80  # whose argument is tried, those likely to open a place first, the others are named as not tried
# the TeX primitives that begin a group or a box
OPENERS = ("\\begingroup", "\\bgroup", "\\hbox", "\\vbox", "\\vtop", "\\setbox")


def preamble_of(path):
    """How a document loads the file, None for one that no document of its own loads."""
    if found := extension(path):
        return f"\\documentclass{{article}}\n{found[0]}"
    stem, ending = Path(path).stem, Path(path).suffix
    if ending == ".cls":
        return f"\\documentclass{{{stem}}}"
    return f"\\documentclass{{article}}\n\\usepackage{{{stem}}}" if ending == ".sty" else None


def argument(word):
    """A value for a mandatory argument, by the word the signature calls it."""
    word = word.lower()
    if re.search("width|height|length|len|dim|size|sep", word):
        return "5cm"
    return "c" if re.search("col|spec|preamble|format|align", word) else "1"


def filled(entry, without_last=False):
    """The mandatory arguments of a call, each `{value}`."""
    usage = re.sub(r"\\(begin|end)\{[^}]*\}", "", entry.get("usage") or "")
    words = re.findall(r"(?<!\[)\{⟨?([^{}⟩]*)⟩?\}", usage)
    n = (entry.get("args") or "").count("m") - without_last
    return "".join(f"{{{argument(words[i] if i < len(words) else '')}}}" for i in range(max(n, 0)))


class Place:
    """An environment, or a command and its last argument. `outer` are the places it is entered in."""

    def __init__(self, name, entry, environment, outer=(), foreign=False):
        self.name, self.outer = name, tuple(outer)
        # what only an argument or another package's place has counts where it is an environment or has words
        self.gated = foreign or not environment or any(o.gated for o in self.outer)
        if environment:
            word = name[1:]
            self.label, self.open, self.close = word, f"\\begin{{{word}}}{filled(entry)}", f"\\end{{{word}}}"
        else:
            self.label, self.open, self.close = name, f"{name}{filled(entry, True)}{{%", "}"

    def lines(self):
        inner = [self.open, PROBE_LINE, self.close]
        for outer in reversed(self.outer):
            inner = [outer.open, *inner, outer.close]
        return inner


def environment(name, entry, defined):
    """Whether satex calls it an environment, shows it as one, or there is its end as well."""
    if entry.get("tag") == "environment" or (entry.get("usage") or "").startswith("\\begin{"):
        return True
    return "\\end" + name[1:] in defined


def manual(entry):
    """Whether satex has its words from a manual."""
    return (entry.get("does_from") or "").endswith("manual")


def differs(one, other):
    """Whether two records of `explain` tell of two meanings."""
    told = lambda r: (meaning(r), r.get("value"))
    return told(one) != told(other)


def steps_to(calls, targets):
    """`{macro: in how many calls its body reaches one of `targets`}`, from the rows of the `calls` query."""
    callers = collections.defaultdict(set)
    for r in calls:
        callers[r["callee"]].add(r["name"])
    found, level, far = dict.fromkeys(targets, 0), set(targets), 0
    while level:
        far += 1
        level = {c for t in level for c in callers.get(t, ()) if c not in found}
        found |= dict.fromkeys(level, far)
    return found


def defined_as(row):
    """What a row of `definitions` says of a command, as far as `explain` would."""
    arity = row.get("arity")
    said = {"tag": row.get("tag") or "macro", "line": row.get("line")}
    if isinstance(arity, int):
        said |= {"args": "m" * arity, "takes": {"max": arity, "min": arity}}
    return said


def places(record):
    """The environments and the commands with a braced argument among what a load defines. A command whose arguments
    satex could not see the end of is tried with one as well."""
    environments, commands, defs = [], [], record["defs"]
    ends = {*defs, *record.get("others", ()), *record.get("there", ())}  # an end is often made by LaTeX itself
    for name, d in sorted(defs.items()):
        if not public(name) or name.startswith("\\end") and "\\" + name[4:] in defs:
            continue
        if environment(name, d, ends):
            environments.append(Place(name, d, True))
        elif re.fullmatch(r"\\[A-Za-z]+\*?", name) and "tag" in d:
            if "m" in (d.get("args") or "") or (d.get("takes") or {}).get("unseen"):
                commands.append(Place(name, d, False))
    return environments, commands


def foreign(record, kernel):
    """The environments that a load leaves and its files do not define, by name and end."""
    there = {*record.get("there", ()), *record["others"]} - set(record["defs"]) - kernel
    names = (n for n in there if public(n) and not n.startswith("\\end") and "\\end" + n[1:] in there)
    return [Place(n, {}, True, foreign=True) for n in sorted(names)][:MOST_FOREIGN]


class Inside:
    def __init__(self, runner, tree, preamble, own, record, root, limit, engine, settings):
        self.runner, self.tree, self.preamble, self.own = runner, tree, preamble, own
        self.root, self.limit, self.engine, self.settings = root, limit, engine, settings
        self.found = {"files": [], "defs": {}, "places": {}, "untried": [], "docs": {}, "run": {}}
        self.before, self.asked, self.plain = {}, set(), collections.Counter()
        self.documented = record.get("docs", {})

    def ask(self, lines, queries, probe=False):
        """The answers for a document of the preamble and these lines, and the name satex knows it by."""
        text = "\n".join([self.preamble, "\\begin{document}", PROBE_LINE, *lines, "\\end{document}", ""])
        name = f"inside-{hashlib.sha256(text.encode()).hexdigest()[:16]}"
        at = self.runner.written(self.tree, name, "latex2e", text)
        got, why, _ = self.runner.ask(self.tree, at, queries, self.engine, self.limit, probe=probe, **self.settings)
        return got, why, at.name

    def rows(self, lines, place=None):
        """The definitions that a document of `lines` makes in the package's files, `(name, file, line)` and the row,
        and its first error. None where the run did not end."""
        got, why, file = self.ask(lines, [{"type": "definitions"}, {"type": "occurrences"}])
        if got is None:
            return None, why
        if place:
            self.launched(place, got["occurrences"], file)
        rel = lambda r: (r.get("path") or "").removeprefix(f"{self.root}/")
        rows = [((r["name"], rel(r), r.get("line")), r) for r in got["definitions"] if public(r["name"])]
        rows = [row for row in rows if row[0][1] in self.own]
        return rows, next((e[0] for e in raised(got) if Path(e[1]).name == file), "")

    def defined(self, place):
        """`{name: its last definition}` of what entering `place` defines in the package's files, and the first error,
        None for a run that did not end."""
        rows, why = self.rows(place.lines(), place)
        if rows is None:
            return None, why
        left, made = self.plain.copy(), {}
        for key, row in rows:
            if left[key]:
                left[key] -= 1
            else:
                made[key[0]] = row
        return made, why

    def outside(self, names):
        """Adds to `before` what those of `names` mean that no place is entered for. False where the run did not end."""
        if new := names - self.asked:
            there, _ = self.standing([], self.preamble.count("\n") + 3, new, False)
            if there is None:
                return False
            self.before |= there
            self.asked |= new
        return True

    def launched(self, place, occurrences, file):
        """Keeps the programs that run in `place`: those asked for on its own lines, not by the end of the document."""
        first = self.preamble.count("\n") + 4
        own = range(first, first + len(place.lines()))
        lines = [
            r["key"]
            for r in occurrences
            if r["kind"] == "shell-escape" and (at := r.get("expanded"))
            and at["file"] == file and at["line"] in own
        ]  # fmt: skip
        if lines:
            allowed = allowed_by(self.runner, self.tree)
            self.found["run"][place.label] = {
                "run": sorted({p for line in lines for p in programs_of(line)}),
                "allowed": together(allows(line, allowed) for line in lines),
            }

    def standing(self, lines, line, names, probe):
        """`{name: record}` of those of `names` that have a meaning at `line` of the document of `lines`, the errors
        of the run, None where it did not end."""
        asked = sorted({*names, *("\\end" + n[1:] for n in names)})
        # satex refuses `explain` without a name
        explain = [{"type": "explain", "names": asked, "at": f"{line}:1"}] if asked else []
        queries = [*explain, {"type": "occurrences"}, {"type": "docs"}]
        if probe:  # what each takes is asked of them, and with it the key families its argument reads
            queries = with_families(queries, sorted(names))
        got, why, file = self.ask(lines, queries, probe)
        if got is None:
            return None, why
        errors = [e for e in raised(got) if Path(e[1]).name == file]
        # a primitive has a record without a `tag`
        there = {r["name"]: r for r in explained({"explain": [], **got}) if r.get("tag") != "undefined"}
        for r in got["docs"]:  # what the manuals say of the names, as [`described`] keeps it
            # a name may have words for its users and for its writers
            if "\\" + r["name"] in there and self.found["docs"].get(r["name"], ("",))[0] != "user":
                self.found["docs"][r["name"]] = [r["audience"], (r.get("text") or "")[:300]]
        return there, errors[0][0] if errors else ""

    def enter(self, place, made):
        """Records what stands inside `place`, of the definitions `made` there, and returns `{name: record}` of the
        environments new there."""
        lines = place.lines()
        # the preamble, `\begin{document}`, the first probe line, then the openings
        line = self.preamble.count("\n") + 4 + len(place.outer) + 1
        names = set(made) - self.before.keys()
        there, error = self.standing(lines, line, names, False) if names or made else ({}, "")
        self.found["places"][place.label] = error[:200]
        if there is None:
            return {}
        kept, take = {}, {}
        for name, r in sorted(there.items()):
            at = (r.get("path") or "").removeprefix(f"{self.root}/")
            if name not in names or at not in self.own:
                continue
            kept[name] = r
            # else it is mostly what a command or a package keeps for itself: no environment, and no words on it
            if place.gated and name not in self.found["defs"] and not environment(name, r, there):
                if not r.get("does") and not self.in_manual(name):
                    continue
            if name.startswith("\\end") and "\\" + name[4:] in there:
                continue  # the end of an environment is no command of its own
            take[name] = False
        # asking what each takes is by far the dearest part: once for a name, and only for those that are kept
        if new := {n for n in take if n not in self.found["defs"]}:
            asked, _ = self.standing(lines, line, new, True)
            there |= asked or {}
        # a name that means something outside as well: only what a manual names, scratch is set everywhere
        for name in sorted(made.keys() & self.before.keys()):
            switch = "switch" in (made[name].get("tag"), self.before[name].get("tag"))
            if not switch and self.in_manual(name) and differs(made[name], self.before[name]):
                take[name] = True
        for name, again in take.items():
            if any(o.label in self.found["defs"].get(name, {}).get("in", ()) for o in place.outer):
                continue  # the place around it has it already
            r = defined_as(made[name]) if again else there[name]
            at = (made[name] if again else r).get("path", "").removeprefix(f"{self.root}/")
            if at not in self.found["files"]:
                self.found["files"].append(at)
            said = {k: r[k] for k in EXPLAINED if r.get(k) not in (None, "", [])}
            said |= {"again": 1} if again else {}
            entry = self.found["defs"].setdefault(
                name, said | {"f": self.found["files"].index(at), "l": r.get("line") or 0, "in": []}
            )
            if place.label not in entry["in"]:
                entry["in"].append(place.label)
        return {n: r for n, r in kept.items() if environment(n, r, there)}

    def in_manual(self, name):
        said = self.found["docs"].get(name[1:]) or self.documented.get(name[1:]) or ("",)
        return said[0] == "user"

    def candidates(self, places):
        """`{place: new names it may define}`, each place tried by itself."""
        found = {}
        for place in places:
            names, why = self.defined(place)
            self.found["places"][place.label] = why[:200]
            if names:
                found[place] = names
        return found

    def ordered(self, commands, environments):
        """`commands`, those first whose body is nearest to what begins a group, a box or an environment."""
        if len(commands) <= MOST_COMMANDS:
            return commands
        got, _, _ = self.ask([], [{"type": "calls"}])
        opening = [p.name for p in environments]
        near = steps_to(got["calls"], [*OPENERS, *opening]) if got else {}
        return sorted(commands, key=lambda p: near.get(p.name, len(near) + 1))

    def run(self, environments, commands):
        if not environments + commands:
            return self.found
        plain, why = self.rows([])
        if plain is None:
            return {"failed": why[:300]}
        self.plain = collections.Counter(key for key, _ in plain)
        commands = self.ordered(commands, environments)
        self.found["untried"] = [p.label for p in commands[MOST_COMMANDS:]]
        found = self.candidates(environments + commands[:MOST_COMMANDS])
        if found and not self.outside(set().union(*found.values())):
            return {"failed": "the names outside the places were not told"}
        entered = {p.label for p in environments}
        for place, names in found.items():
            # an environment that exists only there is a place of its own
            for name, r in self.enter(place, names).items():
                if not place.outer:
                    nested = Place(name, r, True, [place])
                    if nested.label not in entered:
                        entered.add(nested.label)
                        deeper = self.defined(nested)[0] or {}
                        if deeper and self.outside(set(deeper)):
                            self.enter(nested, deeper)
        return self.found


def inside_run(runner, tree, path, own, record, root, limit, settings=None, skip=()):
    """The kept record of the step for one file whose load left `record`. `skip` are places another file's run has."""
    environments, commands = places(record)
    environments = [p for p in environments if p.name not in skip]
    commands = [p for p in commands if p.name not in skip]
    documented = record.get("docs", {})
    known = lambda name: manual(record["defs"][name]) or documented.get(name[1:], ("",))[0] == "user"
    commands.sort(key=lambda p: (not known(p.name), p.name))
    preamble = headed(record["via"]) if record.get("via") else preamble_of(path)
    if preamble is None or record["form"] != "latex2e":
        environments, commands = [], []
    engine = record["engine"]
    walk = Inside(runner, tree, preamble or "", own, record, root, limit, engine, settings or {})
    if preamble and record["form"] == "latex2e":
        kernel = runner.kernel(tree, engine)[0]
        environments += [p for p in foreign(record, kernel) if p.name not in skip]
    return walk.run(environments, commands) | {"recipe": RECIPE}
