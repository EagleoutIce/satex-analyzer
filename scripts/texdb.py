#!/usr/bin/env python3
"""What satex knows about each package of TeX Live, for the site's TeX Live page.

    texdb.py collect --satex BIN --lists DIR --out DIR --tree YEAR=ROOT [--tree …] [--limit N] [--for SECONDS]
    texdb.py extra --satex BIN --out DIR --tree YEAR=ROOT [--list packages-extra.txt]
    texdb.py pins URL

`collect` runs one satex at a time (two with `--jobs 2`), the most loaded files first, and keeps each run's facts in OUT/raw. A run
whose package files are unchanged is not made again, so it can be stopped and started at will. The newest tree
gets every kind of run, an older one only the load that release comparisons need.
`extra` does the same for the packages of a list from outside TeX Live, whose tags are their releases.
`tlpdb_site.py --sat OUT` turns what is there into pages, through [`export`].
"""

import argparse, collections, itertools, contextlib, datetime, fcntl, functools, gzip, hashlib, io, json, lzma, os, re, shutil, signal, statistics, subprocess, sys, tarfile, tempfile, threading, time, urllib.parse, urllib.request, zipfile
from pathlib import Path

import tlpdb_site

FORMAT = 5  # of the kept runs: another number makes every run again
STAGES = ("load", "lint", "xetex", "luatex")  # the kinds of run, an older tree has the first
QUICK = 15  # seconds of computing for a first run
FEW = (120, 10)  # commands explained in the second sweep, and the seconds for them
BLOCK = 300  # packages that go through all releases before the next ones do
BASE, NAMED, FULL = range(3)  # how far a kept load went: what it defines, the documented commands explained, all of them
ENGINES = {"load": "pdflatex", "xetex": "xelatex", "luatex": "lualatex"}
FREE = 25 << 30  # bytes of disk to leave alone
WAIT = 10  # wall seconds a run may take per second of computing it may use
BUSY, MEMORY = 60, 10 << 20  # no run starts above this load, or with fewer KiB of memory available
WORKERS = 2  # satex runs at once, whatever runs here
CACHE = 4 << 30  # bytes the package caches of these runs may take


def room(out, end=float("inf"), wait=60):
    """Waits, and says so, until [`FREE`] bytes of the disk are left, at most until `end`."""
    said = False
    while shutil.disk_usage(out).free < FREE and time.monotonic() < end:
        said or print(f"{datetime.datetime.now():%H:%M:%S} the disk is nearly full, waiting", flush=True)
        said = True
        time.sleep(wait)
    said and print(f"{datetime.datetime.now():%H:%M:%S} the disk has room again", flush=True)


def calm():
    """Waits until the machine has room for a run."""
    while True:
        try:
            load = float(Path("/proc/loadavg").read_text().split()[0])
            free = int(re.search(r"MemAvailable:\s*(\d+)", Path("/proc/meminfo").read_text())[1])
        except OSError:
            return
        if load <= BUSY and free >= MEMORY:
            return
        time.sleep(10)


def public(name):
    """A name for users: one a document can type, letters or one other character. `@`, `_` and `:` mark internals by
    LaTeX's own convention, `\\\\x` holds the body of an `\\x` made with an optional argument."""
    return bool(re.fullmatch(r"\\(?:[^\W\d_]+\*?|[^\w\s@:])", name))


def usage_shape(usage):
    """`\\\\x[a][2]{3}` -> `[][]{}`: what a call takes, without the names and defaults of the arguments."""
    out, depth = [], 0
    for c in re.sub(r"^\\([A-Za-z@]+|.)", "", usage or ""):
        if c in "[{(<":
            depth += 1
            if depth == 1:
                out.append(c)
        elif c in "]})>":
            depth -= 1
            if depth == 0:
                out.append(c)
        elif depth == 0:
            out.append(c)
    return "".join(out)


class Tree:
    def __init__(self, year, root):
        self.year, self.root = year, Path(root).expanduser()
        self.dist = self.root / "texmf-dist"
        found = sorted(self.root.glob("bin/*/kpsewhich"))
        if not found or not self.dist.is_dir():
            sys.exit(f"{self.root}: no TeX Live installation")
        self.bin = found[0].parent


def own_files(p):
    """The package's styles and classes a LaTeX run can find, `texmf-dist` cut off."""
    return [f.removeprefix("texmf-dist/") for f in p["run"] if f.startswith("texmf-dist/tex/") and f.endswith((".sty", ".cls"))
            and f.split("/")[2] not in ("context", "latex-dev")]


RAISED = "errmessage", "tex_errmessage:D"  # the primitive that raised an error, under its two names
PROBE = 500_000  # tokens of one trial call: a command that never ends one is known after a quarter of the default as well


class Runner:
    def __init__(self, satex, out, cache=None):
        self.satex, self.out = Path(satex).resolve(), out
        self.read = None, {}
        self.engines = {}  # path: the engine it loads in
        self.setup = {}  # path: settings its runs have, what it needs before it
        self.spent = collections.Counter()  # thread: seconds of computing
        self.gentle = False  # leaves its place to other collections after a run for as long as that took
        self.cache = cache or out / "cache"
        self.cache.mkdir(parents=True, exist_ok=True)
        self.version = hashlib.sha256(self.satex.read_bytes()).hexdigest()[:12]
        self.meant = {}
        self.known, self.warm, self.names, self.live, self.lock = {}, {}, {}, set(), threading.RLock()

    def env(self, tree):
        env = {k: v for k, v in os.environ.items() if not k.startswith(("TEXMF", "SATEX_"))}
        # only the release: the user's own tree and settings are not TeX Live's
        return dict(env, PATH=f"{tree.bin}:{env['PATH']}", SATEX_CACHE=str(self.cache), SATEX_NO_SETUP="1", TEXMFHOME="/nonexistent")

    @contextlib.contextmanager
    def place(self):
        """One of the [`WORKERS`] places for a satex run that all collections with this cache share."""
        files, began = [open(self.cache / f"place-{i}", "w") for i in range(WORKERS)], None
        try:
            while True:
                for f in files:
                    try:
                        fcntl.flock(f, fcntl.LOCK_EX | fcntl.LOCK_NB)
                        began = time.monotonic()
                        yield
                        return
                    except BlockingIOError:
                        pass
                time.sleep(0.05)
        finally:
            for f in files:
                f.close()
            if self.gentle and began:
                time.sleep(time.monotonic() - began)

    def run(self, tree, args, limit):
        """(parsed stdout, stderr, processor seconds) of one satex run, ended after `limit` seconds of computing. On a
        busy machine it may wait [`WAIT`] times as long."""
        with self.place(), tempfile.TemporaryFile(dir=self.cache) as out, tempfile.TemporaryFile(dir=self.cache) as err:
            p = subprocess.Popen(["sh", "-c", 'ulimit -t "$0"; exec "$@"', str(limit), str(self.satex), *args, "--no-config", "--set", "cache.document=false", "--set", "kernel=latex2e", "--set", "load.expect_detect=false", "--set", "cache.background=no",
                                  "--max-memory", "4GiB"], env=self.env(tree), cwd=self.cache, stdin=subprocess.DEVNULL, stdout=out, stderr=err, start_new_session=True)
            self.live.add(p.pid)
            end, killed = time.monotonic() + limit * WAIT, False
            while True:
                pid, status, used = os.wait4(p.pid, os.WNOHANG)
                if pid:
                    break
                if time.monotonic() > end and not killed:
                    os.killpg(p.pid, signal.SIGKILL)
                    killed = True
                time.sleep(0.05)
            self.live.discard(p.pid)
            p.returncode = os.waitstatus_to_exitcode(status)
            cpu = used.ru_utime + used.ru_stime
            self.spent[threading.get_ident()] += cpu
            out.seek(0), err.seek(0)
            text, said = out.read(), err.read().decode("utf-8", "replace")
        if killed or p.returncode in (-signal.SIGXCPU, -signal.SIGKILL):
            return None, f"stopped after {limit} s", cpu
        try:
            return json.loads(text), said, cpu
        except ValueError:
            return None, (said.strip().splitlines() or [f"exit code {p.returncode}"])[-1][:300], cpu

    def ask(self, tree, path, queries, engine="pdftex", limit=60, dirs=(), batches=(), more=None):
        """`more`: settings of this run, in place of the ones [`settle`] found for the file."""
        request = self.cache / f"request-{threading.get_ident()}.json"
        request.write_text(json.dumps({"file": str(path), "config": {"engine": engine, "kernel": "latex2e", "cache.document": False, "limits.probe_steps": PROBE, **(self.setup.get(str(path), {}) if more is None else more), **({"search_paths": list(dirs)} if dirs else {}), **({"load.unpack": list(batches)} if batches else {})}, "queries": queries}))
        got, err, seconds = self.run(tree, ["query", "--request", str(request)], limit)
        return ({a["type"]: a.get("records") or [] for a in got} if isinstance(got, list) else None), err, seconds

    def kernel(self, tree, engine):
        """The names the kernel and article.cls define. Builds the kernel's cache, which no package's time limit has to pay for."""
        key = (tree.year, engine)
        with self.lock:
            return self.warm.get(key) or self.warmed(tree, engine, key)

    def meanings(self, tree, engine, names):
        """{name: its meanings in LaTeX before any package is loaded}, for those of `names` that have one."""
        key = tree.year, engine
        with self.lock:
            meant = self.meant.setdefault(key, {})
            new = [n for n in names if n not in meant]
        found = known_of(self, tree, tree.dist / "tex/latex/base/article.cls", new, engine)
        with self.lock:
            meant.update({n: found.get(n, []) for n in new})
            return {n: meant[n] for n in names}

    def before(self, tree, engine, names):
        """Those of `names` that mean something in LaTeX before any package is loaded, primitives and all: asked once
        for all names the index has, then known. For another engine than pdfTeX, which few packages need, only these."""
        if engine != "pdftex":
            return set(known_of(self, tree, tree.dist / "tex/latex/base/article.cls", names, engine))
        with self.lock:
            key = f"{tree.year}-{engine}"
            if key not in self.known:
                kept = self.cache.parent / f"before-{key}.json"
                if not kept.exists():
                    every = sorted({n for of in self.defines(tree).values() for n in of})
                    found = [n for i in range(0, len(every), 20_000) for n in known_of(self, tree, tree.dist / "tex/latex/base/article.cls", every[i:i + 20_000], engine, 300)]
                    kept.write_text(json.dumps([self.version, found]))
                self.known[key] = set(json.loads(kept.read_text())[1]) | self.kernel(tree, engine)[0]
            return self.known[key] & set(names)

    def warmed(self, tree, engine, key):
        if key not in self.warm:
            got, err, _ = self.ask(tree, tree.dist / "tex/latex/base/article.cls", [{"type": "scope", "lean": True}, {"type": "project"}], engine, 900)
            if not got:
                sys.exit(f"TeX Live {tree.year}, {engine}: the kernel does not load: {err}")
            if engine == "pdftex":
                (self.out / f"kernel-{tree.year}.json").write_text(json.dumps(sorted(r["name"] for r in got["scope"])))
            self.warm[key] = ({r["name"] for r in got["scope"]}, next((r["kernel"] for r in got["project"] if r.get("kind") == "document"), ""))
        return self.warm[key]

    def defines(self, tree):
        """{file: the names for users it defines}, from the index of the installation."""
        with self.lock:
            if tree.year not in self.names:
                self.names[tree.year] = self.index(tree)
            return self.names[tree.year]

    def index(self, tree):
        of = collections.defaultdict(list)
        for name, files in load_counts(self, tree)["defines"].items():
            for f in files:
                of[f].append("\\" + name)
        return of

    def texts(self, tree):
        """{name: text} of each style and class of the installation and what they read, for one release at a time."""
        with self.lock:
            if self.read[0] != tree.year:
                self.read = tree.year, {p.name: p.read_text(errors="replace") for p in (tree.dist / "tex").rglob("*") if p.suffix in (".sty", ".cls", ".def") or p.name.endswith(".code.tex")}
            return self.read[1]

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
        """A run's document caches answer no other run. Package caches do, up to [`CACHE`]."""
        packages = []
        for f in self.cache.iterdir():
            if f.name.startswith(("document-", "checkpoints-", "kept-")):
                f.unlink(missing_ok=True)
            elif f.name.startswith("package-"):
                try:
                    s = f.stat()
                except FileNotFoundError:
                    continue
                packages.append((s.st_mtime, s.st_size, f))
        left = sum(s for _, s, _ in packages)
        for _, size, f in sorted(packages, key=lambda x: x[0]):
            if left < CACHE:
                break
            f.unlink(missing_ok=True)
            left -= size


def own_tex(p):
    """Every file of the package a TeX run can read, `texmf-dist` cut off."""
    return {f.removeprefix("texmf-dist/") for f in p["run"] if f.startswith("texmf-dist/tex/")}


def reduced(got, own, kernel, dist, defines):
    """A load's records cut to the facts of the package's `own` files: what it defines, and what it changes besides."""
    rel = lambda r: (r.get("path") or "").removeprefix(f"{dist}/")
    mine = lambda r: rel(r) in own
    files, others, defs, redefines = [], set(), {}, []
    for r in got["side-effects"]:
        name = r["name"]
        if r["tag"] == "variable-definition":
            if not mine(r):
                others.add(name)
                continue
            if rel(r) not in files:
                files.append(rel(r))
            if (name in kernel or name in others) and name not in defs and name not in redefines:
                redefines.append(name)
            defs[name] = {"f": files.index(rel(r)), "l": r["line"]}
    for r in got.get("definitions", []):
        if mine(r):
            if rel(r) not in files:
                files.append(rel(r))
            defs.setdefault(r["name"], {"f": files.index(rel(r)), "l": r["line"]})
    # what a file defines with no macro's help is no side effect of one
    for r in got["files"]:
        if mine(r):
            if rel(r) not in files:
                files.append(rel(r))
            for name in defines.get(rel(r).rsplit("/", 1)[-1], ()):
                if name in kernel and name not in defs and name not in redefines:
                    redefines.append(name)
                defs.setdefault(name, {"f": files.index(rel(r))})
    messages = [r for r in got["occurrences"] if r["kind"] == "message"]
    return {
        "files": files, "defs": defs, "redefines": redefines, "others": sorted(others - kernel - set(defs)),
        "ident": {r["key"]: r["detail"] for r in got["occurrences"] if r["kind"] == "identification"},
        "errors": [[r["key"][:300], r["file"]] for r in messages if r.get("detail") in RAISED],
        "requested": [re.sub(r"\s+", " ", r["key"])[:300] for r in messages if "You have requested" in r["key"]],
        "loads": [[r["kind"], r["name"], r["by"], (r.get("provided") or ""), r["status"], r.get("depth", 0)] for r in got["dependencies"]],
        "catcodes": [[r["key"], r["kind"], r["detail"]] for r in got.get("catcodes", [])],
        "keys": [{k: r[k] for k in ("key", "kind", "default", "choices", "argument") if r.get(k)} for r in got.get("keys", []) if mine(r) and not r.get("internal")],
        "tagging": {r["name"]: r["detail"] for r in got.get("tagging", []) if r["kind"] == "status"},
    }


def asserts(text):
    """`[what, date]` of each release a file asks for: `\\NeedsTeXFormat{LaTeX2e}[date]`, `\\RequirePackage{a,b}[date]`."""
    code = "\n".join(re.sub(r"(?<!\\)%.*", "", line) for line in text.splitlines())
    out = []
    for command, names, date in re.findall(r"\\(NeedsTeXFormat|RequirePackage(?:WithOptions)?|LoadClass(?:WithOptions)?)\s*(?:\[[^\]]*\]\s*)?\{([^{}]*)\}\s*\[\s*(\d{4}[/-]\d\d?[/-]\d\d?)", code):
        out += [["format" if command[0] == "N" else "package" if command[0] == "R" else "class", n.strip(), date] for n in names.split(",") if n.strip()]
    return out


EXPLAINED = ("tag", "parameters", "signature", "effective", "usage", "takes", "certain", "does", "documentation", "types", "error", "when",
             "creates", "expands", "value", "redefined", "by", "left_out")


def explain(runner, tree, full, own, record, limit, root, dirs=(), batches=(), engine="pdftex", most=1 << 30):
    """Adds what each command for users is, documented ones first, then those of the first files, for `limit` seconds of computing. The number left out
    is `unexplained`."""
    manual, defs = record.get("docs", {}), record["defs"]
    todo = sorted((n for n in defs if public(n) and "tag" not in defs[n]), key=lambda n: (n[1:] not in manual, n in record["redefines"], defs[n]["f"], n))
    todo, later = todo[:most], len(todo[most:])
    used, size = 0, min(120, most // 3)
    while todo and used < limit:
        names, todo = todo[:size], todo[size:]
        more, _, cpu = runner.ask(tree, full, [{"type": "explain", "names": names}], engine, min(60, limit), dirs=dirs, batches=batches)
        used += cpu
        if more is None:
            # one of them takes too long: fewer at once, so that it keeps the others from few
            todo, size = names + todo, size // 4
            if size < 4:
                break
            continue
        for r in more["explain"]:
            at = (r.get("path") or "").removeprefix(f"{root}/")
            # a command only the preamble may use has a second record, the error it is in the document
            if r["name"] in defs and "tag" in r and "tag" not in defs[r["name"]] and at in own:
                if at not in record["files"]:
                    record["files"].append(at)
                defs[r["name"]] |= {"f": record["files"].index(at), "l": r["line"]} | {k: r[k] for k in EXPLAINED if r.get(k) not in (None, "", [])}
        for n in names:  # one the file may define on another path, or that another file has taken over since
            if "tag" not in defs[n]:
                del defs[n]
    left(record, later + len(todo))


def left(record, n):
    record.pop("unexplained", None)
    if n:
        record["unexplained"] = n


def linted(got, err):
    """A lint run's findings and, from its last line of stderr, what it cost."""
    line = next((l for l in reversed(err.splitlines()) if l.startswith("{")), "{}")
    stats = json.loads(line)
    return {"stats": {k: stats.get(k) for k in ("steps", "seconds", "exhausted", "stopped", "forks", "limits_hit", "phases_ms")},
            "lint": [[f["severity"], f["code"], f["category"], f["file"], f["line"], f["message"][:400], f["name"]] for f in got]}


def cost(got, err, cpu):
    """A lint run's facts, its cost as processor time: the clock says how busy the machine was."""
    record = linted(got, err)
    record["stats"]["cpu"] = round(cpu, 3)
    return record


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
    got, _, _ = runner.ask(tree, full, [{"type": "explain", "names": sorted(names)}], engine, limit, more={"limits.probe_steps": 1})
    out = {}
    # a name without a meaning has no record, a primitive one without a `tag`
    for r in (got or {}).get("explain", []):
        if r.get("tag") != "undefined" and r["name"] in names:
            out.setdefault(r["name"], []).append(meaning(r))
    return out


CHECKED = 2  # what [`confirm`] does, counted up when it does more


def confirm(runner, tree, path, own, record):
    """Keeps of the names a load seems to define those that are the package's behind it, and of the ones it seems to
    redefine those whose meaning is another one there: a `\\providecommand` of a name there is does nothing, and what is
    set for a while or in a group is gone. Leaves the record as it is where the run did not end."""
    full, defs, engine = tree.dist / path, record["defs"], record["engine"]
    again = [n for n in record["redefines"] if public(n)]
    unseen = [n for n, d in defs.items() if public(n) and n not in again and "tag" not in d]
    after, before = {}, {}
    if names := again + unseen:
        got, _, _ = runner.ask(tree, full, [{"type": "explain", "names": names}], engine, 2 * QUICK, more=runner.setup.get(str(full), {}) | {"limits.probe_steps": 1})
        if got is None:
            return
        for r in got["explain"]:
            if (r.get("path") or "").removeprefix(f"{tree.dist}/") in own and r.get("tag") != "undefined":
                after.setdefault(r["name"], meaning(r))
        before = runner.meanings(tree, engine, again) if again else {}
    record["redefines"] = [n for n in again if n in after and after[n] not in before.get(n, [])]
    gone = {n for n in again if n not in record["redefines"]} | {n for n in unseen if n not in after}
    for n in gone:
        defs.pop(n, None)
    record["others"] = sorted({*record["others"], *again} - set(defs))
    record |= {"checked": CHECKED, "passing": sorted(gone)}


def yours(names, texts):
    """{name: whether the package tests for it} for those of `names` its own code has, names it takes from the user. One without
    its backslash there is an option or a key."""
    code = "\n".join(map(without_comments, texts))
    asked = {m[1] for m in TESTED_NAME.finditer(code)}
    return {n: n[1:] in asked for n in names if re.search(r"(?<![A-Za-z@])" + re.escape(n[1:]) + r"(?![A-Za-z@])", code)}


def yours(names, texts):
    """{name: whether the package tests for it} for those of `names` its own code has: names it takes from the user."""
    code = "\n".join(map(without_comments, texts))
    asked = {m[1] for m in TESTED_NAME.finditer(code)}
    return {n: n[1:] in asked for n in names if re.search(re.escape(n) + r"(?![A-Za-z@])", code)}


def lost(old, new):
    """The commands for users of one release's record that another's does not define."""
    return {n for n, d in old["defs"].items() if public(n) and ("l" in d or "tag" in d)} - set(new["defs"]) - set(new["others"])


def still(runner, tree, path, names, engine):
    """Those of `names` that mean something in LaTeX or after `path` is loaded, None where the run did not end."""
    if not names:
        return []
    there = runner.before(tree, engine, names)
    if not (rest := sorted(names - there)):
        return sorted(there)
    got, _, _ = runner.ask(tree, tree.dist / path, [{"type": "explain", "names": rest}], engine, QUICK)
    return None if got is None else sorted(there | {r["name"] for r in got["explain"] if r.get("tag") != "undefined"} & names)


def neighbours(runner, trees, record, year, path, kept):
    """What of an older release's commands is still there though the package no longer defines it (LaTeX took it over):
    asked in the newer release, `still` in this one of the one before, `next` in the one after of this one."""
    done = {y: r for y in trees if y != year and (at := kept(y)).exists() and (r := read_kept(at)) and "defs" in r and r.get("key")}
    before, after = max((y for y in done if y < year), default=None), min((y for y in done if y > year), default=None)
    if before and (there := still(runner, trees[year], path, lost(done[before], record), record["engine"])) is not None:
        record["still"] = {str(before): there}
    if after and (trees[after].dist / path).is_file() and (there := still(runner, trees[after], path, lost(record, done[after]), done[after].get("engine", "pdftex"))) is not None:
        record["next"] = {str(after): there}


def reuse(record, other, same):
    """Takes what another release's run told of the commands that a file which is the `same` in both defines."""
    for n, d in other["defs"].items():
        f = other["files"][d["f"]]
        if "tag" in d and public(n) and "tag" not in record["defs"].get(n, {"tag": 0}) and same(f):
            if f not in record["files"]:
                record["files"].append(f)
            record["defs"][n] = d | {"f": record["files"].index(f)}
    left(record, sum(public(n) and "tag" not in d for n, d in record["defs"].items()))


def described(runner, tree, package, path, record, limit):
    """Adds the manual's words on the commands, and the options, which cost as much as the run."""
    ask = lambda q: (runner.ask(tree, tree.dist / path, [q], record["engine"], limit)[0] or {}).get(q["type"], [])
    record["docs"] = {r["name"]: [r["audience"], (r.get("text") or "")[:300]] for r in ask({"type": "docs", "filter": f"from={package}"})}
    record["options"] = [{k: r[k] for k in ("feature", "kind", "type", "default", "choices", "sets", "loads", "parent", "note") if r.get(k)}
                         for r in ask({"type": "feature-model", "names": [Path(path).stem]})]


def deeper(runner, trees, tree, path, own, record, others, depth, limit):
    """Explains more of the commands of a kept load, `others` {year: record} being the package's other releases."""
    full = tree.dist / path
    for year in sorted(others, reverse=True):
        dist = trees[year].dist
        if others[year].get("engine") == record["engine"]:
            reuse(record, others[year], lambda f: f in own and (dist / f).is_file() and (dist / f).read_bytes() == (tree.dist / f).read_bytes())
    if depth == FULL:
        explain(runner, tree, full, own, record, limit, tree.dist, engine=record["engine"])
    elif tree.year == max(trees):
        most, seconds = FEW
        explain(runner, tree, full, own, record, seconds, tree.dist, engine=record["engine"], most=most)


def raised(got):
    """The error messages of a run, as `(message, file, line)`."""
    return [(r["key"], r["file"], r.get("line") or 0) for r in got["occurrences"] if r["kind"] == "message" and r.get("detail") in RAISED]


def doubtful(got):
    """What satex could not follow in a run whose errors may come of that alone: what Lua gives, or a value in the message."""
    lua = next((r["message"] for r in got.get("diagnostics", []) if r.get("code") in ("lua-output", "lua-function")), None)
    lines = {(f, l) for _, f, l in raised(got)}
    near = next((r["message"] for r in got.get("diagnostics", []) if r.get("code", "").startswith("undecided-") and (r.get("file"), r.get("line")) in lines), None)
    return lua or near or ("a value in the message is not known" if any("\x02" in m for m, _, _ in raised(got)) else None)


TESTED_FILE = re.compile(r"\\(?:@if(package|class)(?:loaded|later)|If(Package|Class)(?:Loaded|AtLeast)\w*)\s*\{([\w.@-]+)\}|ver@([\w.-]+\.(?:sty|cls))")
TESTED_NAME = re.compile(r"\\(?:@ifundefined\s*\{|ifcsname\s+|ifdefined\s*\\|cs_if_exist(?:_p)?:NT?F?\s*\\|ifx\s*\\(?=[A-Za-z@]+\s*\\@?(?:undefined|relax)(?![A-Za-z@]))|renew(?:command|environment)\s*\*?\s*\{?\s*\\?)([A-Za-z@:_]+)")


def tested(texts, at):
    """What the files `{name: text}` ask whether it is there, or change because it must be: `x.sty`, `x.cls` and names,
    those nearest above the place `at` (file, line) of an error first."""
    found = {}
    for name, text in texts.items():
        for i, line in enumerate(text.splitlines(), 1):
            line = re.sub(r"(?<!\\)%.*", "", line)
            for m in TESTED_FILE.finditer(line):
                what = m[4] or m[3] + (".cls" if (m[1] or m[2]).lower() == "class" else ".sty")
                found.setdefault(what, []).append((name != at[0], i > at[1], abs(i - at[1])))
            for m in TESTED_NAME.finditer(line):
                found.setdefault(m[1], []).append((name != at[0], i > at[1], abs(i - at[1])))
    return sorted(found, key=lambda w: (min(found[w]), w))


def makers(names, texts, loads):
    """{name: the styles and classes among `texts` that define it, the most loaded first}, internal names too."""
    if not names:
        return {}
    one = "(" + "|".join(sorted(map(re.escape, names), key=len, reverse=True)) + ")(?![A-Za-z@:_])"
    rule = re.compile(r"\\(?:[gex]?def|(?:future)?let|(?:new|provide)command|newrobustcmd|DeclareRobustCommand|new(?:count|dimen|skip|toks|box|if|length)|cs_(?:new|set|gset)\w*:\w+)\s*\*?\s*\{?\s*\\" + one + r"|\\newenvironment\s*\*?\s*\{" + one)
    out = collections.defaultdict(set)
    for f, text in texts.items():
        for a, b in rule.findall(text):
            out[a or b].add(f)
    return {n: sorted(fs, key=lambda f: (-loads.get(f, 0), f)) for n, fs in out.items()}


TRIES, EACH = 6, 2  # runs with something loaded before, and files tried for one name


def readers(file, texts, loads):
    """The styles and classes that read `file`, the most loaded first."""
    rule = re.compile(r"\\(?:input|@@?input|InputIfFileExists)\s*\{?\s*" + re.escape(file) + r"(?![\w.])")
    return sorted((f for f, t in texts.items() if f.endswith((".sty", ".cls")) and file in t and rule.search(t)), key=lambda f: (-loads.get(f, 0), f))


def before_it(runner, tree, own, got, found):
    """The styles and classes that may have to stand before a package that ends in an error, the likeliest first: those
    its own files ask for, or that define what they ask for."""
    first = raised(got)[0]
    # the error may be one of a package it loads
    own = {f.rsplit("/", 1)[-1] for f in own} | {first[1]}
    others = runner.texts(tree)
    texts = {f: t for f, t in others.items() if f in own}
    read = {(r.get("path") or r.get("name") or "").rsplit("/", 1)[-1] for r in got["files"]}
    wants = [f["name"].removeprefix("\\") for f in found or [] if f["code"] == "undefined-control-sequence"]
    wants = list(dict.fromkeys(wants + tested({n: t for n, t in texts.items() if n in read}, first[1:])))
    loads, out = load_counts(runner, tree)["loads"], []
    of = makers([w for w in wants if "." not in w], {f: t for f, t in others.items() if f not in texts}, loads)
    for n, files in of.items():  # what a style reads (tikz.code.tex) is there with the style
        of[n] = sorted({s for f in files for s in ([f] if f.endswith((".sty", ".cls")) else readers(f, others, loads))}, key=lambda f: (-loads.get(f, 0), f))
    for w in wants:
        out += [f for f in ([w] if "." in w else of.get(w, [])[:EACH]) if f in others and f not in texts and f not in out]
    # the most loaded first: a class that loads what is needed would help as well
    return sorted(out[:2 * TRIES], key=lambda f: (-loads.get(f, 0), f))[:TRIES]


def certainty(found):
    """How sure satex's linter is of the errors a run raised: `error`, `warning` where TeX may raise one on a path the run
    could not decide, `info` where it may follow from something satex could not read. Without a row the run's word counts."""
    said = {f["severity"] for f in found or [] if f["code"] == "raised-error"}
    return next((s for s in ("error", "warning", "info") if s in said), "error")


def settle(runner, tree, path, own, got, queries, limit):
    """How a package loads whose plain run in pdfLaTeX ends in an error, found by runs alone: `(run, engine, facts)`. The
    facts say what it needs, `only` an engine, `needs` what stands before it, `shell` the shell, or else `open`, where
    a run was cut off or satex could not follow it, so that the error may not be the package's."""
    full, facts, doubt = tree.dist / path, {"tried": limit}, doubtful(got)
    found, _, _ = runner.run(tree, ["lint", "--format", "json", "-f", str(full)], limit)
    sure = certainty(found)
    if sure == "warning":
        return got, "pdftex", facts | {"maybe": raised(got)[0][0][:300]}
    if sure == "info":
        doubt = doubt or "the error may follow from what satex could not read"
    first = raised(got)[0][0][:300]
    japanese = [e for e in ("eptex", "euptex") if (tree.dist / "tex" / {"eptex": "platex", "euptex": "uplatex"}[e] / "base").is_dir()]

    def tries():
        # what a user of pdfLaTeX can do comes before another engine
        yield "pdftex", {"shell_escape": "full"}, {"shell": True}
        for file in before_it(runner, tree, own, got, found):
            yield "pdftex", {"load.expect": [file.rsplit(".", 1)[0]]}, {"needs": [file]}
        for engine in ("luatex", "xetex", *japanese):
            yield engine, {}, {"only": engine, "rejected": first}

    for engine, more, says in tries():
        try:
            runner.kernel(tree, engine)
        except SystemExit:  # this release has no such format
            continue
        again, _, _ = runner.ask(tree, full, queries, engine, limit, more=more)
        if again is None:  # what this one would say is not known
            facts["open"] = True
        elif not raised(again):
            facts.pop("open", None)
            if more:
                runner.setup[str(full)] = more
            if engine != "pdftex" and doubt:  # it may load in pdfLaTeX too
                facts["doubt"] = doubt
            if engine == "luatex":  # most of these are for both
                runner.kernel(tree, "xetex")
                other, _, _ = runner.ask(tree, full, queries, "xetex", limit, more={})
                facts["engines"] = ["luatex"] if other is None or raised(other) else ["luatex", "xetex"]
            return again, engine, facts | says
        else:
            doubt = doubt or doubtful(again)
    if doubt:
        facts |= {"open": True, "doubt": doubt}
    return got, "pdftex", facts


def without(loads, needs):
    """The rows of what a run loaded, less those `needs` stood before the package for."""
    names, out, skip = {n.rsplit(".", 1)[0] for n in needs}, [], False
    for row in loads:
        if not row[5]:
            skip = row[1].removesuffix(".sty").removesuffix(".cls") in names
        if not skip:
            out.append(row)
    return out


def set_up(runner, tree, path, record):
    """Gives the further runs of a file what its kept load needs."""
    runner.engines[str(tree.dist / path)] = record.get("only", "pdftex")
    if "needs" in record or "shell" in record:
        runner.setup[str(tree.dist / path)] = {"load.expect": [f.rsplit(".", 1)[0] for f in record["needs"]]} if "needs" in record else {"shell_escape": "full"}


def again(record, version, limit):
    """Whether a run that ended in an error is worth another: another program, or more time to try the other ways."""
    if record.get("only") in ("luatex", "xetex") and not record.get("tried"):
        return True
    return bool("open" in record or record.get("errors")) and (record.get("satex") != version or record.get("tried", 0) < limit)


def unsettled(record):
    """Whether a run's errors say nothing of the package yet: no other way to load it was tried, or the tries said nothing."""
    return "open" in record or "maybe" in record or "denied" in record or bool(record.get("errors")) and (not record.get("tried") or bool(refusal(record)))


def refusal(record):
    """What a package itself says of a load it does not go along with: a program, a font or an option it wants, or a question
    to the user. That is no error a right use gets. "" where TeX or LaTeX raised the error."""
    text = re.sub(r"\s+", " ", record["errors"][0][0]) if record.get("errors") else ""
    own = re.match(r"(?:(?:Critical|Fatal|Emergency) )?(?:Package|Class|Module) (\S+) Error:", text)
    return text.split(" See the ")[0].split(" Type ")[0] if own else "it asks the user for an answer" if "cannot \\read from terminal" in text else ""


def job(runner, tree, package, path, stage, own, limit, most=0):
    """The kept record of one run. A package that ends in an error is run in the other ways [`settle`] knows, each for
    `most` seconds."""
    full = tree.dist / path
    engine = "pdftex" if stage in ("load", "lint") else stage
    names, date = runner.kernel(tree, engine)
    record, began = {"kernel": date}, time.monotonic()
    if stage == "lint":
        got, err, cpu = runner.run(tree, ["lint", "--format", "json", "--stats-json", "-f", str(full), "--set", f"engine={runner.engines.get(str(full), 'pdftex')}", *(x for k, v in runner.setup.get(str(full), {}).items() for x in ("--set", f"{k}={v if isinstance(v, str) else json.dumps(v)}"))], limit)
        if got is not None:
            record |= cost(got, err, cpu)
            record["own"] = sorted({f["file"] for f in got} & {f.rsplit("/", 1)[-1] for f in own})
    else:
        queries = [{"type": q} for q in ("side-effects", "files", "occurrences", "dependencies", "diagnostics")]
        if stage == "load" and tree.year == runner.newest:
            queries += [{"type": q} for q in ("catcodes", "keys", "tagging")]
        got, err, _ = runner.ask(tree, full, queries, engine, limit, more={} if stage == "load" else None)
        if got is not None and raised(got):
            if stage == "load":
                got, engine, facts = settle(runner, tree, path, own, got, queries, max(limit, most))
                names, _ = runner.kernel(tree, engine)
                record |= facts
            elif doubt := doubtful(got):
                record["doubt"] = doubt
        if got is not None:
            record["asserts"] = asserts(full.read_text(errors="replace"))
            record |= reduced(got, own, names, tree.dist, runner.defines(tree))
            if "maybe" in record:  # no error of the package is certain
                record["errors"] = []
            record["loads"] = without(record["loads"], record["needs"]) if "needs" in record else record["loads"]
            if stage == "load":
                old = runner.before(tree, engine, [n for n in record["defs"] if public(n) and n not in record["redefines"]])
                record["redefines"] += sorted(old - set(record["redefines"]))
                record["engine"] = engine
                if package != "latex":
                    confirm(runner, tree, path, own, record)
                left(record, sum(public(n) for n in record["defs"]))
    if got is None:
        record["failed"] = err[:300].replace(str(tree.root), "").replace(str(Path.home()), "~")
    return record | {"s": round(time.monotonic() - began, 3)}


MOST_FETCHED, MOST_SIZE, MOST_FILES, MOST_FILE = 64 << 20, 512 << 20, 20_000, 128 << 20  # the last three as `archive:` in satex.yaml


def extra_list(text):
    """`(url, folder, [(tag, pin)])` of each line of packages-extra.txt."""
    out = []
    for line in text.splitlines():
        url, *rest = line.split("#")[0].split() or [""]
        if not url:
            continue
        pins = [tuple(x.split("=", 1)) for x in rest if re.fullmatch(r"[\w.+-]+=(?:[0-9a-f]{40}|[0-9a-f]{64})", x)]
        folders = [x for x in rest if "=" not in x]
        if not re.fullmatch(r"https://[\w.-]+(?:/[\w.~+-]+)+", url) or len(pins) + len(folders) != len(rest) or not pins or len(folders) > 1 or ".." in "".join(folders):
            raise ValueError(f"not a pinned package: {line}")
        out.append((url, folders[0].strip("/") if folders else "", pins))
    return out


def extra_name(url, folder=""):
    """`owner/repo[/folder]`, the name a package from outside has on its page."""
    return "/".join([*url.split("/")[-2:], *([folder] if folder else [])])


def at_commit(url, pin):
    """(archive, page of a file) addresses of a commit: GitLab's own, else the form GitHub, Codeberg and Gitea share."""
    if "gitlab" in url.split("/")[2]:
        return f"{url}/-/archive/{pin}/{url.rsplit('/', 1)[1]}-{pin}.tar.gz", f"{url}/-/blob/{pin}"
    return f"{url}/archive/{pin}.tar.gz", f"{url}/blob/{pin}" if url.split("/")[2] == "github.com" else f"{url}/src/commit/{pin}"


def fetched(url, pin, at):
    """The archive of one pin, kept in `at`. A commit names its bytes to the host, a SHA-256 is checked here."""
    if not at.exists():
        commit = len(pin) == 40
        data = fetch(at_commit(url, pin)[0] if commit else url, MOST_FETCHED)
        if not commit and hashlib.sha256(data).hexdigest() != pin:
            raise ValueError(f"{url}: not the pinned archive")
        at.parent.mkdir(parents=True, exist_ok=True)
        at.write_bytes(data)
    return at.read_bytes()


def unpacked(data, to):
    """Writes an archive's plain files below `to`: no link, no path that leaves it, within the limits. Nothing of it runs."""
    if data[:2] == b"PK":
        z = zipfile.ZipFile(io.BytesIO(data))
        entries = [(i.filename, i.file_size, lambda i=i: z.open(i)) for i in z.infolist() if not i.is_dir()]
    else:
        t = tarfile.open(fileobj=io.BytesIO(data))
        entries = []
        for m in t:
            if m.isfile():
                entries.append((m.name, m.size, lambda m=m: t.extractfile(m)))
            if len(entries) > MOST_FILES:
                break
    if len(entries) > MOST_FILES or sum(s for _, s, _ in entries) > MOST_SIZE or any(s > MOST_FILE for _, s, _ in entries):
        raise ValueError("the archive is too large")
    shutil.rmtree(to, ignore_errors=True)
    for name, size, content in entries:
        parts = name.split("/")
        if name.startswith("/") or ".." in parts or "\\" in name or ":" in name or "\0" in name:
            raise ValueError(f"the archive holds the path {name!r}")
        path = to.joinpath(*[x for x in parts if x not in ("", ".")])
        path.parent.mkdir(parents=True, exist_ok=True)
        with content() as f:
            path.write_bytes(f.read(size))


CTAN_FIELDS = ("name", "caption", "license", "version", "topics", "ctan", "miktex", "texlive", "repository", "home", "documentation", "descriptions", "also")


def details(args):
    """CTAN's own entry of each package TeX Live has not, one request a second, kept in OUT/ctan.json.gz."""
    out = args.out.resolve()
    kept = out / "ctan.json.gz"
    have = json.loads(gzip.decompress(kept.read_bytes())) if kept.exists() else {}
    todo = [k for k in ctan_only(args) if k not in have]

    def save():
        part = kept.with_suffix(".part")
        part.write_bytes(gzip.compress(json.dumps(have, ensure_ascii=False, sort_keys=True).encode(), 9, mtime=0))
        part.replace(kept)

    wrong = 0
    for i, key in enumerate(todo):
        try:
            d = json.loads(fetch(f"https://ctan.org/json/2.0/pkg/{urllib.parse.quote(key)}", 1 << 20))
            have[key] = {k: d[k] for k in CTAN_FIELDS if d.get(k)}
            wrong = 0
        except (OSError, ValueError) as e:
            print(f"{key}: {e}", file=sys.stderr, flush=True)
            wrong += 1
            if wrong > 20:
                break
        if i % 100 == 99:
            save()
            print(i + 1, "of", len(todo), flush=True)
        time.sleep(1)
    save()
    print(len(have), "entries kept", flush=True)
    dates(args, out / "versions.json")


def dates(args, kept):
    """The date of the last version of each CTAN package TeX Live has, `{key: date or ""}`, one request a second."""
    have = json.loads(kept.read_text()) if kept.exists() else {}
    wrong = 0
    for i, key in enumerate(k for k in keys_where(args, tlpdb_site.IN_TL) if k not in have):
        try:
            have[key] = day(((json.loads(fetch(f"https://ctan.org/json/2.0/pkg/{urllib.parse.quote(key)}", 1 << 20)).get("version") or {}).get("date")) or "")
            wrong = 0
        except (OSError, ValueError, AttributeError) as e:
            print(f"{key}: {e}", file=sys.stderr, flush=True)
            wrong += 1
        if i % 100 == 99 or wrong > 20:
            kept.write_text(json.dumps(have, sort_keys=True))
        if wrong > 20:
            break
        time.sleep(1)
    kept.write_text(json.dumps(have, sort_keys=True))


def ctan_only(args):
    return keys_where(args, tlpdb_site.ONLY)


def keys_where(args, place):
    """The keys of the CTAN list whose package is at `place`."""
    releases = {y: tlpdb_site.read(p) for y, p in tlpdb_site.releases_in(args.lists).items()}
    keys = [c["key"] for c in json.loads(args.ctan.read_bytes())]
    return sorted(k for k, (where, _) in tlpdb_site.place(keys, releases).items() if where == place)


def fetch(url, most):
    """The bytes behind an https address, `most` at most."""
    with urllib.request.urlopen(urllib.request.Request(url, headers={"User-Agent": "tex-database"}), timeout=60) as r:
        if not r.url.startswith("https://"):
            raise ValueError(f"{url} leads to {r.url}")
        data = r.read(most + 1)
    if len(data) > most:
        raise ValueError(f"{url}: more than {most >> 20} MiB")
    return data


TEX = (".sty", ".cls", ".tex", ".def", ".cfg", ".code", ".ltx", ".dtx", ".ins", ".clo", ".fd")
MOST_STYLES = 12  # of one package from outside TeX Live


def outside(runner, tree, root, kept, label, newest, limit, release, depth=NAMED):
    """Runs the styles and classes of the package unpacked at `root`, those its `.ins` writes included, and keeps their
    records in `kept`. Yields (style, stage) of each run made."""
    # `realpath`: satex names files by it, and no file outside `root` is the package's
    root = root.resolve()
    tex = sorted(p for p in root.rglob("*") if p.is_file() and p.suffix.lower() in TEX and not p.is_symlink())
    dirs = sorted({str(p.parent) for p in tex})
    own = {str(p.relative_to(root)) for p in tex}
    batches = [str(p) for p in tex if p.suffix == ".ins"]
    styles = {str(p.relative_to(root)): p for p in tex if p.suffix in (".sty", ".cls")}
    there = {p.name for p in styles.values()}
    made = {n for b in batches for n in re.findall(r"\\file\s*\{([\w.-]+\.(?:sty|cls))\}", Path(b).read_text(errors="replace"))} - there
    names, date = runner.kernel(tree, "pdftex")
    for path in [*sorted(styles, key=lambda f: (f.count("/"), f)), *sorted(made)][:MOST_STYLES]:
        for stage in ("load", "lint") if newest and depth else ("load",):
            at = kept / f"{path.replace('/', '~')}.{label}.{stage}.json.gz"
            old = read_kept(at) if at.exists() else None
            if old and old["satex"] == runner.version and old["key"] == FORMAT and (reached(old) >= depth if stage == "load" else "stopped after" not in old.get("failed", "")):
                continue
            calm()
            began, record = time.monotonic(), {"kernel": date, "at": [path, release, stage]}
            file = styles.get(path)
            if not file:  # what docstrip writes is read by its name: satex runs the batch file, on no disk
                file = runner.cache / f"load-{threading.get_ident()}.tex"
                name, ending = path.rsplit(".", 1)
                file.write_text((f"\\documentclass{{{name}}}\n" if ending == "cls" else f"\\documentclass{{article}}\n\\usepackage{{{name}}}\n") + "\\begin{document}\nx\n\\end{document}\n")
                record["own"] = sorted(Path(f).name for f in own if f.endswith(".dtx"))
            if stage == "lint":
                got, err, cpu = runner.run(tree, ["lint", "--format", "json", "--stats-json", "-f", str(file), "--set", f"search_paths={json.dumps(dirs)}", "--set", f"load.unpack={json.dumps(batches)}"], limit)
                record |= cost(got, err, cpu) if got is not None else {}
            else:
                queries = ("definitions", "side-effects", "files", "occurrences", "dependencies", "catcodes", "keys", "tagging")
                got, err, _ = runner.ask(tree, file, [{"type": q} for q in queries], limit=limit if depth else QUICK, dirs=dirs, batches=batches)
                record["depth"] = depth
                if got is not None:
                    record["asserts"] = asserts(file.read_text(errors="replace"))
                    record |= reduced(got, own, names, root, {})
                    old = runner.before(tree, "pdftex", [n for n in record["defs"] if public(n) and n not in record["redefines"]])
                    record["redefines"] += sorted(old - set(record["redefines"]))
                    left(record, sum(public(n) for n in record["defs"]))
                    if depth:
                        explain(runner, tree, file, own, record, FEW[1], root, dirs, batches, most=FEW[0])
            if got is None:
                record["failed"] = err[:300].replace(str(root), "").replace(str(Path.home()), "~")
            keep(at, record | {"s": round(time.monotonic() - began, 3), "key": FORMAT, "satex": runner.version})
            runner.tidy()
            yield path, stage


def keep(at, record):
    at.parent.mkdir(parents=True, exist_ok=True)
    part = at.with_suffix(".part")
    part.write_bytes(gzip.compress(json.dumps(record, ensure_ascii=False).encode(), 6, mtime=0))
    part.replace(at)


def ctan(args):
    """Runs the packages only CTAN has, from CTAN's archive of each, by what [`details`] kept. satex unpacks an archive
    with its own checks. The archive and its files go when the package is done, the records stay in OUT/ctan."""
    out = args.out.resolve()
    tree = max((Tree(int(y), r) for y, r in (t.split("=", 1) for t in args.tree)), key=lambda t: t.year)
    lock = open(out / "ctan.lock", "w")
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except OSError:
        sys.exit("another run writes there")
    lock.write(f"{os.getpid()}\n")
    lock.flush()
    runner = Runner(args.satex, out / "ctan", out / "cache")
    runner.gentle = args.depth == BASE  # TeX Live's packages get the greater part of the two places
    runner.out.mkdir(parents=True, exist_ok=True)
    signal.signal(signal.SIGTERM, runner.stop)
    entries = json.loads(gzip.decompress((out / "ctan.json.gz").read_bytes()))
    path_of = lambda e: (e.get("ctan") or {}).get("path", "")
    for key, e in sorted(entries.items(), key=lambda x: (not path_of(x[1]).startswith("/macros/"), "209" in path_of(x[1]), x[0])):
        path, done = path_of(e), runner.out / key / "done.json.gz"
        if not re.fullmatch(r"/[\w./+@~-]+", path) or ".." in path:
            continue
        mark = {"satex": runner.version, "format": FORMAT, "version": (e.get("version") or {}).get("date") or ""}
        if (old := read_kept(done) if done.exists() else None) and {k: old.get(k) for k in mark} == mark and old.get("depth", NAMED) >= args.depth:
            continue
        calm()
        if shutil.disk_usage(out).free < FREE:
            sys.exit("the disk is nearly full")
        single = Path(path).suffix in (".sty", ".cls")
        note, runs, at, unpacked_at = "", 0, runner.cache / f"ctan-{os.getpid()}.archive", None
        try:
            if Path(path).suffix and not single:
                raise ValueError("one file, no package")
            data = fetch("https://mirrors.ctan.org" + urllib.parse.quote(path) + ("" if single else ".zip"), MOST_FETCHED)
            if single:
                unpacked_at = runner.cache / f"ctan-{os.getpid()}"
                shutil.rmtree(unpacked_at, ignore_errors=True)
                unpacked_at.mkdir()
                (unpacked_at / Path(path).name).write_bytes(data)
            else:
                names = zipfile.ZipFile(io.BytesIO(data)).namelist()
                if not any(n.lower().endswith((".sty", ".cls", ".ins")) for n in names):
                    raise ValueError("no style and no class")
                at.write_bytes(data)
                unpacked_at = runner.cache / "archives" / hashlib.sha256(data).hexdigest()[:32]
                runner.run(tree, ["query", "files", "--format", "json", "-f", str(at)], args.timeout)  # for its unpacking
                if not unpacked_at.is_dir():
                    raise ValueError("satex does not unpack it")
            runs = sum(1 for _ in outside(runner, tree, unpacked_at, runner.out / key, tree.year, True, args.timeout, str(tree.year), args.depth))
        except (OSError, ValueError, zipfile.BadZipFile) as why:
            note = str(why)[:200]
        finally:
            at.unlink(missing_ok=True)
            if unpacked_at:
                shutil.rmtree(unpacked_at, ignore_errors=True)
        if "HTTP Error 5" in note or "timed out" in note or "urlopen" in note:
            print(f"{key}: {note}, tried again next time", flush=True)
            continue
        keep(done, mark | {"note": note, "depth": args.depth if any((runner.out / key).glob("*.load.json.gz")) else NAMED})
        print(f"{datetime.datetime.now():%H:%M:%S} {key} {runs} runs {note}", flush=True)
        time.sleep(1)


def extra(args):
    """The runs of the packages of `--list`, each tag of one as a release of it, against the newest tree."""
    out = args.out.resolve()
    tree = max((Tree(int(y), r) for y, r in (t.split("=", 1) for t in args.tree)), key=lambda t: t.year)
    runner = Runner(args.satex, out / "extra", out / "cache")
    signal.signal(signal.SIGTERM, runner.stop)
    runner.out.mkdir(parents=True, exist_ok=True)
    known = []
    for url, folder, pins in extra_list(args.list.read_text()):
        name = extra_name(url, folder)
        at = out / "extra" / name.replace("/", "~")
        entry = {"name": name, "url": url, "releases": [], "size": 0}
        for tag, pin in pins:
            to = at / pin[:12]
            try:
                data = fetched(url, pin, at / f"{pin}.archive")
                if not to.is_dir():
                    unpacked(data, to)
            except (OSError, ValueError, tarfile.TarError, zipfile.BadZipFile) as e:
                print(f"{name} {tag}: {e}", file=sys.stderr)
                continue
            entry["releases"].append({"tag": tag, "commit" if len(pin) == 40 else "sha256": pin})
            entry["size"] = len(data)
            calm()
            top = [p for p in to.iterdir()]
            root = (top[0] if len(top) == 1 and top[0].is_dir() else to) / folder
            if len(pin) == 40 and (readme := sorted((p.name for p in root.iterdir() if re.fullmatch(r"(?i)readme(\.(md|txt))?", p.name)), key=len)):
                entry["readme"] = "/".join([at_commit(url, pin)[1], *([folder] if folder else []), readme[0]])
            for path, stage in outside(runner, tree, root, at / "raw", pin[:12], (tag, pin) == pins[-1], args.timeout, tag, args.depth):
                print(f"{name} {tag} {stage} {path}", flush=True)
        if entry["releases"]:
            known.append(entry)
    (out / "extra/list.json").write_text(json.dumps(known))


def pins(args):
    """The line of a repository on any git host for packages-extra.txt, with its last release tags (`--tags`)."""
    url = args.url.rstrip("/").removesuffix(".git")
    if not url.startswith("https://"):
        sys.exit("only https")
    out = subprocess.run(["git", "ls-remote", "--tags", "--sort=v:refname", "--", url], capture_output=True, text=True, timeout=60, check=True, env=os.environ | {"GIT_TERMINAL_PROMPT": "0"}).stdout
    print(url, *(f"{t}={c}" for t, c in tagged(out)[-args.tags:]))


def tagged(listing):
    """`[(tag, commit)]` of `git ls-remote --tags`, oldest first: an annotated tag's commit is on its `^{}` line."""
    tags = {}
    for line in listing.splitlines():
        commit, _, ref = line.partition("\t")
        tags[ref.removeprefix("refs/tags/").removesuffix("^{}")] = commit
    return [(t, c) for t, c in tags.items() if re.fullmatch(r"[\w.+-]+", t)]


def definers(rows, texts):
    """{name: files that define it} of the `exports` rows. `=name` is another file that defines it, `+name` one that may
    provide it, which is no definition, and a bare name the package to load for it, which may only load the definer: then
    its own text does not write the name."""
    out = collections.defaultdict(set)
    for r in rows:
        name, file = r["name"].removeprefix("="), r["file"]
        if not public("\\" + name) or name[:1] == "+" and len(name) > 1:
            continue
        if name != r["name"] or re.search(r"\\" + re.escape(name) + r"(?![A-Za-z])", texts.get(file, "")):
            out[name].add(file)
    return out


# TeX's and LaTeX's own definitions at the start of a line, which are never inside another's body in practice
WRITTEN = re.compile(r"^(?:\\(?:long|protected|global|outer)\s*)*\\(?:[gex]?def|(?:re)?newcommand|providecommand|DeclareRobustCommand|(?:New|Renew|Provide|Declare)(?:Expandable)?DocumentCommand|newrobustcmd)\s*\*?\s*\{?\s*\\([^\W\d_]+|[^\w\s@:])(?![\w@])", re.M)


def written(texts):
    """{name: files whose lines begin with a definition of it}. The index leaves out some that it takes for inner ones."""
    out = collections.defaultdict(set)
    for f, text in texts.items():
        for name in WRITTEN.findall(text):
            out[name].add(f)
    return out


def load_counts(runner, tree):
    """{file: how many TeX Live files load it}, from satex's index of the installation, and {name: files defining it}."""
    kept = runner.out / f"exports-{tree.year}.json.gz"
    if not kept.exists():
        # the index knows as definers what the document asked with defines by: a document with the common ones
        doc = runner.cache / "index.tex"
        doc.write_text("\\documentclass{article}\n\\usepackage{etoolbox,xparse}\n\\begin{document}\nx\n\\end{document}\n")
        got, err, _ = runner.ask(tree, doc, [{"type": "exports"}], limit=900)
        if not got:
            sys.exit(f"no index of TeX Live {tree.year}: {err}")
        if not any(r["name"] == "DeclareGraphicsExtensions" and r["file"] == "graphics.sty" for r in got["exports"]):
            sys.exit("the index lacks what \\newcommand defines")
        loads = {r["file"]: r["loads"] for r in got["exports"]}
        texts = {f: p.read_text(errors="replace") for p in (tree.dist / "tex").rglob("*") if (f := p.name) in loads and p.suffix in (".sty", ".cls", ".tex")}
        defines = definers(got["exports"], texts)
        for n, files in written(texts).items():
            defines[n] |= files
        kept.write_bytes(gzip.compress(json.dumps({"loads": loads, "defines": {n: sorted(f) for n, f in sorted(defines.items())}}).encode(), 6, mtime=0))
    return json.loads(gzip.decompress(kept.read_bytes()))


RULES = 2  # of [`conditions`]: a kept file of older ones is made anew


def keep_sources(out, trees, lists):
    """What the sources say without a run: `loads` {package: {its style or class: files it names in a loading command}} of the
    newest release (a load behind a condition counts, one a macro makes does not), and `made` {package: year of the newest
    date its files give themselves}, from the newest release that has it, and `when` {package: {such a file no plain load names: [`conditions`]}}."""
    newest = max(trees)
    kept = out / f"sources-{newest}.json"
    if kept.exists() and f'"rules": {RULES}' in kept.read_text() and kept.stat().st_mtime > max((t.root / "tlpkg/texlive.tlpdb").stat().st_mtime for t in trees.values()):
        return
    loads, made, when = {}, {}, {}
    for year in sorted(trees, reverse=True):
        tree = trees[year]
        for name, p in lists[year].items():
            if name in made:
                continue
            files = [f.removeprefix("texmf-dist/") for f in p["run"] if f.startswith("texmf-dist/tex/") and f.endswith((".sty", ".cls", ".tex", ".def", ".code.tex"))]
            texts = {f: (tree.dist / f).read_text(errors="replace") for f in files if (tree.dist / f).is_file()}
            made[name] = max((made_in(t, year, texts.values()) for t in texts.values()), default=0)
            if year == newest:
                hows = [conditions(texts[f]) for f in own_files(p) if f in texts]
                every = {f: [h[f] for h in hows if f in h] for h in hows for f in h}
                when[name] = {f: ", ".join(dict.fromkeys(of)) for f, of in sorted(every.items()) if None not in of}
                loads[name] = {Path(f).name: sorted(loaded_by(texts[f])) for f in own_files(p) if f in texts}
    kept.write_text(json.dumps({"rules": RULES, "loads": {n: of for n, of in sorted(loads.items()) if any(of.values())}, "when": {n: of for n, of in when.items() if of}, "made": made}, sort_keys=True))


def without_comments(text):
    return re.sub(r"(?<!\\)%.*", "", text)


def made_in(text, latest, others=()):
    """The newest year of the dates `\\ProvidesPackage` and its kin give, one held by a macro looked up in all of the
    package's texts, `others` (pgf's is in a file of its own, and an old one where that lacks); 0 without."""
    code, years = without_comments(text), []
    for given in re.findall(r"\\Provides(?:Expl)?(?:Package|Class|File)\s*\{[^{}]*\}\s*([\[{][^\]}]*)", code):
        for macro in re.findall(r"\\([A-Za-z@]+)", given):
            defines = re.compile(r"\\(?:[gex]?def|(?:re)?newcommand\*?|providecommand\*?)\s*\{?\\" + macro + r"\}?\s*\{([^{}]*)\}")
            given += " " + " ".join(d for t in (text, *others) if "\\" + macro in t for d in defines.findall(without_comments(t)))
        years += [int(y) for y in re.findall(r"\b(\d{4})[/-]\d\d?[/-]\d\d?\b", given)]
    return max((y for y in years if 1983 <= y <= latest), default=0)


def loaders(loads, counts):
    """{style or class: packages that load it with a file documents load}. Those are the package's main file, the ones loaded a
    tenth as often by others, and the package's own files these load: not a class only its own manual uses."""
    out = collections.defaultdict(set)
    for package, of in loads.items():
        main = main_file(package, sorted(of), counts)
        most = counts.get(main, 0)
        todo = [f for f in of if f == main or counts.get(f, 0) * 10 >= most]
        seen = set(todo)
        for f in todo:
            for file in of[f]:
                out[file].add(package)
                if file in of and file not in seen:
                    seen.add(file)
                    todo.append(file)
    return {f: sorted(n) for f, n in sorted(out.items())}


def loaded_by(text):
    """The styles and classes `\\RequirePackage`, `\\usepackage` and `\\LoadClass` name in `text`."""
    code = "\n".join(re.sub(r"(?<!\\)%.*", "", line) for line in text.splitlines())
    out = set()
    for command, names in re.findall(r"\\(RequirePackage|usepackage|LoadClass)(?:WithOptions)?\s*(?:\[[^\]]*\]\s*)?\{([^{}#\\]*)\}", code):
        out |= {n.strip() + (".cls" if command == "LoadClass" else ".sty") for n in names.split(",") if n.strip()}
    return out


OPTION = re.compile(r"(?:\\(?:DeclareOptionX?|DeclareVoidOption|DeclareBoolOption|DeclareStringOption)\*?(?:<[^<>]*>)?\s*(?:\[[^\]]*\]\s*)?\{\s*([^{}\\#]+?)\s*\}|\\define@(?:bool)?key\s*(?:\[[^\]]*\]\s*)?\{[^{}]*\}\s*(?:\[[^\]]*\]\s*)?\{\s*([^{}\\#]+?)\s*\}|(?<![\w-])([A-Za-z][\w-]*)\s*(?:/\.code|\.code(?::n)?|\.store|\.if)\s*=)\s*(?:\[[^\]]*\]\s*)?$")
PART = re.compile(r"\\(RequirePackage|usepackage|LoadClass)(?:WithOptions)?\s*(?:\[[^\]]*\]\s*)?\{([^{}#\\]*)\}|\\([A-Za-z@]+)|\\.|([{}])", re.S)


# commands whose braced arguments are a test and then what happens: how many arguments the test takes
TESTS = {"IfFileExists": 1, "InputIfFileExists": 1, "@ifundefined": 1, "@ifpackageloaded": 1, "@ifclassloaded": 1, "IfPackageLoadedTF": 1, "IfClassLoadedTF": 1,
         "@ifpackagelater": 2, "@ifclasslater": 2, "@ifpackagewith": 2, "@ifclasswith": 2, "IfPackageLoadedWithOptionsTF": 2, "IfClassLoadedWithOptionsTF": 2, "ifthenelse": 1, "ifbool": 1, "iftoggle": 1,
         "ifcsdef": 1, "ifcsundef": 1, "ifstrequal": 2, "ifstrempty": 1, "ifblank": 1, "ltx@ifpackageloaded": 1, "ltx@ifclassloaded": 1, "ltx@ifundefined": 1, "ltx@IfUndefined": 1, "NewTblrLibrary": 1}
# etoolbox's tests that look like an `\\if … \\fi` and are none
BRACED = re.compile(r"if(?:un)?def$|if(?:def|cs)(?:macro|param|prefix|protected|ltxprotect|empty|void|string|strequal|equal|counter|length|dimen|num)|ifnum(?:comp|equal|greater|less|odd)|ifdim(?:comp|equal|greater|less)|ifboolexp[re]|ifinlist|ifrmnum")
OWNER = re.compile(r"\\([A-Za-z@]+)\*?\s*$")


DEFINED = re.compile(r"(?:\\[gex]?def\s*|\\(?:(?:re)?new|provide)command\*?\s*\{?\s*|\\(?:New|Provide|Renew|Declare)DocumentCommand\s*\{?\s*)(\\[A-Za-z]+)\s*\}?(?:\s*(?:\[[^\]]*\]|\{[^{}]*\}|#\d))*\s*$")


def test_text(code, start, word):
    """The text of the test an `\\if…` at `start` makes, as the source has it, and where to read on (-1: at once)."""
    one = r"\s*(?:\\csname.*?\\endcsname|\\[A-Za-z@]+|\\?.)"
    m = re.compile(r"\\ifx" + one * 2 if word == "ifx" else r"\\if(?:defined|cat)?(?![A-Za-z@])" + one * 2 if word in ("if", "ifcat") else r"\\ifdefined" + one if word == "ifdefined"
                   else r"\\ifcsname.*?\\endcsname" if word == "ifcsname" else r"\\if(?:num|dim|odd|case)[^\n]{1,40}?(?=\s|[{}]|\\(?:relax|else|or|Require|use|Load|Pass)|$)" if word in ("ifnum", "ifdim", "ifodd", "ifcase") else r"\\[A-Za-z@]+", re.S).match(code, start)
    # what these compare is not carried out: `\\ifx\\ifa\\relax` opens one test
    return (" ".join(m[0].split()), m.end() if word in ("if", "ifx", "ifcat", "ifdefined", "ifcsname") else -1) if m else ("\\" + word, -1)


def conditions(text):
    """{style or class `text` names in a loading command: None where a plain load reads it, else what decides}: the option
    whose declaration loads it or alone sets the switch it stands behind, else the test, `\\ifpdf`, with ` \\else` for its
    other branch, else the user's command whose body loads it. Several are joined by ", ". The body of a command the file
    runs itself, or of an internal one, is plain: nothing here says when it runs."""
    code, flags, default, found = without_comments(text), {}, set(), collections.defaultdict(set)
    # what is open: (`{`, its condition or None, the test command it is an argument of, which one, the test so far, where)
    # or (`if`, its text, its switch, whether in the other branch)
    stack, waiting, skip = [], [], -1
    used = collections.Counter(re.findall(r"\\[A-Za-z@]+", code)) if loaded_by(text) else None
    if used is None:
        return {}
    before = None  # the argument that ended last: (depth, where, command, how many, the test so far)
    for m in PART.finditer(code):
        command, names, word, brace = m.groups()
        option = next((o[1][0] for o in reversed(stack) if o[0] == "{" and o[1] and o[1][2]), None)
        if command:
            chain = [o[1] if o[0] == "{" else (o[1], o[3], o[2]) for o in stack if o[1]]
            waiting += [(n.strip() + (".cls" if command == "LoadClass" else ".sty"), chain) for n in names.split(",") if n.strip()]
        elif brace == "{":
            lead = code[max(0, m.start() - 200):m.start()]
            if before and before[0] == len(stack) and not code[before[1]:m.start()].strip():
                _, _, owner, nth, test = before
            else:
                o = OWNER.search(lead)
                owner, nth, test = (o[1], 0, "\\" + o[1]) if o and o[1] in TESTS else (None, 0, "")
            how = None
            if o := OPTION.search(lead):
                how = (o[1] or o[2] or o[3], False, True)
            elif owner and nth >= TESTS[owner]:
                how = (test, nth > TESTS[owner], None)
            elif (o := DEFINED.search(lead)) and used[o[1]] == 1:
                how = (o[1], False, None)
            stack.append(("{", how, owner, nth, test, m.end()))
        elif brace:
            while stack and stack[-1][0] == "if":
                stack.pop()
            before = None
            if stack:
                _, _, owner, nth, test, at = stack.pop()
                if owner and nth <= TESTS[owner]:
                    test += "{" + " ".join(code[at:m.start()].split())[:40] + "}" if nth < TESTS[owner] else ""
                    before = (len(stack), m.end(), owner, nth + 1, test)
        elif not word or m.start() < skip:
            continue
        elif word in ("def", "gdef", "edef", "xdef"):
            skip = code.find("{", m.end())  # the name it defines and its parameters
        elif word.endswith("newif") or word in ("let", "noexpand", "string"):
            n = re.compile(r"\s*\\[A-Za-z@]+" + (r"\s*=?\s*(?:\\[A-Za-z@]+)?" if word == "let" else "")).match(code, m.end())
            skip = n.end() if n else -1
        elif word in ("fi", "else"):
            if stack and stack[-1][0] == "if":
                o = stack.pop()
                if word == "else":
                    stack.append((*o[:3], True))
        elif word.startswith("if") and word not in TESTS and not BRACED.match(word) and not re.match(r"\s*\{", code[m.end():m.end() + 9]):
            said, skip = test_text(code, m.start(), word)
            stack.append(("if", said, word[2:], False))
        elif word.endswith("true"):
            if option:
                flags.setdefault(word[:-4], set()).add(option)
            elif not stack:
                default.add(word[:-4])
    for name, chain in waiting:
        # `load it unless it is there` is a plain load, and that LaTeX has \RequirePackage is no condition
        found[name].add(tuple(c for c in chain if "RequirePackage" not in c[0] and not (c[1] and re.fullmatch(r"\\(?:ltx)?@?if(?:package|class)loaded(?:TF)?\{" + re.escape(name[:-4]) + r"\}", c[0], re.I))))
    sets = {switch: ", ".join(sorted(options)) for switch, options in flags.items() if switch not in default}
    return {name: decided(ways, sets) for name, ways in found.items()}


def decided(ways, sets):
    """What decides over a load that happens in each of `ways` ((test, is it the other branch, its switch), …): None if
    nothing does. `sets` has the options that alone set a switch."""
    ways = set(ways)
    while both := next((w for w in ways if w and (*w[:-1], (w[-1][0], not w[-1][1], w[-1][2])) in ways), None):
        # in both branches of a test: the test does not matter
        ways -= {both, (*both[:-1], (both[-1][0], not both[-1][1], both[-1][2]))}
        ways.add(both[:-1])
    if () in ways:
        return None
    # an option says more than the test around or in it
    ways = {tuple((sets.get(switch, test) if not other else test, other) for test, other, switch in w) for w in ways}
    names = {next((t for t, _ in reversed(w) if not t.startswith("\\")), w[-1][0] + (" \\else" if w[-1][1] else "")) for w in ways}
    return ", ".join(sorted(names, key=lambda n: (n.startswith("\\"), n))[:4])


def users(sources):
    """{style or class: (packages that load it, classes that load it)}, from what the sources name ([`keep_sources`])."""
    packages, classes = collections.defaultdict(set), collections.Counter()
    for package, of in sources.items():
        for file, names in of.items():
            for name in set(names) - set(of):
                packages[name].add(package)
                classes[name] += file.endswith(".cls")
    return {f: (len(p), classes[f]) for f, p in packages.items()}


SOON = 0  # the block after which the most used packages get their second runs
AHEAD = 1  # blocks the first loads of the newest release are ahead of all else


def tasks(trees, lists, loads, by=None, second=BLOCK, named=True):
    """(turn, year, package, path, stage, own files, depth), soonest first. First what each package's main file defines,
    whether it loads and its lint, those most other packages load first, [`BLOCK`] by block, the newest release's loads
    [`AHEAD`] blocks early and the oldest one's last. After block [`SOON`], package by package, the documented commands explained and the
    other engines, for the first `second` packages, for the rest after all first runs. Then their further files, then all
    commands. Without `named` the commands wait for another call."""
    newest = max(trees)
    out = []
    use = lambda path: -loads.get(path.rsplit("/", 1)[-1], 0)
    main = {n: main_file(n, own_files(p), loads) for year in sorted(trees) for n, p in lists[year].items()}
    rank = lambda f: tuple(-k for k in (by or {}).get(f.rsplit("/", 1)[-1], (0, 0)))
    place = {n: i for i, (_, _, n) in enumerate(sorted((rank(f), use(f), n) for n, f in main.items() if f))}
    for year in trees:
        back = newest - year
        for n, p in lists[year].items():
            own = own_tex(p)
            for f in own_files(p):
                add = lambda sweep, stage, depth, *turn: out.append(((sweep, *turn), year, n, f, stage, own, depth))
                if f == main[n]:
                    block = place[n] // BLOCK
                    # the first number is the sweep, the second the block, the third the round in it
                    again = (0, SOON, 1) if place[n] < second else (1, 0, 0)
                    add(0, "load", BASE, block if back else max(0, block - AHEAD), 2 if back and year == min(trees) else 0, back, place[n], "", 0)
                    if named:
                        add(*again[:1], "load", NAMED, *again[1:], place[n], "", 0, back)
                        add(3, "load", FULL, 0, 0, place[n], "", 0, back)
                elif named:
                    add(2, "load", NAMED, 0, 0, place.get(n, len(place)), f, 0, back)
                if year == newest:
                    where, first = place.get(n, len(place)), f == main[n]
                    if first:  # with the first run of its package
                        add(0, "lint", FULL, where // BLOCK, 0, 0, where, "", 1)
                    for i, stage in enumerate(STAGES[1:], 1):
                        if stage != "lint" or not first:
                            turn = again if first else (2, 0, 0)
                            add(turn[0], stage, FULL, *turn[1:], where, "" if first else f, i, back)
    return sorted(out, key=lambda t: t[0])


def kept_at(out, year, package, path, stage):
    return out / "raw" / package / f"{path.replace('/', '~')}.{year}.{stage}.json.gz"


# answers another satex may give: a text up to a group, a star, an optional argument, a call whose end it did not see
UNSURE = re.compile(r"[lso]|…|^$")


def forget(record, version):
    """Drops what another satex than `version` said of the commands it may read wrongly, for [`deeper`] to ask again:
    what the package defines and loads stays."""
    if record.get("depth", FULL) == BASE or record.get("satex") == version or "defs" not in record:
        return
    for n, d in record["defs"].items():
        if "tag" in d and public(n) and UNSURE.search(d.get("signature") or ("" if d.get("takes", {}).get("unseen") else "-")):
            record["defs"][n] = {k: d[k] for k in ("f", "l") if k in d}
    left(record, sum(public(n) and "tag" not in d for n, d in record["defs"].items()))


def reached(record):
    """How far a kept load went, or can go: one that fails goes no further, but for a longer time."""
    if "failed" in record and "stopped after" not in record["failed"] or record.get("depth") == NAMED and "unexplained" not in record:
        return FULL
    return record.get("depth", FULL)


def read_kept(path):
    try:
        return json.loads(gzip.decompress(path.read_bytes()))
    except (OSError, EOFError, ValueError):
        return None


def collect(args):
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    lock = open(out / "collect.lock", "w")
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except OSError:
        sys.exit("another collection writes there")
    lock.write(f"{os.getpid()}\n")
    lock.flush()
    trees = {int(y): Tree(int(y), r) for y, r in (t.split("=", 1) for t in args.tree)}
    lists = {y: tlpdb_site.read(p) for y, p in tlpdb_site.releases_in(args.lists).items() if y in trees}
    runner = Runner(args.satex, out)
    runner.newest = max(trees)
    signal.signal(signal.SIGTERM, runner.stop)
    keep_sources(out, trees, lists)
    (out / "trees.json").write_text(json.dumps({str(y): str(t.root) for y, t in trees.items()}))
    model = re.search(r"model name\s*: (.*)", Path("/proc/cpuinfo").read_text()) if Path("/proc/cpuinfo").exists() else None
    if model:
        (out / "machine.json").write_text(json.dumps(re.sub(r"\s*(\(R\)|\(TM\)|@.*|\d+-Core Processor.*|with .*)", "", model[1]).strip() + ", one core"))
    todo = tasks(trees, lists, load_counts(runner, trees[runner.newest])["loads"],
                 users(json.loads((out / f"sources-{runner.newest}.json").read_text())["loads"]), args.second, not args.no_commands)
    end, made, digests, claim = time.monotonic() + args.seconds, [0], {}, threading.Lock()

    def due():
        """What there is to do, first the missing runs, then those another satex made or a busy machine made too slow."""
        told = False
        # what the pages say of their commands is confirmed before anything new, first where a package seems to change
        # one, the most used first. The older releases are confirmed in the second round
        unsure = []
        for turn, year, package, path, stage, files, depth in todo:
            if stage == "load" and depth == BASE and package != "latex" and (at := kept_at(out, year, package, path, stage)).exists() and "defs" in (old := read_kept(at)) and old.get("checked") != CHECKED and not again(old, runner.version, args.timeout):
                newest = kept_at(out, runner.newest, package, path, stage)
                # an older release only where the newest says nothing of the names that pass by, to compare the two
                if year != runner.newest and not (newest.exists() and "checked" in (new := read_kept(newest)) and "passing" not in new):
                    continue
                unsure.append((not any(map(public, old["redefines"])), len(unsure), (trees[year], package, path, stage, files, at, depth, args.timeout, old["key"])))
        yield from (one for *_, one in sorted(unsure, key=lambda u: u[:2]))
        for stale in (False, True):
            for turn, year, package, path, stage, files, depth in todo:
                if turn[0] and not told:
                    told = print("every package had its first run", flush=True) is None
                # the first block has all the time: hyperref builds the caches the others use
                limit = QUICK if depth == BASE and turn[1] > (AHEAD if year != runner.newest else 0) else args.timeout
                tree, at = trees[year], kept_at(out, year, package, path, stage)
                if not (tree.dist / path).is_file():
                    continue
                if (year, package) not in digests:
                    h = hashlib.sha256(str(FORMAT).encode())
                    for f in sorted(files):
                        if (tree.dist / f).is_file():
                            h.update(f.encode() + (tree.dist / f).read_bytes())
                    digests[year, package] = h.hexdigest()[:16]
                key = digests[year, package]
                old = read_kept(at) if at.exists() else None
                if not old or old["key"] != key or "stopped after" in old.get("failed", "") and old.get("limit", QUICK) < limit or stage == "load" and (reached(old) < depth or again(old, runner.version, args.timeout) or depth == NAMED and old.get("depth", FULL) > BASE and "defs" in old and old["satex"] != runner.version) or stale and (old["satex"] != runner.version and (stage != "load" or old.get("depth", FULL) > BASE) or "stopped after" in old.get("failed", "")):
                    yield tree, package, path, stage, files, at, depth, limit, key

    work, waiting, busy = due(), [], []

    def next_one():
        """The next run whose package files no run at work has, whose answers it takes over ([`reuse`])."""
        for one in [*waiting, *itertools.islice(work, max(0, 8 - len(waiting)))]:
            if one not in waiting:
                waiting.append(one)
        one = next((o for o in waiting if o[-1] not in busy), waiting[0] if waiting else None)
        if one:
            waiting.remove(one)
            busy.append(one[-1])
        return one

    def worker():
        while True:
            room(out, end)
            with claim:
                one = None if made[0] >= args.limit or time.monotonic() > end else next_one()
                if one is None:
                    return
                made[0] += 1
            tree, package, path, stage, files, at, depth, limit, key = one
            calm()
            try:
                began, spent, of = time.monotonic(), runner.spent[threading.get_ident()], lambda y: kept_at(out, y, package, path, stage)
                record, fresh = read_kept(at) if stage == "load" and at.exists() else None, False
                if not record or record["key"] != key or "defs" not in record or stage == "load" and again(record, runner.version, args.timeout):
                    if stage != "load" and (at_load := of(tree.year).with_name(of(tree.year).name.replace(f".{stage}.", ".load."))).exists():
                        set_up(runner, tree, path, read_kept(at_load))
                    fresh = True
                    record = job(runner, tree, package, path, stage, files, limit, args.timeout) | {"key": key, "satex": runner.version, "limit": limit}
                set_up(runner, tree, path, record)
                if stage == "load" and package != "latex" and "defs" in record and record.get("checked") != CHECKED:
                    confirm(runner, tree, path, files, record)
                if stage == "load" and depth > BASE and "defs" in record:
                    forget(record, runner.version)
                    if tree.year == runner.newest and "docs" not in record:
                        described(runner, tree, package, path, record, args.timeout // 3)
                    others = {y: r for y in trees if y != tree.year and of(y).exists() and (r := read_kept(of(y))) and "defs" in r}
                    deeper(runner, trees, tree, path, files, record, others, depth, 3 * args.timeout)
                    if "docs" in record:
                        said = {"\\" + n for n, (who, _) in record["docs"].items() if who == "user"} - set(record["defs"])
                        record["inside"] = yours(sorted(said), [(tree.dist / f).read_text(errors="replace") for f in sorted(files) if (tree.dist / f).is_file()])
                if stage == "load" and "defs" in record and (fresh or depth > BASE):
                    neighbours(runner, trees, record, tree.year, path, of)
                if stage == "load" and (fresh or depth > BASE):
                    record |= {"depth": depth, "satex": runner.version, "s": round(time.monotonic() - began, 3)}
            except (LookupError, TypeError, ValueError, AttributeError) as e:  # one package's surprise stops no other
                print(f"{tree.year} {stage} {path}: {type(e).__name__} {e}", file=sys.stderr, flush=True)
                with claim:
                    busy.remove(key)
                continue
            keep(at, record)
            with claim:
                busy.remove(key)
            runner.tidy()
            failed = f" FAILED {record['failed'][:100]}" if "failed" in record else ""
            print(f"{datetime.datetime.now():%H:%M:%S} {tree.year} {stage:6} {package}/{Path(path).name} {time.monotonic() - began:.1f} s, {runner.spent[threading.get_ident()] - spent:.1f} computing{'+' * depth if stage == 'load' else ''}{failed}", flush=True)

    threads = [threading.Thread(target=worker) for _ in range(args.jobs)]
    for t in threads:
        t.start()
    for t in threads:
        t.join()
    print(f"{made[0]} runs", flush=True)


def day(text):
    """The first date in `text` as YYYY-MM-DD, or an empty string."""
    m = re.search(r"\b(\d{4})[/-](\d\d?)[/-](\d\d?)\b", text or "")
    return f"{m[1]}-{int(m[2]):02}-{int(m[3]):02}" if m else ""


def settled(record):
    """Whether a load ran to its end without an error, so that a name it lacks is missing."""
    return bool(record) and "failed" not in record and not record["errors"]


def compared(old, new, kernel, years=("", "")):
    """What a file's commands for users lost, gained and take otherwise between two releases, None where one run says too little.
    A name another file or the kernel defines now is not gone."""
    if not settled(old) or not settled(new):
        return None
    # a name one of the two runs only saw pass by is no command there, and unconfirmed in the other
    if any(r.get("checked") and "passing" not in r for r in (old, new)) and old.get("checked") != new.get("checked"):
        return None
    passing = {*old.get("passing", ()), *new.get("passing", ())}
    a, b = map(str, years)
    if ("unexplained" in old or "unexplained" in new) and a not in new.get("still", {}) and b not in old.get("next", {}):
        return None
    # without a line a name is only read in the source, not seen in the run
    was, now = ({n: d for n, d in r["defs"].items() if public(n) and ("l" in d or "tag" in d) and n not in passing} for r in (old, new))
    there = {*new["defs"], *new["others"], *kernel, *new.get("still", {}).get(a, ()), *old.get("next", {}).get(b, ())}
    sig = []
    for n in sorted(was.keys() & now.keys()):
        a, b = was[n].get("effective"), now[n].get("effective")
        x, y = usage_shape(a), usage_shape(b)
        # `…` and `?` mark what the run could not tell
        if a and b and x != y and not set("…?") & set(x + y):
            sig.append([n, a, b])
    return {"gone": sorted(was.keys() - there), "sig": sig, "new": sorted(now.keys() - old["defs"].keys() - set(old["others"]) - set(new.get("redefines", ())))}


def told(t, new, was, now):
    """[`compared`]'s names cut to what the package's own files bear out. `was` and `now` are the control words of its files
    in the two releases ([`words_in`]), `new` the newer run. New is what no file of the older release has: an encoding file
    read by default from one release on brings names the package had all along. Gone is what no file the newer run read
    has: one that stands there waits for an option or the document. A name no file has is put together, often by LaTeX
    (`\\theH…` of each counter), and says nothing of the package."""
    read = {Path(f).name for f in new["files"]} | {n + ext for kind, n, *_ in new["loads"] for ext in ("", ".sty", ".cls")}
    had, has = set().union(*was.values()), set().union(*now.values())
    left = set().union(*(names for f, names in now.items() if f in read))
    stands = lambda n, words: n in words or (m := re.fullmatch(r"\\(.+)(?:true|false)", n)) and f"\\if{m[1]}" in words
    gone = [n for n in t["gone"] if stands(n, had) and not stands(n, left)]
    fresh = [n for n in t["new"] if stands(n, has) and not stands(n, had)]
    return t | {"gone": gone, "new": fresh, "had": [len(t["gone"]) - len(gone), len(t["new"]) - len(fresh)]}


def words_in(root, p):
    """{file: the control words in it} for the package's own files under the tree at `root`, comments left out."""
    out = collections.defaultdict(set)
    for f in own_tex(p) if p else ():
        if (at := Path(root, "texmf-dist", f)).is_file():
            out[at.name].update(re.findall(r"\\(?:[A-Za-z@:_]+|[^A-Za-z@:_\s])", without_comments(at.read_text(errors="replace"))))
    return out


def takes(record):
    """What a run found a package to need, in a few words, "" if nothing."""
    if record.get("shell"):
        return "needs -shell-escape"
    if record.get("only"):
        return " or ".join({"luatex": "LuaTeX", "xetex": "XeTeX", "eptex": "pTeX", "euptex": "upTeX"}[e] for e in record.get("engines") or [record["only"]]) + " only"
    return f"needs {', '.join(Path(f).stem for f in record['needs'])} first" if record.get("needs") else ""


def main_file(package, files, loads):
    """The file a package is known by: the one of its name, else the most loaded one."""
    stem = lambda f: Path(f).stem.lower()
    return min(files, key=lambda f: (stem(f) != package.lower(), -loads.get(Path(f).name, 0), f)) if files else None


# how satex says that a finding may not hold: on an undecided path, after something it could not read, without a run
DOUBT = re.compile(r"\((?:on a path the run could not decide|only if .*could not decide|holds if|may follow from)[^()]*(?:\([^()]*\)[^()]*)*\)\s*$|so this is read off the text")


def counted(finding):
    """Whether a lint finding says something about the package. satex's own notes on what it could not check do not, nor do
    calls with made-up arguments, which a command's entry shows, nor hints. A package that declares a name anew means it, and so, until shown otherwise, one that defines in a group.
    `expl3-type` takes what a kernel function does inside, `\\seq_gpop:NN`, for the caller's doing."""
    severity, rule, category = finding[:3]
    return severity in ("error", "warning") and category != "precision" and rule not in ("package-call-error", "new-redefines", "group-local-definition", "expl3-type") and not (len(finding) > 5 and DOUBT.search(finding[5]))


RAISING = "raised-error", "undefined-control-sequence"  # findings that a load which works, or is not settled, contradicts


def stops(record):
    """Whether it is settled that a load ends in an error however the package is loaded."""
    return bool(record) and bool(record.get("errors")) and not unsettled(record)


def listed_first(cmds):
    """The commands the manual describes for users, then those of words, then signs, each by name."""
    return sorted(cmds.values(), key=lambda c: ("man" not in c, not re.match(r"\\[A-Za-z]", c["n"]), c["n"].lower(), c["n"]))


FORMATS = {"luatex": "lualatex", "xetex": "xelatex", "eptex": "platex", "euptex": "uplatex"}  # engine: its LaTeX


def package_page(package, runs, years, kernels, loads, words=None):
    """The page data of one package from `{(file, year, stage): record}`, and the numbers the totals need. `words` gives the
    control words of its files in a release, None where that tree is not there."""
    newest = years[-1]
    loaded = {f: r for (f, y, s), r in runs.items() if y == newest and s == "load" and "failed" not in r}
    main = main_file(package, sorted(loaded), loads)
    if not main:
        return None
    first = loaded[main]
    files, cmds, changed, options, keys, redefines, effects, asked, problems, docs = [], {}, {}, {}, {}, [], collections.Counter(), {}, [], {}
    raises = {}
    lint = []
    for (f, y, s), r in sorted(runs.items()):
        if y == newest and s == "lint" and "failed" not in r:
            for finding in r["lint"]:
                if finding[1] == "package-call-error":
                    raises[finding[6]] = finding[5].partition(" raises: ")[2] or finding[5]
                elif counted(finding) and (finding[1] not in RAISING or stops(runs.get((f, y, "load")))) and (finding[3] == Path(f).name or finding[3] in r.get("own", ())):
                    lint.append([finding[0], finding[1], *finding[3:6]])
    for f in sorted(loaded, key=lambda f: (f != main, f)):
        r = loaded[f]
        docs |= r.get("docs", {})
        for name, d in r["defs"].items():
            # there before the package: the kernel's or another package's, which it sets anew
            into = changed if name in r["redefines"] and package != "latex" else cmds
            if name in r["redefines"] and package != "latex" and r.get("checked") != CHECKED:
                continue  # whether its meaning is another one is not known yet
            if not public(name) or name in cmds or name in changed or d.get("tag") == "environment" and name.startswith("\\end") and "\\" + name[4:] in r["defs"]:
                continue
            path = r["files"][d["f"]]
            if path not in files:
                files.append(path)
            _, text = docs.get(name[1:], ("", ""))
            text = text if len(re.findall(r"[^\W\d_]{2,}", text)) > 1 else ""  # a manual's lone bracket says nothing
            c = {"n": name, "k": d.get("tag"), "sig": d.get("signature"), "use": d.get("usage"), "f": files.index(path), "l": d.get("l"),
                 "doc": d.get("does") or text or None, "maybe": None if d.get("certain", True) else 1, "raises": raises.get(name),
                 "fx": [x if isinstance(x, str) else json.dumps(x) for x in d.get("creates", [])][:12] if isinstance(d.get("creates", []), list) else [str(d["creates"])]}
            # what an optional argument left out gives: null is no value, one not named here is not known
            c["out"] = [[int(m[1]), None if m[2] is None else m[2][1:-1]] for x in d.get("left_out", []) if (m := re.fullmatch(r"#(\d+) (?:no value|(\{.*\}))", x, re.S))]
            c["man"] = 1 if docs.get(name[1:], ("",))[0] == "user" else None
            into[name] = {k: v for k, v in c.items() if v is not None and v != []}
        for o in r.get("options", []):
            options.setdefault(o["feature"], o)
        for k in r.get("keys", []):
            keys.setdefault(k["key"], k)
        redefines += [n for n in r["redefines"] if n not in redefines and r.get("checked") == CHECKED]
        effects.update((f"catcode of {c}", what) for c, _, what in r["catcodes"] if c != "@")
        provided = {n: v for _, n, _, v, _, _ in r["loads"]}
        for kind, name, needs in r.get("asserts", []):
            has = r["kernel"] if kind == "format" else day(provided.get(name))
            if has:
                asked[kind, name] = {"what": name, "kind": kind, "needs": day(needs), "has": has, "ok": day(needs) <= day(has)}
    problems += [{"k": "version", "t": f"asks for {a['what']} of {a['needs']}, TeX Live {newest} has {a['has']}"} for a in asked.values() if not a["ok"]]
    page = {"tl": newest, "main": Path(main).name, "ident": first["ident"].get(Path(main).stem, ""), "files": files,
            "cmds": listed_first(cmds), "changed": listed_first(changed), "unexplained": sum(r.get("unexplained", 0) for r in loaded.values()) or None, "internal": sum(not public(n) for r in loaded.values() for n in r["defs"]),
            "options": [{"n": n, **{k: v for k, v in o.items() if k not in ("feature", "parent")}} for n, o in sorted(options.items()) if o.get("kind") != "group"][:400],
            "keys": [{"n": n, **{k: v for k, v in o.items() if k != "key"}} for n, o in sorted(keys.items())][:800],
            "loads": [[k, n, by or "", day(v), "read" if s in ("read", "already-loaded") else "missing"] for k, n, by, v, s, depth in first["loads"] if n and depth and k != "input"],
            "redefines": sorted(redefines), "effects": [[t, w, c] for (t, w), c in sorted(effects.items())],
            "asserts": list(asked.values()), "tagging": first["tagging"].get(Path(main).name)}
    page["engines"] = {}
    # one engine alone would read as if the others failed
    tried = all((r := runs.get((main, newest, s))) and "failed" not in r for s in ENGINES) and not unsettled(first)
    for stage, engine in ENGINES.items():
        r = runs.get((main, newest, stage))
        if tried and "doubt" not in r:
            if stage == "load" and r.get("only"):
                page["engines"][engine] = f"fails: {r['rejected']}"
                continue
            page["engines"][engine] = f"fails: {r['errors'][0][0]}" if r["errors"] else "ok"
    r = runs.get((main, newest, "lint"))
    if r and "failed" not in r and r["stats"].get("cpu"):
        page["run"] = {"steps": r["stats"]["steps"], "ms": max(1, round(r["stats"]["cpu"] * 1000)), "complete": not r["stats"]["exhausted"]}
        if r["stats"].get("stopped"):
            page["run"]["stopped"] = r["stats"]["stopped"]
        page["lint"], page["lintAll"] = lint[:100], len(lint)
    page["runsin"] = [FORMATS[e] for e in first.get("engines") or [first["only"]]] if first.get("only") and first.get("tried") and "doubt" not in first else None
    page["only"] = page["runsin"][0] if page["runsin"] and len(page["runsin"]) == 1 else None
    page["needs"], page["shell"] = first.get("needs"), first.get("shell")
    page["tls"], unknown = {}, set()
    for f in loaded:
        have = [y for y in years if (f, y, "load") in runs]
        for a, b in zip(have, have[1:]):
            c = compared(runs[f, a, "load"], runs[f, b, "load"], kernels.get(b, ()), (a, b))
            if c is None and f == main:  # what its own file lost is not known
                unknown.add(str(a))
            if c is not None:
                if (c["gone"] or c["new"]) and words and None not in (both := (words(a), words(b))):
                    c = told(c, runs[f, b, "load"], *both)
                t = page["tls"].setdefault(str(a), {"to": b, "gone": [], "sig": [], "new": []})
                if "had" in c:
                    t["had"] = [x + y for x, y in zip(t.get("had", (0, 0)), c.pop("had"))]
                for k, v in c.items():
                    t[k] += [x for x in v if x not in t[k]]
    page["tls"] = {a: t for a, t in page["tls"].items() if a not in unknown}
    # a name one of the package's files lost and another has now did not go
    for t in page["tls"].values():
        if t["to"] == newest:
            t["gone"] = [n for n in t["gone"] if n not in cmds and n not in changed]
    page["documented"] = sorted("\\" + n for n, (who, _) in docs.items() if who == "user" and re.fullmatch(r"[A-Za-z]{2,}", n))
    page["issues"] = problems
    page["unsure"] = package != "latex" and any(r.get("checked") != CHECKED and any(map(public, r["redefines"])) for r in loaded.values())
    inside = [first["inside"]] if "inside" in first else []
    page["yours"] = sorted(n for of in inside for n, asked in of.items() if asked) or None
    page["documented"] = [n for n in page["documented"] if n not in inside[0]] if inside else []
    page["years"] = {str(y): [not r["errors"], sum(public(n) and (n not in r["redefines"] or package == "latex") for n in r["defs"])] for y in years if (r := runs.get((main, y, "load"))) and "failed" not in r and not unsettled(r)}
    page["unchecked"] = [what for what, had in (("signatures", first.get("depth", FULL) > BASE), ("lint", "lint" in page), ("engines", page["engines"])) if not had] or None
    page["ran"] = [y for y in years if (r := runs.get((main, y, "load"))) and "failed" not in r]
    page["works"] = {str(y): re.sub(r"\s+", " ", r["errors"][0][0])[:120] if r["errors"] else "ok" for y in years if (r := runs.get((main, y, "load"))) and "failed" not in r and not unsettled(r)}
    page["says"] = {str(y): said[:200] for y in years if (r := runs.get((main, y, "load"))) and "failed" not in r and r.get("tried") and "doubt" not in r and (said := refusal(r))} or None
    # the run's own words on each release it is not `ok` in
    page["why"] = {str(y): [re.sub(r"\s+", " ", r["errors"][0][0] if r["errors"] else r.get("doubt") or "")[:100].strip(), takes(r)] for y in years if (r := runs.get((main, y, "load"))) and "failed" not in r and page["works"].get(str(y)) != "ok"}
    page["dates"] = {str(y): d for y in years if (r := runs.get((main, y, "load"))) and "failed" not in r and (d := day(r["ident"].get(Path(main).stem, "")))}
    return page


def bins(values):
    """Values relative to the median, counted below each upper bound."""
    bounds = (0.25, 0.5, 0.75, 1, 1.5, 2, 4, 8, 16)
    out = [[b, 0] for b in bounds] + [[None, 0]]
    for v in values:
        next(o for o in out if o[0] is None or v <= o[0])[1] += 1
    return out


def by_year(pages, years):
    """Per release, over the packages run in it: how many load, and how many raise an error in every engine tried. The rest
    raise one in pdfLaTeX and wait for the other engines. And the names of the bad ones."""
    out, bad = [None] * len(years), {}
    for i, y in enumerate(years):
        if ran := [n for n, p in pages.items() if y in p["ran"]]:
            said = {n: pages[n]["works"][str(y)] == "ok" for n in ran if str(y) in pages[n]["works"]}
            bad[str(y)] = sorted(n for n, ok in said.items() if not ok)
            out[i] = {"ok": sum(said.values()), "bad": len(bad[str(y)]), "packages": len(ran)}
            if y == years[-1] and all("run" in pages[n] for n in ran):
                out[i]["findings"] = sum(pages[n]["lintAll"] for n in ran)
    return out, bad


def change_of(t):
    """What a package's update did to those who call it: a command went, else one is called otherwise, else all is new."""
    return next((k for k, of in (("lost", "gone"), ("altered", "sig"), ("grew", "new")) if t[of]), None)


COMMON = 50  # packages a plot over several releases stands on at least


def common(pages, years):
    """Numbers over several releases that all stand on the same packages, so that a difference is none of the choice, and
    the names of the packages behind each."""
    ran, out, names = {n: set(p["ran"]) for n, p in pages.items()}, {}, {}
    tried = sorted(set().union(*ran.values()) & set(years))
    same, kept = set(pages), []
    for y in reversed(tried):
        # a release only just begun would take most packages from the others
        if len(left := {n for n in same if y in ran[n]}) >= max(COMMON, len(same) / 2 if len(kept) > 1 else 0):
            same, kept = left, [y, *kept]
    if len(kept) > 1:
        said = {str(y): {n: pages[n]["works"].get(str(y)) for n in same} for y in kept}
        names |= {"loads": same, "bad": {y: [n for n, w in of.items() if w not in (None, "ok")] for y, of in said.items()},
                  "open": {y: [n for n, w in of.items() if w is None] for y, of in said.items()}}
        out["loads"] = {"packages": len(same), "years": kept, "ok": [len(same) - len(names["bad"][y]) - len(names["open"][y]) for y in said],
                        "bad": [len(names["bad"][y]) for y in said]}
    same, kept = set(pages), []
    for a, b in reversed([*zip(tried, tried[1:])]):
        if len(left := {n for n in same if pages[n]["tls"].get(str(a), {}).get("to") == b}) < max(COMMON, len(same) / 2 if kept else 0):
            break
        same, kept = left, [(a, b), *kept]
    if len(kept) > 1:
        out["changes"] = {"packages": len(same), "pairs": []}
        names |= {"changes": same, "changed": {str(b): [n for n in same if change_of(pages[n]["tls"][str(a)])] for a, b in kept}}
        for a, b in kept:
            of = [pages[n]["tls"][str(a)] for n in same]
            did = collections.Counter(map(change_of, of))
            out["changes"]["pairs"].append({"from": a, "to": b, **{k: did[k] for k in ("lost", "altered", "grew")},
                                            "gone": sum(len(t["gone"]) for t in of), "added": sum(len(t["new"]) for t in of)})
    return out, names


def records(folder, name_of):
    """{(file, year, stage): record} of a folder's runs. `name_of(record, file name)` gives the key, or None to skip it."""
    runs = {}
    for f in folder.glob("*.json.gz"):
        if (record := read_kept(f)) and (key := name_of(record, f.name.removesuffix(".json.gz"))):
            runs[key] = record
    return runs


def gathered(out, releases):
    """What the runs kept in `out` show, one value of plain JSON: all of [`export`]'s input, and what [`pack`] writes."""
    out, years = Path(out), sorted(releases)
    newest = releases[years[-1]]
    static = json.loads(gzip.decompress(p.read_bytes())) if (p := out / f"exports-{years[-1]}.json.gz").exists() else {"loads": {}, "defines": {}}
    kernels = {y: set(json.loads(p.read_text())) for y in years if (p := out / f"kernel-{y}.json").exists()}
    read = lambda name, other: json.loads(p.read_text()) if (p := out / name).exists() else other

    def in_tree(_, name):
        path, year, stage = name.rsplit(".", 2)
        return (path.replace("~", "/"), int(year), stage) if int(year) in releases else None

    pages, dates = {}, {}
    # {year: {file: [the release's own LaTeX that was asked, its first error]}}: a run that saw none there says nothing
    denied = read("engine.json", {})
    roots = {y: r for y, r in read("trees.json", {}).items() if Path(r, "texmf-dist/tex").is_dir()}
    for folder in sorted((out / "raw").glob("*")):
        runs = records(folder, in_tree) if folder.name in newest else {}
        dates |= {str(y): r["kernel"] for (_, y, _), r in runs.items() if r.get("kernel")}
        for (f, y, stage), r in runs.items():
            if stage == "load" and not r.get("errors") and (said := denied.get(str(y), {}).get(Path(f).name)) and said[0] == FORMATS.get(r.get("only"), "pdflatex"):
                r["denied"] = said[1]
        words = functools.cache(lambda y, n=folder.name: words_in(roots[str(y)], releases[y].get(n)) if str(y) in roots else None)
        if page := package_page(folder.name, runs, years, kernels, static["loads"], words) if runs else None:
            pages[folder.name] = page
    only = {}
    for folder in sorted((out / "ctan").glob("*")):
        runs = records(folder, lambda r, _: (r["at"][0], years[-1], r["at"][2]) if "at" in r else None)
        if page := package_page(folder.name, runs, years[-1:], kernels, {}) if runs else None:
            only[folder.name] = page
    git = []
    for e in read("extra/list.json", []):
        tags = [r["tag"] for r in e["releases"]]
        runs = records(out / "extra" / e["name"].replace("/", "~") / "raw", lambda r, _: (r["at"][0], tags.index(r["at"][1]), r["at"][2]) if r["at"][1] in tags else None)
        page = package_page(e["name"].split("/")[1], runs, list(range(len(tags))), dict.fromkeys(range(len(tags)), kernels.get(years[-1], set())), {}) if runs else None
        git.append(e | {"page": page, "styles": sorted({Path(f).name for f, *_ in runs})})
    return {"pages": pages, "ctan": only, "git": git, "static": static, "kernel": sorted(kernels.get(years[-1], ())), "dates": dates,
            "sources": read(f"sources-{years[-1]}.json", {"loads": {}, "made": {}}) | {"ctan": read("versions.json", {})}, "machine": read("machine.json", ""),
            "entries": json.loads(gzip.decompress(p.read_bytes())) if (p := out / "ctan.json.gz").exists() else {}}


PARTS = 16  # files of a pack for the pages, so that an update changes few


def pack(got, to):
    """Writes [`gathered`]'s value as a few xz files below `to`: the same runs give the same bytes."""
    parts = [{"pages": {}, "ctan": {}} for _ in range(PARTS)]
    for kind in ("pages", "ctan"):
        for name, page in got[kind].items():
            parts[tlpdb_site.shard(name, PARTS)][kind][name] = page
    files = {f"pages-{i:02}.json.xz": part for i, part in enumerate(parts)} | {f"{k}.json.xz": got[k] for k in ("static", "sources", "entries")}
    files["rest.json.xz"] = {k: got[k] for k in ("git", "kernel", "dates", "machine")}
    to.mkdir(parents=True, exist_ok=True)
    for name, value in files.items():
        (to / name).write_bytes(lzma.compress(json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":")).encode(), preset=9 | lzma.PRESET_EXTREME))
    return {name: (to / name).stat().st_size for name in files}


def unpack(folder):
    """The value [`pack`] wrote."""
    read = lambda name: json.loads(lzma.decompress((Path(folder) / name).read_bytes()))
    got = {k: read(f"{k}.json.xz") for k in ("static", "sources", "entries")} | read("rest.json.xz") | {"pages": {}, "ctan": {}}
    for i in range(PARTS):
        for kind, pages in read(f"pages-{i:02}.json.xz").items():
            got[kind] |= pages
    return got


def results(folder, releases):
    """The runs' results in `folder`, where [`collect`] keeps them or as a [`pack`]. None: there are none."""
    folder = Path(folder)
    if (folder / "raw").is_dir() or any(folder.glob("sources-*.json")):
        return gathered(folder, releases)
    return unpack(folder) if (folder / "rest.json.xz").exists() else None


def packed(args):
    sizes = pack(gathered(args.out, {y: tlpdb_site.read(p) for y, p in tlpdb_site.releases_in(args.lists).items()}), args.to)
    print(*(f"{n} {s}" for n, s in sizes.items()), f"{sum(sizes.values())} bytes in all", sep="\n")


def first_with_results(*folders):
    """The first of `folders` [`results`] reads something from, else None."""
    return next((f for f in map(Path, folders) if (f / "raw").is_dir() or (f / "rest.json.xz").exists()), None)


def finished(page, tag, median):
    """A page's numbers for the overview's row, the page cut to what it shows."""
    if page.pop("unsure", False):
        page["changed"] = "unchecked"
    if "run" in page and median:
        page["run"]["rel"] = round(page["run"]["ms"] / median, 2)
    last = [t for t in page["tls"].values() if t["to"] == tag]
    return [len(page["cmds"]), page.get("lintAll", 0), sum(len(t["gone"]) + len(t["sig"]) for t in last),
            max(1, round(100 * page["run"]["rel"])) if "run" in page and median else 0, page["run"]["ms"] if "run" in page else 0]


def export(got, releases, index, shards, lists_):
    """The files and numbers satex's runs ([`gathered`]) add to the page: fills `index` and `shards`, gives
    `{file name: value}`. Only what a run showed is there. A package without a finished run stays without a page."""
    years = sorted(releases)
    newest = releases[years[-1]]
    static, pages, dates_of = got["static"], got["pages"], got["dates"]
    rows = {r[0]: i for i, r in enumerate(index["packages"])}
    holder = {}  # file -> package
    for n, p in newest.items():
        for f in own_files(p):
            holder.setdefault(Path(f).name, n)
    pages, files = {n: p for n, p in pages.items() if n in rows}, {}
    # what more than one package defines, and what a manual names that nothing defines
    clash = {}
    names = {}
    for name, where in static["defines"].items():
        owners = sorted({holder[f] for f in where if f in holder})
        if owners:
            # the definer documents load most comes first
            weight = {o: max(static["loads"].get(f, 0) for f in where if holder.get(f) == o) for o in owners}
            names["\\" + name] = [rows[o] for o in sorted(owners, key=lambda o: -weight[o])]
        if len(owners) > 1:
            clash["\\" + name] = owners
    kernel = set(got["kernel"])
    order = lambda owners: sorted(owners, key=lambda o: (-(index["packages"][rows[o]] + [0] * 9)[8], o))
    # `\file…` are the name, date and version a documented source keeps of itself
    typed = {n: o for n, o in clash.items() if re.fullmatch(r"\\[A-Za-z]{2,}", n) and n not in kernel and not n.startswith("\\file")}
    index["stats"]["clashes"] = [[n, len(o), int(n in kernel), order(o)[:5]] for n, o in sorted(typed.items(), key=lambda x: (-len(x[1]), x[0]))[:30]]
    # a kernel's own name defined again is under `redefines`, or a guard for older kernels
    clash = {n: o for n, o in clash.items() if n not in kernel}
    if "latex" in rows:
        for name in filter(public, kernel):
            # who defines it for every document comes first
            names[name] = [rows["latex"], *(o for o in names.get(name, []) if o != rows["latex"])]
    for n, page in pages.items():
        shard = shards[tlpdb_site.shard(n)][n]
        if shard.get("uses") and page["ran"][-1:] == years[-1:]:
            read = {holder.get(l[1] + (".cls" if l[0] == "class" else ".sty")) for l in page["loads"]}
            # the run read one file of the package: it can only show that a load needs no condition
            when = {u: how for u, how in shard.pop("when", {}).items() if u not in read}
            if when:
                shard["when"] = when
        have = {c["n"] for c in page["cmds"]}
        unknown = [d for d in page.pop("documented") if d not in have and d not in kernel and d[1:] not in static["defines"]] if static["defines"] and kernel else []
        page["issues"] += [{"k": "undefined", "t": f"the manual describes {d}, which SaTeX found no definition of"} for d in unknown[:50]]
        both = [c for c in sorted(have) if c in clash and any(o != n for o in clash[c])]
        page["issues"] += [{"k": "clash", "t": f"{c} is also defined by " + ", ".join([o for o in clash[c] if o != n][:5])} for c in both[:50]]
        page["counts"] = {"undefined": len(unknown), "clash": len(both)}
    per_year, bad = by_year(pages, years)
    both, behind = common(pages, years)
    uses = lambda n: (index["packages"][rows[n]] + [0] * 9)[8]
    if "loads" in both:
        # the packages that do not load, with the run's reason and, where it recorded one, what it takes
        bad_in = {n: {y: ["bad", *pages[n].get("why", {}).get(y, ["", ""])] for y in map(str, both["loads"]["years"]) if n in behind["bad"][y]} for n in behind["loads"]}
        both["loads"]["names"] = [[n, bad_in[n]] for n in sorted(bad_in, key=lambda n: (-uses(n), n)) if bad_in[n]]
    if "changes" in both:
        # what each of the plot's packages changed: [name, from, to, gone, called otherwise, new]
        changed = [[n, p["from"], p["to"], *(len(pages[n]["tls"][str(p["from"])][k]) for k in ("gone", "sig", "new"))] for p in both["changes"]["pairs"] for n in behind["changes"]]
        both["changes"]["rows"] = sorted((c for c in changed if any(c[3:])), key=lambda c: (-c[3] - c[4], -uses(c[0]), c[0], c[1]))
    for page in (*pages.values(), *got["ctan"].values(), *(e["page"] or {} for e in got["git"])):
        page.pop("why", None)
    timed = [p["run"]["ms"] for p in pages.values() if "run" in p]
    median = statistics.median(timed) if timed else 0
    for t in index["releases"]:
        t["kernel"] = t["kernel"] or dates_of.get(str(t["year"]), "")
    for n, page in pages.items():
        row = index["packages"][rows[n]]
        row += [0] * (10 - len(row))
        row[9] = finished(page, years[-1], median)
        counts = {y: c for y, (_, c) in page.pop("years").items()}
        shards[tlpdb_site.shard(n)][n]["c"] = [counts.get(str(y)) for y in years]
        if dates := page.pop("dates"):
            shards[tlpdb_site.shard(n)][n]["d"] = [dates.get(str(y), "") for y in years]
        files[f"p/{n}.json"] = {k: v for k, v in page.items() if v not in (None, [], {})}
    files |= ctan_pages(got["ctan"], index, shards, rows, median) | git_pages(got["git"], index, shards, median)
    if names:
        files["names.json"] = names
    if pages:
        index["stats"]["sat"] = totals(pages, newest, clash, static, holder, years[-1])
        index["stats"]["sat"] |= {"releases": per_year, "common": both, "machine": got["machine"],
                                  "years": {str(y): "list" if per_year[i] is None else "run" for i, y in enumerate(years)},
                                  "ctan": [len(got["ctan"]), sum(r[7] == tlpdb_site.ONLY for r in index["packages"] if len(r) > 7)]}
        lists_ |= listed(pages, clash, rows) | {"bad": {y: sorted(rows[n] for n in names_) for y, names_ in bad.items()},
                                                "common": {k: {y: sorted(rows[n] for n in ns) for y, ns in of.items() if ns} if isinstance(of, dict) else sorted(rows[n] for n in of) for k, of in behind.items()}}
        files["issues.json"] = [[rows[n], i["k"], i["t"]] for n, p in sorted(pages.items()) for i in p["issues"]] + [
            [rows[n], kind, text] for n, p in sorted(pages.items()) for year, t in sorted(p["tls"].items()) if t["to"] == years[-1]
            for kind, text in [("gone", f"{c} was there in TeX Live {year} and is gone") for c in t["gone"]] + [("sig", f"{was} is now {now}") for _, was, now in t["sig"]]]
    return files


def listed(pages, clash, rows):
    """The packages behind each number of [`totals`], as row numbers."""
    out = {k: collections.defaultdict(set) for k in ("rules", "severity", "tagging", "broken")}
    engines = {e: {"ok": set(), "fails": set()} for e in ENGINES.values()}
    for n, p in pages.items():
        for severity, rule, *_ in p.get("lint", []):
            out["rules"][rule].add(rows[n])
            out["severity"][severity].add(rows[n])
        if p.get("tagging"):
            out["tagging"][p["tagging"]].add(rows[n])
        for t in p["tls"].values():
            if t["gone"] or t["sig"]:
                out["broken"][str(t["to"])].add(rows[n])
        for e, state in p["engines"].items():
            engines[e]["ok" if state == "ok" else "fails"].add(rows[n])
    plain = {k: {x: sorted(v) for x, v in sorted(of.items())} for k, of in out.items()}
    return plain | {"engines": {e: {k: sorted(v) for k, v in of.items()} for e, of in engines.items()},
                    "clash": sorted({rows[o] for owners in clash.values() for o in owners}),
                    "undefined": sorted(rows[n] for n, p in pages.items() if p["counts"]["undefined"]),
                    "versions": sorted(rows[n] for n, p in pages.items() if any(not a["ok"] for a in p["asserts"]))}


def ctan_pages(pages, index, shards, rows, median):
    """The pages of the packages only CTAN has: one release each, the archive of the day of the run."""
    files = {}
    for name, page in pages.items():
        if name not in rows:
            continue
        for k in ("documented", "dates", "years", "works", "ran"):
            page.pop(k)
        row = index["packages"][rows[name]]
        row += [0] * (10 - len(row))
        row[9] = finished(page, None, median)
        if not index["short"][rows[name]][1]:
            index["short"][rows[name]][1] = " ".join(sorted({Path(f).name for f in page["files"] if f.endswith((".sty", ".cls"))} | {page["main"]}))
        files[f"p/{name}.json"] = {k: v for k, v in page.items() if v not in (None, [], {})}
    return files


def git_pages(entries, index, shards, median):
    """Rows and pages of the packages from repositories ([`extra`]), whose tags stand for the years."""
    files = {}
    # the distributions have the same package where its catalogue entry names the repository
    known = {d["contact"]["repository"].rstrip("/").lower(): (n, d) for shard in shards for n, d in shard.items() if d.get("contact", {}).get("repository")}
    for e in entries:
        name, tags, page = e["name"], [r["tag"] for r in e["releases"]], e["page"]
        row = [name, 0, 0, [], [], e["size"], tlpdb_site.GIT, tlpdb_site.GIT, 0, 0, len(index["sources"])]
        index["sources"].append({"git": e["url"]})
        detail = {"kind": "git", "url": e["url"], "releases": e["releases"]} | {k: e[k] for k in ("readme",) if e.get(k)}
        if e["name"].count("/") == 1 and (same := known.get(e["url"].lower())):
            detail |= {"same": same[0]} | {k: same[1][k] for k in ("ship", "ctan", "long") if k in same[1]}
        short = ["", ""]
        if page:
            page.pop("documented")
            dates = page.pop("dates")
            page.pop("years")
            page["ran"] = [tags[k] for k in page["ran"]]
            page["works"] = {tags[int(k)]: v for k, v in page["works"].items()}
            for k, release in enumerate(detail["releases"]):
                if str(k) in dates:
                    release["date"] = dates[str(k)]
            page["tl"], page["tls"] = index["years"][-1], {tags[int(a)]: {**t, "to": tags[t["to"]]} for a, t in page["tls"].items()}
            page["commit"] = e["releases"][-1].get("commit")
            row[9] = finished(page, tags[-1], median)
            if made := max(dates.values(), default="")[:4]:
                row += [0] * (13 - len(row))
                row[12] = int(made)
            short = [re.sub(r"^[\d/-]+\s*((version )?v?[\d.]+\w*\s*)?", "", page["ident"]), " ".join(e["styles"])]
            files[f"p/{name.replace('/', '~')}.json"] = {k: v for k, v in page.items() if v not in (None, [], {})}
        index["packages"].append(row)
        index["short"].append(short)
        shards[tlpdb_site.shard(name)][name] = detail
    return files


def totals(pages, newest, clash, static, holder, year):
    """The overview's numbers, each over the packages whose runs finished."""
    n_of = lambda key: [sum(p["counts"][key] for p in pages.values()), sum(p["counts"][key] > 0 for p in pages.values())]
    rules, severity = collections.defaultdict(lambda: [0, set()]), collections.Counter()
    engines = collections.defaultdict(lambda: [0, 0])
    broken = {}
    for n, p in pages.items():
        for s, rule, *_ in p.get("lint", []):
            rules[rule][0] += 1
            rules[rule][1].add(n)
            severity[s] += 1
        for e, state in p["engines"].items():
            engines[e][state != "ok"] += 1
        for a, t in p["tls"].items():
            b = broken.setdefault((int(a), t["to"]), {"gone": 0, "sig": 0, "added": 0, "packages": 0, "lost": 0, "altered": 0, "grew": 0, "top": {}})
            b["packages"] += 1
            b["gone"] += len(t["gone"])
            b["sig"] += len(t["sig"])
            b["added"] += len(t["new"])
            if change := change_of(t):
                b[change] += 1
            if t["gone"] or t["sig"]:
                b["top"][n] = len(t["gone"]) + len(t["sig"])
    loads = collections.Counter()
    for file, users in static["loads"].items():
        if file in holder:
            loads[holder[file]] = max(loads[holder[file]], users)
    rel = [p["run"]["rel"] for p in pages.values() if "run" in p]
    failed = [p for p in pages.values() if any(not a["ok"] for a in p["asserts"])]
    return {"cover": [len(pages), sum(bool(own_files(p)) for p in newest.values())], "tl": year,
            "times": {"note": f"Time of `satex lint PACKAGE`, 1 is the median of {len(rel)} packages. Measured on a desktop with other work running.", "hist": bins(rel)},
            "linted": len(rel), "rules": sorted(([r, c, len(ps)] for r, (c, ps) in rules.items()), key=lambda x: (-x[1], x[0])), "severity": dict(severity),
            "engines": dict(engines), "tagging": dict(collections.Counter(p["tagging"] for p in pages.values() if p.get("tagging"))),
            "broken": [{"from": a, "to": b, **t, "top": tlpdb_site.ranked(t["top"])} for (a, b), t in sorted(broken.items())],
            "used": tlpdb_site.ranked(loads), "undefined": n_of("undefined"), "clash": [len(clash), len({o for os in clash.values() for o in os})],
            "versions": [sum(not a["ok"] for p in failed for a in p["asserts"]), len(failed)]}


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = ap.add_subparsers(dest="command", required=True)
    c = sub.add_parser("collect")
    c.add_argument("--satex", type=Path, required=True)
    c.add_argument("--lists", type=Path, required=True, help="the folder of YEAR.gz package lists")
    c.add_argument("--out", type=Path, required=True)
    c.add_argument("--tree", action="append", required=True, metavar="YEAR=ROOT")
    c.add_argument("--limit", type=int, default=1 << 30, help="runs to make at most")
    c.add_argument("--for", dest="seconds", type=float, default=float("inf"), help="start no run after this many seconds")
    c.add_argument("--timeout", type=int, default=90, help="seconds of computing one run may take")
    c.add_argument("--jobs", type=int, default=1, choices=(1, 2), help="satex runs at once")
    c.add_argument("--second", type=int, default=BLOCK, help="packages, the most used, that get their second runs before the others' first")
    c.add_argument("--no-commands", action="store_true", help="explain no command in this call")
    c.set_defaults(run=collect)
    e = sub.add_parser("extra")
    e.add_argument("--satex", type=Path, required=True)
    e.add_argument("--out", type=Path, required=True)
    e.add_argument("--tree", action="append", required=True, metavar="YEAR=ROOT")
    e.add_argument("--list", type=Path, default=Path(__file__).with_name("packages-extra.txt"))
    e.add_argument("--timeout", type=int, default=300, help="seconds of computing one run may take")
    e.add_argument("--depth", type=int, default=NAMED, choices=(BASE, NAMED), help="0: only what the files define, 1: what the documented commands take, and lint")
    e.set_defaults(run=extra)
    d = sub.add_parser("details")
    d.add_argument("--lists", type=Path, required=True)
    d.add_argument("--ctan", type=Path, required=True, help="the CTAN package list")
    d.add_argument("--out", type=Path, required=True)
    d.set_defaults(run=details)
    o = sub.add_parser("ctan")
    o.add_argument("--satex", type=Path, required=True)
    o.add_argument("--out", type=Path, required=True)
    o.add_argument("--tree", action="append", required=True, metavar="YEAR=ROOT")
    o.add_argument("--timeout", type=int, default=60, help="seconds of computing one run may take")
    o.add_argument("--depth", type=int, default=NAMED, choices=(BASE, NAMED), help="0: only what the files define, 1: what the documented commands take, and lint")
    o.set_defaults(run=ctan)
    k = sub.add_parser("pack")
    k.add_argument("--lists", type=Path, required=True)
    k.add_argument("--out", type=Path, required=True, help="where `collect` keeps its results")
    k.add_argument("--to", type=Path, required=True)
    k.set_defaults(run=packed)
    p = sub.add_parser("pins")
    p.add_argument("url")
    p.add_argument("--tags", type=int, default=5, help="how many of the last tags")
    p.set_defaults(run=pins)
    args = ap.parse_args()
    args.run(args)


if __name__ == "__main__":
    main()
