"""Runs for the packages that TeX Live does not have."""

import contextlib
import datetime
import hashlib
import io
import json
import re
import shutil
import sys
import tarfile
import threading
import time
import urllib.parse
import zipfile
from pathlib import Path

from .begin import runs_of
from .inside import inside_run
from .jobs import keep_left, letter_of
from .collection import Part
from .machine import keep, read_kept
from .models import feature_model
from .news import asked
from .one_run import ERRORS, LOAD, answer, cost, elsewhere, engines_of, explain, reduced
from .remote import MOST_FETCHED, TooLarge, at_commit, extra_list, extra_name, fetch, fetched, unpacked
from .records import finished, retried, settled, unfinished, whole
from .schema import FORMAT, NOT_RUN, ONLY, Depth
from .tlpdb import place, releases_of
from .work import work_off

TEX = (".sty", ".cls", ".tex", ".def", ".cfg", ".code", ".ltx", ".dtx", ".ins", ".clo", ".fd")


MOST_STYLES = 12  # of one package from outside TeX Live


class Source:
    """A package unpacked at `root`: its styles and classes, those its `.ins` generates included, which satex
    runs to say so."""

    def __init__(self, runner, tree, root, limit):
        # `realpath`: satex names files by it, and no file outside `root` is the package's
        self.root = root.resolve()
        name = lambda p: str(p.relative_to(self.root))
        tex = [
            p for p in sorted(self.root.rglob("*")) if p.is_file() and p.suffix.lower() in TEX and not p.is_symlink()
        ]
        self.own = {name(p) for p in tex}
        self.batches = [str(p) for p in tex if p.suffix == ".ins"]
        self.settings = {"dirs": sorted({str(p.parent) for p in tex}), "batches": self.batches}
        self.found = {"search_paths": self.settings["dirs"], "load.unpack": self.batches}
        self.styles = {name(p): p for p in tex if p.suffix in (".sty", ".cls")}
        written = {f for batch in self.batches for f in generated(runner, tree, batch, self.settings["dirs"], limit)}
        written = {f for f in written if f.endswith((".sty", ".cls"))} - {p.name for p in self.styles.values()}
        self.paths = [*sorted(self.styles, key=lambda f: (f.count("/"), f)), *sorted(written)][:MOST_STYLES]

    def start(self, path, folder):
        """The file a run begins with. What docstrip writes is on no disk: a document names it, satex runs the
        `.ins`."""
        if path in self.styles:
            return self.styles[path]
        name, ending = path.rsplit(".", 1)
        load = (
            f"\\documentclass{{{name}}}" if ending == "cls" else f"\\documentclass{{article}}\n\\usepackage{{{name}}}"
        )
        at = folder / f"load-{threading.get_ident()}.tex"
        at.write_text(f"{load}\n\\begin{{document}}\nx\n\\end{{document}}\n", encoding="utf-8")
        return at


def generated(runner, tree, batch, dirs, limit):
    """The names of the files a docstrip batch file generates."""
    got, _, _ = runner.ask(tree, batch, [{"type": "occurrences"}], limit=limit, dirs=dirs)
    return [r["key"] for r in got["occurrences"] if r["kind"] == "generate"] if got else []


def load(runner, tree, source, path, limit, before=None):
    """The kept record of a load, with what the commands take, `before` the last one of the same files."""
    file = source.start(path, runner.cache)
    names, _ = runner.kernel(tree, "pdftex")
    queries = [{"type": q} for q in (*LOAD, "definitions", "catcodes", "keys", "tagging")]
    got, err, _ = runner.ask(tree, file, queries, limit=limit, **source.settings)
    if got is None:
        return {"failed": err[:300]}
    record = {"depth": Depth.EXPLAINED, "form": "latex2e", "engine": "pdftex", "shell": False}
    ask = lambda engine: runner.ask(tree, file, ERRORS, engine, limit, **source.settings)
    record["said"] = elsewhere(ask, engines_of(tree), answer(got))
    record |= reduced(got, source.own, names, source.root)
    explain(runner, tree, file, source.own, record, limit, source.root, before=before, **source.settings)
    settings = source.found | {"engine": "pdftex"}
    record["model"] = feature_model(runner, tree, file, Path(path).name, limit, settings)
    return record


def inside(runner, tree, source, path, limit, loaded):
    """[`inside_run`] after the load, whose record says which environments and commands there are."""
    if "defs" not in loaded:
        return {"failed": loaded.get("failed", NOT_RUN)}
    return inside_run(runner, tree, path, source.own, loaded, source.root, limit, source.settings)


def lint(runner, tree, source, path, limit):
    args = ["lint", "--format", "json", "--stats-json", "-f", str(source.start(path, runner.cache))]
    got, err, cpu = runner.run(tree, args, limit, source.found)
    return {"failed": err[:300]} if got is None else cost(got, err, cpu)


def outside(runner, tree, root, kept, label, newest, limit, release, digest):
    """Runs the package unpacked at `root`, from an archive with this `digest`, and keeps its records in `kept`. Yields
    (style, stage) of each run made."""
    source, key = Source(runner, tree, root, limit), f"{FORMAT} {digest}"
    for path in source.paths:
        kept_as = lambda stage: kept / f"{path.replace('/', '~')}.{label}.{stage}.json.gz"
        stages = (("load", load), ("inside", inside), ("lint", lint)) if newest else (("load", load),)
        for stage, run in stages:
            at = kept_as(stage)
            old = read_kept(at)
            if settled(old, key, limit) and old["satex"] == runner.version and not unfinished(old, limit):
                continue
            spent = runner.spent[threading.get_ident()]
            needs = {"load": old if old and old["key"] == key else None, "inside": read_kept(kept_as("load")) or {}}
            record = run(runner, tree, source, path, limit, *([needs[stage]] if stage in needs else []))
            if path not in source.styles:
                record.setdefault("own", sorted(Path(f).name for f in source.own if f.endswith(".dtx")))
            record |= {"kernel": runner.kernel(tree, "pdftex")[1], "at": [path, release, stage]}
            keep(at, whole(finished(runner, tree, record, source.root, key, limit, spent), old))
            runner.tidy()
            yield path, stage


class NoPackage(ValueError):
    """What CTAN has under a name holds no style and no class. Its text says why."""


def archive_of(path, single, kept):
    """The bytes CTAN has at a path. The file `kept`, where one is named, holds them for the next run."""
    if kept and kept.is_file():
        return kept.read_bytes()
    data = fetch("https://mirrors.ctan.org" + urllib.parse.quote(path) + ("" if single else ".zip"), MOST_FETCHED)
    if kept:
        kept.parent.mkdir(parents=True, exist_ok=True)
        half = kept.with_suffix(".half")
        half.write_bytes(data)
        half.replace(kept)
    return data


def kept_for(archives, key, entry):
    """The file in `archives` for a package as its record describes it, None for a record without a version: nothing
    would tell that such a package has changed."""
    if not any((entry.get("version") or {}).values()):
        return None
    of = json.dumps([entry.get("ctan"), entry["version"]], sort_keys=True)
    return archives / f"{key}-{hashlib.sha256(of.encode()).hexdigest()[:16]}"


@contextlib.contextmanager
def unpacked_from_ctan(runner, tree, path, limit, kept=None):
    """The folder of a CTAN path's files, gone when the block ends. satex unpacks an archive with its own checks."""
    single, at = Path(path).suffix in (".sty", ".cls"), runner.cache / f"ctan-{threading.get_ident()}.archive"
    if Path(path).suffix and not single:
        raise NoPackage("one file, no package")
    data = archive_of(path, single, kept)
    folder = runner.cache / "archives" / hashlib.sha256(data).hexdigest()[:32]
    try:
        if single:
            folder.mkdir(parents=True, exist_ok=True)
            (folder / Path(path).name).write_bytes(data)
        else:
            try:
                names = zipfile.ZipFile(io.BytesIO(data)).namelist()
            except zipfile.BadZipFile:
                if kept:
                    kept.unlink(missing_ok=True)
                raise
            if not any(n.lower().endswith((".sty", ".cls", ".ins")) for n in names):
                raise NoPackage("no style and no class")
            at.write_bytes(data)
            runner.run(tree, ["query", "files", "--format", "json", "-f", str(at)], limit, {})
            if not folder.is_dir():
                raise NoPackage("satex does not unpack it")
        yield folder, hashlib.sha256(data).hexdigest()
    finally:
        at.unlink(missing_ok=True)
        shutil.rmtree(folder, ignore_errors=True)


def ctan(args):
    """Runs satex over the packages only CTAN has, from CTAN's archive of each, by what [`catalogue`] kept. The records
    and the archive's SHA-256 stay in OUT/ctan."""
    out = args.out.resolve()
    with runs_of(args, "ctan") as (runner, trees):
        tree = trees[max(trees)]
        entries = read_kept(out / "catalogue.json.gz")["packages"]
        releases = releases_of(runner.satex, args.lists or out / "lists")
        only = {key for key, (where, _) in place(entries, releases, entries).items() if where == ONLY}
        if args.shard:
            only = {key for key in only if letter_of(key) in args.shard}
        fresh = asked(out, "ctan") & only
        archives = out / "archives"
        kept = {key: kept_for(archives, key, entries[key]) for key in only}
        for at in {*archives.glob("*")} - {*kept.values()} | {kept[key] for key in fresh if kept[key]}:
            at.unlink(missing_ok=True)
        if args.asked:
            only = fresh
        path_of = lambda key: (entries[key].get("ctan") or {}).get("path", "")
        macros_first = lambda key: (not path_of(key).startswith("/macros/"), "209" in path_of(key), key)

        def due(key, by):
            """Whether the package has no record for the marks `by`."""
            old, mark = read_kept(runner.out / key / "done.json.gz") or {}, mark_of(runner, entries[key])
            known = re.fullmatch(r"/[\w./+@~-]+", path_of(key)) and ".." not in path_of(key)
            marked = {k: mark[k] for k in by}.items() <= old.items()
            return known and (key in fresh or not marked or open_ended(runner.out / key, tree.year, args.timeout))

        marks = [k for k in mark_of(runner, {}) if k != "satex"]
        keys = sorted(only, key=macros_first)
        missing = [key for key in keys if due(key, marks)]
        stale = [key for key in keys if args.redo == Part.ALL and key not in missing and due(key, ["satex"])]
        todo = missing + stale
        make = lambda key: from_ctan(
            runner, tree, key, path_of(key), mark_of(runner, entries[key]), args.timeout, kept[key]
        )
        made = {*work_off(runner.room, todo, make, args.jobs)}
        left = len(todo) - len(made)
        print(f"{len(made)} packages run, {left} left", flush=True)
        shard = f"ctan-{args.shard[0]}-{args.shard[-1]}" if args.shard else "ctan-a-z"
        # the next run goes on where time ended one of this
        ended = {key for key in made if not open_ended(runner.out / key, tree.year, args.timeout)}
        keep_left(out, tree.year, shard, *(len({*of} - ended) for of in (missing, stale)))
        if todo and not made:
            sys.exit(f"{left} packages are due and none was run")


def open_ended(folder, year, limit):
    """Whether time ended a load kept in `folder` of its last archive before all that another run would find."""
    key = f"{FORMAT} {(read_kept(folder / 'done.json.gz') or {}).get('archive')}"
    loads = [read_kept(at) or {} for at in folder.glob(f"*.{year}.load.json.gz")]
    return any(retried(load) or unfinished(load, limit) for load in loads if load.get("key") == key)


def mark_of(runner, entry):
    """What a finished package's record says of its run: the next one is due when one of it is another."""
    version = (entry.get("version") or {}).get("date") or ""
    return {"satex": runner.version, "format": FORMAT, "version": version}


def from_ctan(runner, tree, key, path, mark, limit, kept=None):
    """The runs of one package only CTAN has."""
    done, runs, about = runner.out / key / "done.json.gz", 0, {}
    try:
        with unpacked_from_ctan(runner, tree, path, limit, kept) as (root, digest):
            about = {"archive": digest}
            runs = len(list(outside(runner, tree, root, done.parent, tree.year, True, limit, str(tree.year), digest)))
    except (NoPackage, TooLarge) as why:
        about = {"note": str(why)}
    # the network or what one archive holds: tried again next time, and no reason to leave out the packages after it
    except (OSError, ValueError, zipfile.BadZipFile) as why:
        print(f"{key}: {why}", file=sys.stderr, flush=True)
        keep(done, (read_kept(done) or {}) | {"failed": str(why)[:200]})
        return
    keep(done, mark | about)
    print(f"{datetime.datetime.now():%H:%M:%S} {key} {runs} runs {about.get('note', '')}", flush=True)
    time.sleep(1)


def extra(args):
    """Runs satex over the packages of `--list`, each tag of one as a release of it, against the newest tree."""
    out, found = args.out.resolve(), {}
    with runs_of(args, "extra") as (runner, trees):
        tree, listed = trees[max(trees)], extra_list(args.list.read_text())

        def make(release):
            url, folder, tag, pin, last = release
            at = runner.out / extra_name(url, folder).replace("/", "~")
            try:
                found[release] = unpacked_from_git(url, pin, at)
            except (OSError, ValueError, tarfile.TarError, zipfile.BadZipFile) as e:
                print(f"{url} {tag}: {e}", file=sys.stderr, flush=True)
                return
            root = found[release][0] / folder
            for path, stage in outside(runner, tree, root, at / "raw", pin[:12], last, args.timeout, tag, pin):
                print(f"{extra_name(url, folder)} {tag} {stage} {path}", flush=True)

        todo = [(url, folder, *of, of == pins[-1]) for url, folder, pins in listed for of in pins]
        left = len(todo) - len(work_off(runner.room, todo, make, args.jobs))
        known = [
            entry_of(url, folder, [r for r in todo if r in found and r[:2] == (url, folder)], found)
            for url, folder, _ in listed
        ]
        (runner.out / "list.json").write_text(json.dumps([entry for entry in known if entry["releases"]]))
        keep_left(out, tree.year, "extra", left)


def unpacked_from_git(url, pin, at):
    """`(folder of its files, bytes of the archive)` of a pinned release."""
    to, data = at / pin[:12], fetched(url, pin, at / f"{pin}.archive")
    if not to.is_dir():
        unpacked(data, to)
    top = list(to.iterdir())
    return (top[0] if len(top) == 1 and top[0].is_dir() else to), len(data)


def entry_of(url, folder, releases, found):
    """What the site says of a package of `--list`: its `releases` that could be had, their pins, its readme."""
    pin_of = lambda tag, pin: {"tag": tag, "commit" if len(pin) == 40 else "sha256": pin}
    entry = {"name": extra_name(url, folder), "url": url, "releases": [pin_of(*r[2:4]) for r in releases], "size": 0}
    if releases:
        root, entry["size"] = found[releases[-1]]
        is_readme = lambda p: re.fullmatch(r"(?i)readme(\.(md|txt))?", p.name)
        readmes = sorted((p.name for p in (root / folder).iterdir() if is_readme(p)), key=len)
        pin = releases[-1][3]
        if len(pin) == 40 and readmes:
            entry["readme"] = "/".join(filter(None, [at_commit(url, pin)[1], folder, readmes[0]]))
    return entry
