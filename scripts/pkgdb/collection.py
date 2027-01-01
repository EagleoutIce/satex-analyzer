"""The order of the runs, their shards, and what is made again."""

import argparse
import collections
import dataclasses
import datetime
import enum
import gzip
import functools
import hashlib
import itertools
import json
import sys
import threading
import time
from pathlib import Path

from . import inside, loaders, models, programs
from .begin import runs_of
from .jobs import keep_left, letter_of, letters
from .machine import Cut, keep, processor, read_kept
from .news import asked
from .one_run import (
    ASKED,
    CHECKED,
    confirm,
    definition,
    described,
    engines_run,
    explain,
    lint_run,
    load_run,
    set_up,
)
from .pack import unpack
from .package_pages import loads_of, users_of
from .progress import Progress
from .records import cut_off, finished, settled, unfinished, whole
from .schema import FORMAT, KERNEL, NOT_RUN, Depth
from .tlpdb import package_list, read, releases_in
from .tree import STYLE, digest, main_file, opening, own_tex, starts, sums
from .work import work_off


@dataclasses.dataclass(frozen=True)
class Task:
    """One run: a file of a package in a release."""

    year: int
    package: str
    path: str
    stage: str
    own: frozenset
    revision: int = 0
    modeled: bool = True  # whether its feature model is asked for
    depth: Depth = Depth.LOADED
    named: bool = False  # by hand, before all else

    def kept_at(self, out):
        return kept_at(out, self.year, self.package, self.path, self.stage)


def kept_at(out, year, package, path, stage):
    return out / "raw" / package / f"{path.replace('/', '~')}.{year}.{stage}.json.gz"


def tasks(years, lists, users, newest, before={}, first=(), shown=()):
    """The [`Task`]s of releases: all loads, then the second stages, each soonest first. [`Collection.queued`] takes
    from both in turn. First in each are the files and packages named in `first`. `users`, `{package or file: how many
    need it}`, says which others come next. Loads go: the packages `shown` by the last pack, whose check fails where one
    is lost, then all main files before the others, of a file the newest release first. The second stages go file by
    file, those that most packages load first, among equals the main files, what is inside environments and arguments
    before the lint. An old release has the feature models of the one `before` it, `{year: its list}`, where that has
    the same files."""
    found, deeper = [], []
    place = {name: at for at, name in enumerate(first)}
    for year in years:
        for name, package in lists[year].items():
            files, revision = starts(package), package.get("rev", 0)
            main, own = main_file(name, files), frozenset(own_tex(package))
            same = year != newest and before.get(year, {}).get(name, {}).get("rev") == revision
            depth = Depth.EXPLAINED if year == newest else Depth.LOADED
            for path in files:
                soon = min(place.get(name, len(place)), place.get(Path(path).name, len(place)))
                named, used = soon < len(place), -users.get(name, 0)
                task = functools.partial(Task, year, name, path, own=own, revision=revision, named=named)
                at = soon, name not in shown, path != main, used, name, path, newest - year
                found.append((at, task(stage="load", modeled=not same, depth=depth)))
                if year == newest:
                    plain = ["engines"] if opening(path) and opening(path)[0] == "plain" else []
                    for rank, stage in enumerate(["inside", *plain, "lint", "shell"]):
                        at = soon, -users.get(Path(path).name, 0), path != main, used, name, path, rank
                        deeper.append((at, task(stage=stage)))
    return [task for of in (found, deeper) for _, task in sorted(of, key=lambda x: x[0])]


def definers_of(pages):
    """`{command: the styles that define it}`."""
    found = collections.defaultdict(set)
    for page in pages.values():
        for c in page.get("cmds", ()):
            if (main := page.get("main", "")).endswith(".sty"):
                found[c["n"]].add(main)
    return dict(found)


def needed_by(pages, packages):
    """`{package: how many others need it}`, as TeX Live says or a file of theirs loads it."""
    needed = {name: set(of) for name, of in users_of(pages, packages).items()}
    for name, package in packages.items():
        for of in package["deps"]:
            needed.setdefault(of, set()).add(name)
    return {name: len(of) for name, of in needed.items()}


def beginning_with(packages, shard):
    """Those of a release's packages whose names begin with a letter of the `shard`."""
    return {name: p for name, p in packages.items() if letter_of(name) in shard}


def range_of(text):
    try:
        return letters(text)
    except ValueError as why:
        raise argparse.ArgumentTypeError(str(why)) from None


UNNAMED = "`explain` needs a name"  # satex's refusal of a query that [`inside`] no longer sends


class Part(enum.StrEnum):
    """What is made again of a record that another satex made."""

    NONE = enum.auto()
    MODELS = enum.auto()
    ALL = enum.auto()


def made_by(record):
    """`{part of a record: the satex that made it}`."""
    model = record.get("model")
    return {Part.ALL: record["satex"]} | ({Part.MODELS: model.get("satex", record["satex"])} if model else {})


def asked_less(record):
    """Whether a load failed that was asked less than [`ASKED`] asks."""
    return bool(record.get("errors")) and record.get("asked") != ASKED


class Collection:
    """Makes the runs of [`tasks`] that OUT does not have, several at once, and keeps their records there."""

    def __init__(self, out, runner, trees, limit, redo):
        self.out, self.runner, self.trees, self.limit, self.redo = out, runner, trees, limit, redo
        self.made, self.kept = set(), set()
        self.known, self.lock = {}, threading.Lock()
        self.hosted = {}  # file name: the preamble that loads it, as [`loaders.hosted`] says
        self.loads = {}  # release and file: set when the load has ended, which the lint goes by

    @functools.lru_cache(maxsize=None)
    def digest(self, year, own):
        """Of a package's files in a release and of the form of the records."""
        h = hashlib.sha256(str(FORMAT).encode())
        for f in sorted(own):
            at = self.trees[year].dist / f
            if at.is_file():
                h.update(f.encode() + digest(at).encode())
        return h.hexdigest()[:16]

    def changed(self, year, record):
        """Whether a file that a run read, of whatever package, is another one now."""
        return any(self.sum_of(year, file) != had for file, had in record.get("sums", {}).items())

    @functools.lru_cache(maxsize=None)
    def sum_of(self, year, file):
        return sums(self.trees[year].dist, [file]).get(file)

    def missing(self, task, old, limit):
        """Whether the kept record `old` of a run does not answer it."""
        if not settled(old, self.digest(task.year, task.own), limit) or self.changed(task.year, old):
            return True
        # an error of the script's own query is no answer
        if task.stage == "inside" and any(UNNAMED in why for why in old.get("places", {}).values()):
            return True
        if task.stage == "inside" and "failed" not in old and (
            old.get("recipe") != inside.RECIPE or self.skipped_in_vain(task, old)
        ):
            return True
        if task.stage == "engines" and cut_off(old) and old.get("limit", 0) < limit:
            return True
        if task.stage != "load" or "defs" not in old:
            return False
        if (via := self.hosted.get(Path(task.path).name)) and old.get("via") != via:
            return True
        # one that refuses and was never offered what it asks for
        refused = Path(task.path).suffix in STYLE and loaders.demand(old.get("errors"))
        # or whose missing file was not yet read as the error it is
        gone = not old.get("errors") and any(load[4] == "not-found" and load[6] for load in old.get("loads", ()))
        if not old.get("met") and (refused or gone) or asked_less(old):
            return True
        unconfirmed = task.package != KERNEL and old.get("checked") != CHECKED
        if unconfirmed or task.modeled and models.due(task.path, old, old.get("limit", 0) < limit):
            return True
        if old["depth"] == Depth.EXPLAINED and unfinished(old, limit):
            return True
        return old["depth"] < task.depth or cut_off(old) and old.get("limit", 0) < limit

    def due(self, todo, limit, version=None, part=Part.ALL):
        """What there is to do with `limit` seconds, also where a satex other than `version` made this `part` of the
        record."""
        for task in todo:
            if not (self.trees[task.year].dist / task.path).is_file():
                continue
            old = read_kept(task.kept_at(self.out))
            other = version and old and part in made_by(old) and made_by(old)[part] != version
            if other or part == Part.ALL and self.missing(task, old, limit):
                yield task, limit
            elif not version:
                self.kept.add((task, limit))

    def record(self, task, limit):
        """The record of a run, made anew or, where only the commands are left to explain, from the kept one."""
        runner, tree, key = self.runner, self.trees[task.year], self.digest(task.year, task.own)
        old = read_kept(task.kept_at(self.out))
        again = self.redo == Part.MODELS
        usable = old and old["key"] == key and (again or old["satex"] == runner.version) and "defs" in old
        if task.stage == "engines":
            loaded = read_kept(dataclasses.replace(task, stage="load").kept_at(self.out)) or {}
            return engines_run(runner, tree, task.path, loaded, limit)
        if task.stage != "load":
            loaded = read_kept(dataclasses.replace(task, stage="load").kept_at(self.out)) or {}
            if "defs" not in loaded:
                return {"failed": loaded.get("failed", NOT_RUN)}  # the load's reason
            set_up(runner, tree, task.path, loaded)
            if task.stage == "inside":
                return self.inside(task, loaded, limit)
            if task.stage == "shell":
                return programs.launched(runner, tree, task.path, loaded["engine"], limit)
            return lint_run(runner, tree, task.path, task.own, limit)
        if usable and not cut_off(old) and not asked_less(old) and "again" not in old:
            record = old
        else:
            record = load_run(runner, tree, task.package, task.path, task.own, limit)
        if "defs" not in record:
            return record
        set_up(runner, tree, task.path, record)
        if task.package != KERNEL and record.get("checked") != CHECKED:
            confirm(runner, tree, task.path, task.own, record)
        old_model = again and record.get("model", {}).get("satex") != runner.version
        if task.modeled and (old_model or models.due(task.path, record, True)):
            settings = runner.setup.get(str(runner.start(tree, task.path)), {}) | {"engine": record["engine"]}
            file, name = models.asked(runner, tree, task.path)
            model = models.feature_model(runner, tree, file, name, limit, settings)
            # also where the load is made anew: a run cut for time takes no whole model of the same files away
            before = record.get("model") or (old.get("model") if old and old["key"] == key else None)
            record["model"] = models.better(before, model) | {"satex": runner.version}
        # another satex's record is replaced by one that goes as far
        if max(task.depth, old["depth"] if old and "defs" in old else Depth.LOADED) == Depth.EXPLAINED:
            self.explain(task, record, old if old and old["key"] == key else None)
        return record

    def inside(self, task, loaded, limit):
        """What stands only inside the environments and arguments of the package, the last release's record where the
        files and the recipe are the same."""
        before = read_kept(kept_at(self.out, task.year - 1, task.package, task.path, task.stage))
        if before and before["key"] == self.digest(task.year, task.own) and before.get("recipe") == inside.RECIPE:
            if "defs" in before and before["satex"] == self.runner.version and not self.changed(task.year, before):
                return before
        skip = self.entered_by_others(task, loaded)
        tree = self.trees[task.year]
        run = inside.inside_run(self.runner, tree, task.path, task.own, loaded, tree.dist, limit, skip=skip)
        return run | {"skipped": sorted(skip)}

    def entered_by_others(self, task, loaded, assumed=False):
        """The names whose place the run of an earlier file of the package has entered, the same definition. A file whose
        run is still to come takes no place from this one. `assumed`: as if every earlier file had entered all of its
        places, what records without `skipped` were made by."""
        loads = {}
        for at in task.kept_at(self.out).parent.glob(f"*.{task.year}.load.json.gz"):
            path = at.name.rsplit(".", 4)[0].replace("~", "/")
            if (record := read_kept(at)) and "defs" in record and record["key"] == loaded["key"]:
                loads[path] = record
        loads[task.path] = loaded
        main = main_file(task.package, sorted(loads))
        order = sorted(loads, key=lambda path: (path != main, path))
        entered = set()
        for path in order[: order.index(task.path)]:
            defs = loads[path]["defs"]
            if not assumed:
                done = read_kept(kept_at(self.out, task.year, task.package, path, "inside")) or {}
                if done.get("key") != loaded["key"] or done.get("recipe") != inside.RECIPE:
                    continue
                places = done.get("places", {}).keys()  # an environment's is its name without `\\`
                defs = [n for n in defs if {n, n[1:]} & places]
            entered |= {(n, *definition(loads[path], n)) for n in defs}
        return {n for n in loaded["defs"] if (n, *definition(loaded, n)) in entered}

    def skipped_in_vain(self, task, old):
        """Whether the run left out the place of an environment that no other file of the package has entered."""
        loaded = read_kept(kept_at(self.out, task.year, task.package, task.path, "load")) or {}
        if "defs" not in loaded or loaded["key"] != old["key"]:
            return False
        skipped = set(old["skipped"]) if "skipped" in old else self.entered_by_others(task, loaded, assumed=True)
        skipped = {n for n in skipped if "\\end" + n[1:] in loaded["defs"]}
        return bool(skipped and skipped - self.entered_by_others(task, loaded))

    def explained(self, task):
        """The [`definition`]s whose arguments a run of the package told. Kept records are read for the first."""
        key = self.digest(task.year, task.own)
        with self.lock:
            if (task.year, task.package) not in self.known:
                kept = (read_kept(at) for at in task.kept_at(self.out).parent.glob(f"*.{task.year}.load.json.gz"))
                same = [r for r in kept if r and "defs" in r and (r["key"], r["satex"]) == (key, self.runner.version)]
                self.known[task.year, task.package] = {
                    definition(r, name) for r in same for name, entry in r["defs"].items() if "tag" in entry
                }
            return self.known[task.year, task.package]

    def explain(self, task, record, before=None):
        """Adds what the package's commands take and what its manual says."""
        runner, tree = self.runner, self.trees[task.year]
        described(runner, tree, task.package, task.path, record, self.limit // 3)
        known = self.explained(task)
        limit = 3 * self.limit
        more = {"known": known, "before": before}
        explain(runner, tree, runner.start(tree, task.path), task.own, record, limit, tree.dist, **more)
        known |= {definition(record, name) for name, entry in record["defs"].items() if "tag" in entry}
        record["depth"] = Depth.EXPLAINED

    def in_turn(self, task, limit):
        """[`Collection.make`], a lint not before the load that another thread may still be at."""
        load = self.loads.get((task.year, task.path))
        if load and task.stage != "load":
            load.wait()
        try:
            self.make(task, limit)
        finally:
            if load and task.stage == "load":
                load.set()

    def make(self, task, limit):
        runner, tree = self.runner, self.trees[task.year]
        began, spent = time.monotonic(), runner.spent[threading.get_ident()]
        runner.last.pop(threading.get_ident(), None)
        try:
            record = self.record(task, limit)
        except (LookupError, TypeError, ValueError, AttributeError, Cut) as e:  # one package's surprise stops no other
            print(f"{task.year} {task.stage} {task.path}: {type(e).__name__} {e}", file=sys.stderr, flush=True)
            record = {"failed": f"{type(e).__name__}: {e}"[:300]}
        record = finished(runner, tree, record, tree.dist, self.digest(task.year, task.own), limit, spent)
        record["rev"] = task.revision
        if "defs" in record:
            record.setdefault("depth", Depth.LOADED)
        old = read_kept(task.kept_at(self.out))
        if "failed" in record and old and old.get("format") == FORMAT and "failed" not in old:
            # the last good record stays, and the next collection tries again: its files are others
            record = old | {"again": record["failed"]}
        record = whole(record, old)
        keep(task.kept_at(self.out), record)
        runner.tidy()
        name, took = f"{task.package}/{Path(task.path).name}", time.monotonic() - began
        why = record.get("failed") or record.get("again")
        said = f" FAILED {why[:100]}" if why else ""
        now = f"{datetime.datetime.now():%H:%M:%S}"
        print(f"{now} {task.year} {task.stage:6} {name} {took:.1f} s{said}", flush=True)

    def rounds(self):
        """`(version, part)` of [`due`], in their order: the models of another satex are made again before what is
        missing, all else of it after."""
        missing, again = (None, Part.ALL), (self.runner.version, self.redo)
        return {Part.NONE: [missing], Part.MODELS: [again, missing], Part.ALL: [missing, again]}[self.redo]

    def run(self, todo, jobs, most):
        """At most `most` runs, `jobs` at once. Each of the [`rounds`] ends before the next begins, which goes by its
        records."""
        for version, part in self.rounds():
            due = self.announced(self.queued(todo, self.limit, version, part))
            self.made |= set(
                work_off(self.runner.room, due, lambda run: self.in_turn(*run), jobs, most - len(self.made))
            )

    def queued(self, todo, limit, version=None, part=Part.ALL):
        """[`Collection.due`] in the order of the runs: what is named, then one load and one run of a second stage in
        turn, so that half of the time goes to new files and half to what is known of them. A load that such a run
        waits for goes right before it."""
        named = [task for task in todo if task.named]
        loads = [task for task in todo if not task.named and task.stage == "load"]
        deeper = [task for task in todo if not task.named and task.stage != "load"]
        of_file = {(task.year, task.path): task for task in todo if task.stage == "load"}
        handed = set()

        def new(run):
            if run not in handed:
                handed.add(run)
                yield run

        def after_loads():
            for run in self.due(deeper, limit, version, part):
                load = of_file.get((run[0].year, run[0].path))
                yield from self.due([load] if load else [], limit, version, part)
                yield run

        for run in self.due(named, limit, version, part):
            yield from new(run)
        ends = object()
        for turn in itertools.zip_longest(self.due(loads, limit, version, part), after_loads(), fillvalue=ends):
            for run in turn:
                if run is not ends:
                    yield from new(run)

    def left(self, todo):
        """How many runs without a record, and how many records of another satex, there was no time for."""
        missing = {*self.due(todo, self.limit)} - self.made
        again = {*self.due(todo, self.limit, self.runner.version, self.redo)} if self.redo != Part.NONE else set()
        return len(missing), len(again - missing - self.made)

    def announced(self, due):
        """`due`, each load noted when it is handed out."""
        for task, limit in due:
            if task.stage == "load":
                self.loads[task.year, task.path] = threading.Event()
            yield task, limit


def listed(satex, out, tree):
    """The packages of a release. Its list stays in OUT/lists, for [`pack`]."""
    at = out / "lists" / f"{tree.year}.gz"
    at.parent.mkdir(exist_ok=True)
    at.write_bytes(gzip.compress(package_list(satex, tree.listed.read_bytes(), "text"), 9, mtime=0))
    return read(satex, at)


def lists_of(args, runner, trees):
    """`{year: {package: its entry}}`, cut to what `args` ask for."""
    lists = {year: listed(runner.satex, runner.out, tree) for year, tree in trees.items()}
    only = asked(runner.out, "texlive") if args.asked else args.packages
    if only is not None:
        lists = {y: {n: p for n, p in of.items() if n in only} for y, of in lists.items()}
    if args.shard:
        lists = {y: beginning_with(of, args.shard) for y, of in lists.items()}
    return lists


def collect(args):
    """Runs satex over the packages of TeX Live."""
    with runs_of(args, "") as (runner, trees):
        out, newest = runner.out, args.newest or max(trees)
        runner.newest = newest
        has_pack = args.pack and (args.pack / "meta.json").is_file()
        last = unpack(args.pack) if has_pack else {"pages": {}, "timing": {}}
        lists = lists_of(args, runner, trees)
        (out / "machine.json").write_text(json.dumps(processor()), encoding="utf-8")
        kept = releases_in(out / "lists")
        before = {y: read(runner.satex, kept[y - 1]) for y in trees if y - 1 in kept}
        users = needed_by(last["pages"], lists[max(trees)])
        users |= {file: len(of) for file, of in loads_of(last["pages"]).items()}
        runner.users = {file: users.get(file, 0) for page in last["pages"].values() for file in page.get("own", ())}
        runner.definers = definers_of(last["pages"])
        todo = tasks(trees, lists, users, newest, before, args.first, last["pages"])
        collection = Collection(out, runner, trees, args.timeout, args.redo)
        if last["pages"]:
            runner.ready(trees, newest, args.jobs)
            collection.hosted = loaders.hosted(runner, trees[max(trees)], last["pages"])
            for task in todo:
                if via := collection.hosted.get(Path(task.path).name):
                    runner.via[task.year, task.path] = via
        with Progress(out, runner, todo).kept_up():
            runner.ready(trees, newest, args.jobs)
            collection.run(todo, args.jobs, args.limit)
        missing, stale = collection.left(todo)
        there = len(collection.kept - collection.made)
        print(f"{len(collection.made)} runs made, {there} there before, {missing + stale} left", flush=True)
        if args.shard:
            keep_left(out, max(trees), f"{args.shard[0]}-{args.shard[-1]}", missing, stale)
        if missing + stale and not collection.made:
            sys.exit(f"{missing + stale} runs are due and none was made")
