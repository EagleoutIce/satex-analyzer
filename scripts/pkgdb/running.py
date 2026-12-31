"""Runs satex for one tree and engine at a time, with one cache for all, each run with the same environment, whatever
that of the user is ([`Runner.env`])."""

import collections
import datetime
import functools
import hashlib
import json
import os
import re
import shlex
import signal
import sys
import threading
from pathlib import Path

from .machine import Cut, keep, limited, read_kept, said_by
from .schema import LATEX_OF
from .tree import STYLE, latex_reads, opening, under
from .work import work_off

STEPS = 400_000_000  # of a run: counted the same everywhere, so where a run ends is no matter of the machine


CACHE = "16GiB"  # what the caches of these runs may take: satex drops what was used longest ago


def fixed(tree):
    """What every run is told that it would else take from the machine: the date and the system. [`Runner.env`] is the
    environment it may read. Its end is counted in steps; the seconds of a run only decide whether it is made
    again."""
    return {
        "clock": f"{tree.clock}T00:00+00:00",
        "platform": "linux",
        "shell_escape": "restricted",
        "limits.seconds": 0,
        "limits.steps": STEPS,
        "limits.probe_steps": PROBE,
        "kernel": "latex2e",
    }


def flags(settings):
    return [x for k, v in settings.items() for x in ("--set", f"{k}={v if isinstance(v, str) else json.dumps(v)}")]


def cut(diagnostics):
    """What ended a run before the end of its document, "" if nothing did."""
    return next((f"stopped, {r['message'][:200]}" for r in diagnostics if r.get("code") == "budget-exhausted"), "")


def answers(said):
    """`{query: its records}` of what satex printed, and why it is no whole answer, "" for one that is. A query that
    failed has no records, which is not the same as none."""
    if lacks := next((a for a in said if not isinstance(a.get("records"), list)), None):
        return {}, f"no answer to {lacks.get('type')}: {str(lacks.get('error'))[:200]}"
    got = {a["type"]: a["records"] for a in said}
    return got, cut(got.get("diagnostics", ()))


def tidied(value, roots):
    """A record without the places on this machine: `roots` are the folders it was made from, the longest first."""
    if isinstance(value, str):
        for root in roots:
            value = value.replace(f"{root}/", "").replace(root, "")
        return value
    if isinstance(value, dict):
        return {tidied(k, roots): tidied(v, roots) for k, v in value.items()}
    return [tidied(v, roots) for v in value] if isinstance(value, list) else value


NO_PROGRAM = 126, 127  # what the shell says where a program cannot run
KILLED = "ended by"  # with a signal: the machine's doing or a crash, tried again the next time
RAISED = "errmessage", "tex_errmessage:D"  # the primitive that raised an error, under its two names


PROBE = (
    500_000  # tokens of one trial call: a command that never ends one is known after a quarter of the default as well
)


class Runner:
    def __init__(self, satex, out, room, cache=None):
        self.satex, self.out, self.room = Path(satex).resolve(), out, room
        self.engines = {}  # path: the engine it loads in
        self.formats = {}  # path: the format it is for, where that is not LaTeX
        self.via = {}  # release and path: the preamble a file is loaded by, where it is not loaded as its name says
        self.users, self.definers = {}, {}  # of the last pack: by file name, by command
        self.setup = {}  # path: settings its runs have
        self.spent = collections.Counter()  # thread: seconds of computing
        self.cache = cache or out / "cache"
        self.cache.mkdir(parents=True, exist_ok=True)
        self.no_fonts = self.cache / "programs"
        self.no_fonts.mkdir(exist_ok=True)
        fonts = self.no_fonts / "fc-list"
        fonts.write_text("#!/bin/sh\nexit 0\n")
        fonts.chmod(0o755)
        said = said_by(
            [str(self.satex), "--version", "--format", "json"], 20, {"PATH": "/usr/bin:/bin", "HOME": "/nonexistent"}
        )
        about = json.loads(said) if said.startswith("{") else {}
        # the digest of its sources, the same for every build of them
        self.version = (about.get("source") or hashlib.sha256(self.satex.read_bytes()).hexdigest())[:12]
        self.program = f"{about.get('version', '')} ({about.get('commit', '')})"
        self.meant = {}
        self.last = {}  # thread: its last command, to make a failed run again
        self.warm, self.live, self.lock = {}, set(), threading.RLock()
        self.locks = collections.defaultdict(
            threading.RLock
        )  # release, engine and format: one builds what the others wait for

    def kept(self, at, tree, make):
        """The value of the file `at`, a map, made anew for another satex and for another state of the release."""
        key = [self.version, tree.state]
        old = read_kept(at)
        if not old or old.get("key") != key:
            old = {"key": key} | make()
            keep(at, old)
        return old

    def turn(self, *key):
        with self.lock:
            return self.locks[key]

    def ready(self, trees, newest, jobs):
        """Builds what every run needs before the first of them: no package pays for a kernel."""

        def one(kernel):
            tree, engine = kernel
            try:
                self.kernel(tree, engine)
            except Cut as e:
                print(f"{tree.year} {engine}: {e}", file=sys.stderr, flush=True)

        engines = lambda year: LATEX_OF if year == newest else ("pdftex",)
        work_off(self.room, [(tree, engine) for year, tree in trees.items() for engine in engines(year)], one, jobs)

    def env(self, tree):
        """Nothing of the user's: the release's programs alone and a system without fonts (an `fc-list` that lists none:
        with no answer at all, fontspec's search for a missing font has no end), no tree
        beside the release's, one language, one time zone, one date."""
        none = "/nonexistent"
        day = int(datetime.datetime.fromisoformat(f"{tree.clock}T00:00+00:00").timestamp())
        return {
            "PATH": os.pathsep.join((str(tree.bin), str(self.no_fonts))),
            "HOME": none,
            **dict.fromkeys(("TEXMFHOME", "TEXMFVAR", "TEXMFCONFIG", "TEXMFLOCAL", "XDG_CONFIG_HOME"), none),
            "LC_ALL": "C",
            "TZ": "UTC",
            "TMPDIR": str(self.cache),
            "SOURCE_DATE_EPOCH": str(day),
            "FORCE_SOURCE_DATE": "1",
            "SATEX_CACHE": str(self.cache),
            "SATEX_NO_SETUP": "1",
        }

    def start(self, tree, path):
        """The file a run of `path` begins with: itself, else a document that reads it."""
        form, text = opening(path)
        if via := self.via.get((tree.year, path)):
            form, text = latex_reads(via)
        if text is None:
            return tree.dist / path
        return self.written(tree, path.replace("/", "~"), form, text)

    def written(self, tree, name, form, text):
        """A document of `form` for a release, written once a run for all threads: an earlier run's may be another."""
        at = self.cache / "starts" / str(tree.year) / f"{name}.tex"
        if str(at) not in self.formats:
            at.parent.mkdir(parents=True, exist_ok=True)
            part = at.with_suffix(f".{threading.get_ident()}")
            part.write_bytes(text.encode())
            part.replace(at)
        self.formats[str(at)] = form
        return at

    def beside(self, tree, path, engine):
        """`path` as a document of one folder for LuaTeX: satex keeps a LuaTeX kernel for each folder a run begins in,
        and building it takes longer than most packages."""
        if engine != "luatex" or Path(path).suffix not in STYLE or not Path(path).is_relative_to(tree.dist):
            return path
        at = self.cache / "starts" / str(tree.year) / f"lua-{threading.get_ident()}.tex"
        at.parent.mkdir(parents=True, exist_ok=True)
        stem, a_class = Path(path).stem, Path(path).suffix == ".cls"
        load = f"\\documentclass{{{stem}}}\n" if a_class else f"\\documentclass{{article}}\n\\usepackage{{{stem}}}\n"
        at.write_text(f"{load}\\begin{{document}}\n\\end{{document}}\n", encoding="utf-8")
        return at

    def bare(self, tree, form):
        """What a run begins with that loads nothing but the format and article.cls. It lies where [`Runner.start`] has
        its documents: satex keeps a kernel of their own for files beside those the kernel reads, as article.cls is."""
        text = latex_reads("")[1] if form == "latex2e" else "x\n\\bye\n"
        return self.written(tree, f"bare-{form}", form, text)

    def run(self, tree, args, limit, settings=None):
        """(parsed stdout, stderr, processor seconds) of one satex run, ended after `limit` seconds of computing.
        `settings` are its own beside the [`fixed`] ones."""
        own = {
            "cache.document": False,
            "load.expect_detect": False,
            "cache.background": "no",
            "limits.cache_size": CACHE,
        }
        own |= fixed(tree) | settings if settings is not None else {}
        args = [str(self.satex), *args, *flags(own), "--no-config", "--max-memory", "4GiB"]
        self.last[threading.get_ident()] = shlex.join(args)
        ended = self.ended(args, limit, self.env(tree))
        self.spent[threading.get_ident()] += ended.computing
        if ended.late:
            return None, f"stopped after {limit} s", ended.computing
        try:
            return json.loads(ended.out), ended.said, ended.computing
        except ValueError:
            code = f"exit code {ended.code}" if ended.code >= 0 else f"{KILLED} {signal.Signals(-ended.code).name}"
            why = ended.said.strip().splitlines()[-1:]
            return None, ": ".join([code, *why])[:300], ended.computing

    def ended(self, args, limit, env):
        """How a run ends that may start and is not stopped for want of memory: until then it is made again."""
        while True:
            self.room.wait()
            with self.room.run() as shed:
                ended = limited(args, limit, env, self.cache, self.live, shed)
            missing = ended.code in NO_PROGRAM and (ended.said.strip() or f"exit code {ended.code}")
            self.room.started(missing)
            if not missing and not ended.shed:
                return ended

    def ask(self, tree, path, queries, engine="pdftex", limit=60, dirs=(), batches=(), more=None, probe=False):
        """`probe`: whether satex may call commands to see what they take, by far the dearest part. `more`: settings
        of this run, in place of the file's own."""
        path = self.beside(tree, path, engine) if not dirs and not batches else path
        request = self.cache / f"request-{threading.get_ident()}.json"
        request.write_text(
            json.dumps(
                {
                    "file": str(path),
                    "config": {
                        **fixed(tree),
                        "engine": engine,
                        "kernel": self.formats.get(str(path), "latex2e"),
                        "cache.document": False,
                        "cache.answers": probe,
                        # whether it loads is a question of one TeX run on a clean folder: a later run of a build
                        # reads what the first one wrote, as metatex does, which then asks for METAFONT's log
                        "limits.build_runs": 1,
                        "limits.probe_steps": PROBE if probe else 1,
                        **(self.setup.get(str(path), {}) if more is None else more),
                        **({"search_paths": list(dirs)} if dirs else {}),
                        **({"load.unpack": list(batches)} if batches else {}),
                    },
                    "queries": [
                        *queries,
                        *([] if any(q["type"] == "diagnostics" for q in queries) else [{"type": "diagnostics"}]),
                    ],
                }
            ),
            encoding="utf-8",
        )
        got, err, seconds = self.run(tree, ["query", "--request", str(request)], limit)
        self.last[threading.get_ident()] += f" # {request.read_text(encoding='utf-8')}"
        if not isinstance(got, list):
            return None, err, seconds
        got, why = answers(got)
        return (None, why, seconds) if why else (got, err, seconds)

    def kernel(self, tree, engine, form="latex2e"):
        """The names the kernel and article.cls define. Builds the kernel's cache, which no package's time limit has
        to pay for."""
        key = (tree.year, engine, form)
        with self.turn(*key):
            return self.warm.get(key) or self.warmed(tree, engine, key)

    def meanings(self, tree, engine, names, form="latex2e"):
        """{name: its meanings in LaTeX before any package is loaded}, for those of `names` that have one."""
        key = tree.year, engine, form
        at = self.cache.parent / f"meanings-{tree.year}-{engine}-{form}.json.gz"
        with self.turn(*key):
            if key not in self.meant:
                self.meant[key] = self.kept(at, tree, lambda: {"names": {}})
            had = self.meant[key]["names"]
            if new := sorted(self.before(tree, engine, names, form) - had.keys()):
                said = known_of(self, tree, self.bare(tree, form), new, engine, 300)
                had |= {n: said.get(n, []) for n in new}
                keep(at, self.meant[key])
            return {n: had[n] for n in names if had.get(n)}

    def before(self, tree, engine, names, form="latex2e"):
        """Those of `names` that mean something in LaTeX before any package is loaded, primitives and all."""
        return self.kernel(tree, engine, form)[0] & set(names)

    def warmed(self, tree, engine, key):
        if key not in self.warm:
            got, err, _ = self.ask(
                tree, self.bare(tree, key[2]), [{"type": "scope", "lean": True}, {"type": "project"}], engine, 900
            )
            if not got:
                raise Cut(f"the kernel of {tree.year} does not load in {engine}: {err}")
            self.warm[key] = (
                {r["name"] for r in got["scope"]},
                # `\fmtversion` is the release of LaTeX only where the format is LaTeX
                next((r["kernel"] for r in got["project"] if r.get("kind") == "document" and key[2] == "latex2e"), ""),
            )
            if engine == "pdftex" and key[2] == "latex2e":
                (self.out / f"kernel-{tree.year}.json").write_text(json.dumps(sorted(self.warm[key][0])))
        return self.warm[key]

    @functools.lru_cache(maxsize=None)
    def files_named(self, tree):
        """How many files of the installation have a style's or a class's name."""
        return collections.Counter(p.name for p in under(tree.dist / "tex", "*.sty", "*.cls"))

    def stop(self, *_):
        """Ends every satex this process started. What is kept is whole: each record is moved into place."""
        for pid in list(self.live):
            try:
                os.killpg(pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
        print("stopped", flush=True)
        os._exit(0)

    def tidy(self):
        """Drops what satex keeps of a document for its next run, which here does not come. It does so for a feature
        model whatever `cache.document` says."""
        for kept in ("document-*", "checkpoints-*", "kept-*"):
            for at in self.cache.glob(kept):
                at.unlink(missing_ok=True)


def left(record, n):
    record.pop("unexplained", None)
    if n:
        record["unexplained"] = n


def meaning(r):
    """What `\\meaning` tells of an `explain` record, shortened."""
    # LaTeX's form of a command each font encoding has its own of: another encoding declared last is no other command
    body = re.sub(r"^\\([^\\\s]+)-cmd\s*(\\.+?)\s*\\\1\2\s*$", r"each encoding's \2", r.get("body") or "", flags=re.S)
    said = [r.get("arity"), r.get("parameters"), body] if r.get("body") is not None else [r.get("tag"), r.get("value")]
    return hashlib.sha256(json.dumps(said).encode()).hexdigest()[:12]


def known_of(runner, tree, full, names, engine, limit=60):
    """{name: its meanings} for those of `names` that mean something after `full` is loaded, whoever defines them."""
    if not names:
        return {}
    got, why, _ = runner.ask(tree, full, [{"type": "explain", "names": sorted(names)}], engine, limit, more={})
    if got is None:
        raise Cut(why)
    out = {}
    # a name without a meaning has no record, a primitive one without a `tag`
    for r in got["explain"]:
        if r.get("tag") != "undefined" and r["name"] in names:
            out.setdefault(r["name"], []).append(meaning(r))
    return out
