#!/usr/bin/env python3
"""Builds the project site and its playground from the repository.

Nothing here is copied text: pages come from the Markdown in the tree, the
navigation from the wiki's _Sidebar.md, the version from Cargo.toml, the logo
from doc/logo/logo.tex, the playground's TeX files from what `satex query
files` says the samples and the offered packages read, and its caches from `satex cache export`.

    build.py --satex target/release/satex --wasm target/wasm32-unknown-emscripten/release --out site-out
"""

import argparse, contextlib, functools, io, tarfile, math, unicodedata, base64, concurrent.futures, datetime, gzip, hashlib, html, inspect, json, lzma, os, pickle, re, shutil, signal, subprocess, sys, tempfile, threading, time, tomllib, urllib.parse, urllib.request, zlib
from pathlib import Path

import semantics as sem

ROOT = Path(__file__).resolve().parents[2]
SITE = ROOT / "doc" / "site"
sys.path.insert(0, str(ROOT / "scripts"))
import bench_releases
import tlpdb_site
from pkgdb import letters, shards
from pkgdb.pack import first_with_results, results
from pkgdb.package_pages import loads_of
from pkgdb.schema import shard_of
from pkgdb.tlpdb import FIRST_RELEASE, fetch_lists, manifests, read, releases_in

# what stands at the Database page's old address
MOVED = """<!doctype html>
<html lang="en"><meta charset="utf-8"><title>Database \u00b7 SaTeX</title><link rel="canonical" href="../db/index.html">
<script>location.replace('../db/index.html' + location.search + location.hash);</script>
<noscript><meta http-equiv="refresh" content="0; url=../db/index.html"></noscript>
<p><a href="../db/index.html">The Database is here.</a></p></html>
"""
TEXLIVE = False  # whether this build has the TeX Live page: set by main()
# the landing page's database window: its example commands, the packages listed per command
DB_COMMANDS = ("\\toprule", "\\enquote", "\\cref", "\\includegraphics")
DB_HITS = 4


# The site build runs satex as a tool: never the first-start question, and never the detached
# background cache builder, which outlives this build and fills the user's cache for every satex built.
os.environ.setdefault("SATEX_NO_SETUP", "1")


def ours(cwd):
    """The options that make the `satex.yaml` in `cwd`, which this build wrote, the user's own: a project's may not
    name the TeX trees to read."""
    own = Path(cwd or "/nowhere") / "satex.yaml"
    return ["--config", str(own.resolve())] if own.is_file() else []


def proc(cmd, **kw):
    """`subprocess.run`, with a satex run holding one of the JOBS slots: every step's pool may be
    as wide as it likes, never more than JOBS satex processes run at once. Its seconds go to RUNS."""
    if not (SATEX and cmd and str(cmd[0]) == str(SATEX)):
        return subprocess.run(cmd, **kw)
    cmd = [cmd[0], *ours(kw.get("cwd")), *cmd[1:]]
    with SLOTS:
        start = time.monotonic()
        try:
            return subprocess.run(cmd, **kw)
        finally:
            RUNS.append((time.monotonic() - start, " ".join(map(str, cmd[1:]))))


def run(*cmd, **kw):
    return proc(cmd, check=True, text=True, capture_output=True, **kw).stdout


def digest(data):
    return hashlib.sha256(data).hexdigest()[:12]


def available_memory():
    """The memory free for new work (Linux's MemAvailable), else half of all of it."""
    try:
        return int(re.search(r"MemAvailable:\s+(\d+) kB", Path("/proc/meminfo").read_text())[1]) * 1024
    except (OSError, TypeError):
        return os.sysconf("SC_PAGE_SIZE") * os.sysconf("SC_PHYS_PAGES") // 2 if hasattr(os, "sysconf") else 0


# How many satex runs go at once: each takes a core and up to 2 GB of the memory free now;
# SATEX_SITE_JOBS overrides.
JOBS = int(os.environ.get("SATEX_SITE_JOBS") or max(1, min(os.cpu_count() or 2, available_memory() // 2**31)))
SLOTS, RUNS = threading.BoundedSemaphore(JOBS), []  # see proc()


BOARD = {"lines": {}, "drawn": 0, "lock": threading.Lock()}  # the steps running side by side, a bar each


def board(label, line, final=False):
    """Redraw every running step's bar in place, one line each; a finished step's line stays above them."""
    width = shutil.get_terminal_size().columns - 1
    with BOARD["lock"]:
        out = f"\x1b[{BOARD['drawn']}F" if BOARD["drawn"] else "\r"
        if final:
            BOARD["lines"].pop(label, None)
            out += f"\x1b[K{line[:width]}\n"
        else:
            BOARD["lines"][label] = line
        out += "".join(f"\x1b[K{l[:width]}\n" for l in BOARD["lines"].values()) + "\x1b[J"
        BOARD["drawn"] = len(BOARD["lines"])
        print(out, end="", file=sys.stderr, flush=True)


@contextlib.contextmanager
def stage(label):
    """A step without a bar of its own: named when it starts, every 20 s while it runs, and when it ends,
    so a long quiet step never looks hung."""
    start, stop = time.monotonic(), threading.Event()
    took = lambda: f"{int(time.monotonic() - start) // 60}m{int(time.monotonic() - start) % 60:02d}s"
    print(f"playground: {label} …", file=sys.stderr, flush=True)

    def beat():
        while not stop.wait(20):
            print(f"playground: {label} … still running, {took()}", file=sys.stderr, flush=True)
    t = threading.Thread(target=beat, daemon=True)
    t.start()
    try:
        yield
    finally:
        stop.set()
        print(f"playground: {label} done in {took()}", file=sys.stderr, flush=True)


def parallel(label, jobs, f, workers=None):
    """`f` of each job, in order, JOBS at a time. A terminal gets a bar naming the running jobs;
    a log gets a line per tenth."""
    jobs, out, done, running, lock = list(jobs), {}, 0, {}, threading.Lock()
    tty, start = sys.stderr.isatty(), time.monotonic()
    name = lambda job: " ".join(dict.fromkeys(getattr(x, "name", x) for x in job if isinstance(x, (str, Path)))) \
        if isinstance(job, tuple) else str(job)

    def show():
        took = int(time.monotonic() - start)
        bar = "#" * (20 * done // max(1, len(jobs)))
        line = f"playground: {label} [{bar:·<20}] {done}/{len(jobs)} {took // 60}m{took % 60:02d}s"
        if tty:
            names = sorted(running.values())
            if names and done < len(jobs):
                line += " · " + ", ".join(names[:3]) + (f" +{len(names) - 3}" if len(names) > 3 else "")
            board(label, line, final=done == len(jobs))
        elif done == len(jobs) or done % max(1, len(jobs) // 10) == 0:
            print(line, file=sys.stderr, flush=True)

    def tracked(i):
        with lock:
            running[i] = name(jobs[i])
            if tty:
                show()
        try:
            return f(jobs[i])
        finally:
            with lock:
                del running[i]

    stop = threading.Event()

    def tick():  # the clock moves while long jobs run
        while not stop.wait(1):
            with lock:
                if done < len(jobs):
                    show()

    if tty:
        threading.Thread(target=tick, daemon=True).start()
    with concurrent.futures.ThreadPoolExecutor(workers or JOBS) as pool:
        futures = {pool.submit(tracked, i): i for i in range(len(jobs))}
        for finished in concurrent.futures.as_completed(futures):
            out[futures[finished]] = finished.result()
            with lock:
                done += 1
                show()
    stop.set()
    return [out[i] for i in range(len(jobs))]
# What `satex query files` listed, per run (flags, document, directory, config): the listing and
# what it depends on (the document's text, the config, the installation's ls-R files, the analysis
# unless --keep-listings). A --fast build takes a run's last listing when that changed; --fresh drops them.
LISTINGS = {}
STAMP = ""  # the installation and analysis the listings depend on: set by main()
LISTINGS_FILE = None  # where they are kept between builds: written after each step, so a stopped build keeps what it listed


SAVING = threading.Lock()


def save_listings(after=0):
    """Writes the listings where the last write is `after` seconds old: a stopped build keeps its runs."""
    with SAVING:
        if LISTINGS_FILE and time.time() - (LISTINGS_FILE.stat().st_mtime if LISTINGS_FILE.is_file() else 0) >= after:
            tmp = LISTINGS_FILE.with_suffix(".tmp")
            tmp.write_text(json.dumps(dict(LISTINGS)))
            tmp.replace(LISTINGS_FILE)


# The satex binary's digest, its cache key (what the analysis is: reporting code
# aside), that key with the reporting code but the language server's (what a query,
# `scope` or `explain` prints), whether to ignore remembered results (--fresh)
# and whether to leave the slow steps to the next build (--fast): set by main().
BINARY, KEY, VIEW, FRESH, FAST, SATEX = "", "", "", False, False, None
MEMO_USED = set()  # the memo files this build asked for
SKIPPED = []  # the slow steps a --fast build left out
LISTING_SECONDS = 240  # the slowest listing takes a few seconds, a busy machine many times that
FAULTS = []  # runs of `files_read` that crashed or listed a name no file has


def prune_memo():
    """Drop the memo files this build superseded: those of a label it asked for under other parts.
    A label it did not ask for (a step it reused whole) keeps its files. Packed bundles it did not use go too."""
    for p in (SCRATCH / "gz").glob("*.gz") if GZ_USED else ():
        if p not in GZ_USED:
            p.unlink(missing_ok=True)
    for d in {p.parent for p in MEMO_USED}:
        asked = {p.name.rsplit("-", 2)[0] for p in MEMO_USED if p.parent == d}
        for p in d.glob("*.pkl"):
            if p not in MEMO_USED and p.name.rsplit("-", 2)[0] in asked:
                p.unlink(missing_ok=True)


def alive(value):
    """Whether every path `value` holds (in tuples, lists, dicts) still exists."""
    if isinstance(value, Path):
        return value.exists()
    if isinstance(value, (list, tuple)):
        return all(alive(v) for v in value)
    if isinstance(value, dict):
        return all(alive(v) for v in value.values())
    return True


def memo(work, label, parts, make, key="", later=None, reuse=True, stale=False):
    """`make()`, remembered in WORK/memo under `label` while `parts` (its inputs) and `key` (the satex
    code whose output it is: KEY, VIEW or BINARY) stay the same: a build that changes only the page's
    code reuses every satex run. A --fast build skips a slow step (one with `later`): it takes the
    step's last result under another key (with `reuse`), else `later`, and stores nothing holding it.
    A `stale` step it makes only when it has no last result, and keeps what it made of skipped steps as one."""
    slot = digest(json.dumps(parts, default=str).encode())
    path = work / "memo" / f"{label}-{slot}-{digest(json.dumps(key).encode())}.pkl"
    MEMO_USED.add(path)
    # a result naming a file or directory gone since (a killed build's work tree) is no result
    held = lambda p: (v := pickle.loads(p.read_bytes()), alive(v))
    # nor is None, a step that failed: it is tried again, and says so again
    if path.exists() and not FRESH and (got := held(path))[1] and got[0] is not None:
        return got[0]
    last = max(path.parent.glob(f"{label}-{slot}-*.pkl"), key=lambda p: p.stat().st_mtime, default=None) if reuse else None
    last = last if last and held(last)[1] else None
    if FAST and (later is not None or stale and last):
        SKIPPED.append(label)
        return pickle.loads(last.read_bytes()) if last else later
    skipped = len(SKIPPED)
    value = make()
    if value is not None and (len(SKIPPED) == skipped or stale):  # one made of skipped steps is only a last result
        path = path if len(SKIPPED) == skipped else path.with_name(f"{label}-{slot}-stale.pkl")
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(pickle.dumps(value))
    return value


def reporting(skip):
    """The digest of the code that only reports (the core's REPORTING, all above the core) outside `skip`: what a run prints besides its analysis."""
    listed = re.search(r"const REPORTING: &\[&str\] = &\[(.*?)\];", (ROOT / "crates/core/build.rs").read_text(), re.S)[1]
    above = [*(f"crates/{c}/src" for c in ("reports", "rules", "editor", "cli")), *(f"src/{p.name}" for p in (ROOT / "src").iterdir())]
    paths = [ROOT / p for p in [*(f"crates/core/{p}" for p in re.findall(r'"([^"]+)"', listed)), *above] if p not in skip]
    files = sorted(f for p in paths for f in ([p] if p.is_file() else p.rglob("*")) if f.is_file())
    return digest(b"".join(str(f.relative_to(ROOT)).encode() + f.read_bytes() for f in files))


GZ_USED = set()  # the WORK/gz files this build asked for


def gz(data):
    """`data` gzipped at level 9, kept in WORK/gz by its digest: a bundle that did not change is not packed again."""
    path = SCRATCH / "gz" / f"{hashlib.sha256(data).hexdigest()}.gz"
    GZ_USED.add(path)
    if path.exists():
        return path.read_bytes()
    packed = gzip.compress(data, 9, mtime=0)
    path.parent.mkdir(exist_ok=True)
    path.with_suffix(f".{threading.get_ident()}").write_bytes(packed)
    path.with_suffix(f".{threading.get_ident()}").replace(path)
    return packed


def binary_digest(satex, about):
    """The binary's digest without the build time and commit it names (`about`, `satex --version`):
    relinking the same code keeps every run keyed on it."""
    data = satex.read_bytes()
    for stamp in filter(None, (about.get("built"), about.get("commit"))):
        data = data.replace(stamp.encode(), b"")
    return digest(data)


def tree_digest(root):
    """What the text files under `root` say."""
    return digest(b"".join(p.name.encode() + p.read_bytes() for p in sorted(root.rglob("*"))
                           if p.is_file() and p.suffix in (".tex", ".bib", ".sty", ".cls", ".yaml", ".cfg", ".def", ".txt")))


def installation_stamp():
    lsr = run("kpsewhich", "--all", "ls-R").split()
    return ";".join(f"{p}:{os.stat(p).st_mtime_ns}" for p in sorted(lsr))


STUCK = set()  # documents whose listing did not end, with what they were: this build does not wait for them again


def files_read(satex, flags, doc, cwd, env, config=b"", absent=False):
    """The paths `satex query files` lists for `doc` (read, or found by `\\openin`), reused while nothing
    it depends on changed; with `absent`, the names it looked for and did not find instead."""
    # the paths it lists are absolute: another checkout's listing names another checkout's files
    job = digest(json.dumps([flags, str(doc), str(cwd), digest(config)]).encode())
    inputs = digest(json.dumps([doc.read_bytes().decode(errors="replace"), STAMP]).encode())
    if job in LISTINGS and LISTINGS[job]["inputs"] != inputs and FAST:
        SKIPPED.append("listings")  # the last listing, stale: the whole build lists again
    elif LISTINGS.get(job, {}).get("inputs") != inputs:
        if (job, inputs) in STUCK:
            return []
        engine = " ".join(flags[1::2])
        try:
            done = proc([str(satex), *flags, "query", "files", "-f", str(doc), "--format", "json"],
                        cwd=cwd, env=env, capture_output=True, text=True, timeout=LISTING_SECONDS)
        except subprocess.TimeoutExpired:  # one document that does not end must not hold the build
            STUCK.add((job, inputs))
            FAULTS.append(f"{Path(doc).name} ({engine}) listed no files within {LISTING_SECONDS} s")
            print(f"playground: {FAULTS[-1]}", file=sys.stderr)
            return []
        if not done.stdout.strip():  # stopped or crashed: nothing to remember
            FAULTS.append(f"{Path(doc).name} ({engine}) listed no files (exit {done.returncode})")
            print(f"playground: {FAULTS[-1]}", file=sys.stderr)
            return []
        names = [entry.get("path") or f"?{entry['file']}" for entry in json.loads(done.stdout) if "path" in entry or entry.get("kind") == "absent"]
        names = [n for n in names if "\0" not in n]  # a document can look for any text, no file has this one
        # no file has such a name: satex let a mark of its own out
        FAULTS.extend(f"{Path(doc).name} ({engine}) lists {n!r}" for n in names if not n.isprintable())
        LISTINGS[job] = {"inputs": inputs, "paths": [n for n in names if n.isprintable()]}
        save_listings(30)
    paths = LISTINGS[job]["paths"]
    return [e[1:] for e in paths if e.startswith("?")] if absent else [e for e in paths if not e.startswith("?")]


def kpsewhich(names, cwd):
    """Where TeX Live has each of `names`: name -> path, for those it has."""
    names = [n for n in names if n]
    found = subprocess.run(["kpsewhich", *names], cwd=cwd, capture_output=True, text=True).stdout.split() if names else []
    return {Path(p).name: Path(p).resolve() for p in found}


MINIFY, SCRATCH = True, None
ESBUILD = None


def esbuild():
    """The esbuild binary already installed (ESBUILD, PATH or the VS Code extension's node_modules), or None."""
    global ESBUILD
    if ESBUILD is None:
        found = os.environ.get("ESBUILD") or shutil.which("esbuild")
        local = ROOT / "editors/vscode/node_modules/.bin/esbuild"
        ESBUILD = found or (str(local) if local.is_file() else "")
        if not ESBUILD:
            print("minify: no esbuild found, scripts and styles stay as written", file=sys.stderr)
    return ESBUILD or None


def script(name):
    """A site script as the browser runs it: the `.js` file, or its `.ts` source transpiled by esbuild (types stripped, one IIFE)."""
    ts = SITE / (Path(name).stem + ".ts")
    if not ts.is_file():
        return (SITE / name).read_bytes()
    tool = esbuild()
    if not tool:
        sys.exit(f"esbuild is needed to transpile {ts.name}")
    return subprocess.run([tool, "--loader=ts", "--format=iife", "--log-level=error"], input=ts.read_bytes(), capture_output=True, check=True).stdout


def minify_js(code, name):
    """(minified code, source map) of a script, or (code, None) without esbuild. The map embeds the source."""
    tool = esbuild()
    if not tool:
        return code, None
    with tempfile.TemporaryDirectory(dir=SCRATCH) as tmp:
        src, dst = Path(tmp) / name, Path(tmp) / "o.js"
        src.write_bytes(code)
        subprocess.run([tool, "--minify", "--sourcemap=external", "--legal-comments=none", "--log-level=error", f"--outfile={dst}", str(src)],
                       capture_output=True, check=True)
        out = dst.read_bytes()
        out = re.sub(rb"\n?//# sourceMappingURL=[^\n]*\n?$", b"", out)
        return out, (Path(str(dst) + ".map")).read_bytes()


def minify_css(code):
    tool = esbuild()
    if not tool:
        return code
    return subprocess.run([tool, "--minify", "--loader=css", "--log-level=error"], input=code, capture_output=True, check=True).stdout


HTML_TOKEN = re.compile(r"(<(pre|textarea|script|style|code)\b.*?</\2\s*>|<!--.*?-->|<[a-zA-Z/!](?:\"[^\"]*\"|'[^']*'|[^>\"'])*>)", re.S | re.I)


def minify_html(text):
    """Whitespace runs between tags become one space, comments go. Attributes, <pre>, <code>, <textarea>, <script> and <style> stay as written."""
    if not MINIFY:
        return text
    parts = HTML_TOKEN.split(text)
    out = []
    for i in range(0, len(parts), 3):
        out.append(re.sub(r"\s+", " ", parts[i]))
        if i + 1 < len(parts):
            out.append("" if parts[i + 1].startswith("<!--") else parts[i + 1])
    return "".join(out)


def minify_script(code):
    """A script embedded in a manifest: minified, no map."""
    return minify_js(code.encode(), "worker.js")[0].decode() if MINIFY else code


def environment_defaults():
    """The script line that sets `satexConfig` to the schema's defaults, which a run's `satex/names` replaces."""
    settings = json.loads((ROOT / "satex.schema.json").read_text())["properties"]
    config = {
        "math_environments": settings["conventions"]["properties"]["completion"]["properties"]["math_environments"],
        "verbatim": settings["lints"]["properties"]["early"]["properties"]["verbatim"],
    }
    defaults = {key: node["default"] for key, node in config.items()}
    return f"self.satexConfig={json.dumps(defaults)};\n".encode()


def emit(out, name, data):
    """Writes `data` under a content-addressed name, so it can be cached forever.
    Scripts and styles are minified first, the hash is of the shipped bytes, a script gets a source map beside it."""
    stem, ext = name.split(".", 1)
    smap = None
    if MINIFY and ext == "js":
        data, smap = minify_js(data, Path(name).name)
    elif MINIFY and ext == "css":
        data = minify_css(data)
    path = f"{stem}-{digest(data)}.{ext}"
    (out / path).parent.mkdir(parents=True, exist_ok=True)
    if smap:
        data += f"\n//# sourceMappingURL={Path(path).name}.map\n".encode()
        (out / f"{path}.map").write_bytes(smap)
    (out / path).write_bytes(data)
    return path


def emit_local(out, name, data):
    """emit(), plus, under `--from-disk`, a classic script setting the file as base64: a page opened
    from disk can neither fetch it nor hand its URL to a worker."""
    path = emit(out, name, data)
    if FROM_DISK:
        (out / f"{path}.js").write_text(f'(self.SATEX_FILES ||= {{}})["{path}"] = "{base64.b64encode(data).decode()}";\n')
    return path


# What makes up the site's playground and analyzer. Tests beside the site's sources ship nothing.
SHIPPED = ["src", "crates", "build.rs", "Cargo.lock", "samples", "doc/site", ":(exclude)doc/site/*test.mjs", ":(exclude)doc/site/chaos.mjs"]


def version(cargo):
    """The crate's version, starred when what the site ships differs from that release's tag.
    Only `SHIPPED` counts: the release's changelog, docs and CI earn no star. No tag here: a star."""
    git = lambda *a: subprocess.run(["git", *a], cwd=ROOT, capture_output=True, text=True)
    tag = f"v{cargo['version']}"
    changed = git("diff", "--name-only", tag, "--", *SHIPPED)
    if changed.returncode == 0 and not changed.stdout.strip():
        return cargo["version"], "this release"
    described = git("describe", "--tags", "--dirty").stdout.strip()
    return f"{cargo['version']}*", f"pre-release: built from {described or 'an untagged tree'}, not the release itself"


def pages():
    """Repository Markdown -> site path: the README is the guide, wiki pages live under wiki/."""
    table = {"README.md": "guide.html", "SEMANTICS.md": "SEMANTICS.html",
             "doc/chktex-coverage.md": "chktex-coverage.html", "doc/developing.md": "developing.html", "doc/credits.md": "credits.html", "CHANGELOG.md": "changelog.html"}
    for md in sorted((ROOT / "doc/wiki").glob("*.md")):
        if not md.name.startswith("_"):
            table[f"doc/wiki/{md.name}"] = f"wiki/{md.stem}.html"
    return table


def wiki(table):
    """GitHub wiki page names, as `Chktex-Coverage` or `Home`, to site pages."""
    return {Path(src).stem.lower(): dst for src, dst in table.items()} | {"home": "guide.html"}


def sidebar_text(table):
    """The wiki's _Sidebar.md without its entries for pages satex-doc has yet to write: a new template
    must not stop the site."""
    by_name, kept = wiki(table), []
    for line in (ROOT / "doc/wiki/_Sidebar.md").read_text().splitlines():
        name = m[1].lower() if (m := re.match(r"\s*- \[[^\]]+\]\(([\w-]+)(?:#[^)]*)?\)", line)) else None
        if name and name not in by_name:
            print(f"playground: no page {name} yet, left out of the navigation. `satex-doc` writes it", file=sys.stderr)
            continue
        kept.append(line)
    return "\n".join(kept)


def sidebar(table):
    """The wiki's sidebar, its GitHub wiki names resolved to site pages."""
    by_name = wiki(table)
    text = sidebar_text(table)
    text = re.sub(r"<img[^>]*>\s*", "", text)

    def target(m):
        name, _, anchor = m.group(2).partition("#")
        dst = by_name.get(name.lower())
        if dst is None:
            return m.group(0)
        return f"[{m.group(1)}](@ROOT@{dst}{'#' + anchor if anchor else ''})"
    return re.sub(r"\[([^\]]*)\]\(([^)\s]+)\)", target, text)


def page_names(table):
    """Each page's one name, the sidebar's: its tab's title and its group in the docs search."""
    return {dst: name for name, dst in re.findall(r"\[([^\]]+)\]\(@ROOT@([^)#]+)\)", sidebar(table))}


def chapters(table):
    """The sidebar's groups on how it works and what it computes, in reading order: (title, site page)."""
    block = sidebar_text(table).split("How it works**", 1)[1]
    by_name = wiki(table)
    return [(m[1], by_name[m[2].split("#")[0].lower()]) for m in re.finditer(r"^- \[([^\]]+)\]\(([^)]+)\)", block, flags=re.M)]


def chapter_nav(dst, order):
    """The strip above and below a chapter of the semantics: where it stands, the previous and the next one."""
    pages_ = [d for _, d in order]
    if dst not in pages_:
        return ""
    i, root = pages_.index(dst), "../" * dst.count("/")
    link = lambda j, arrow: f'<a href="{root}{order[j][1]}">{arrow}</a>' if 0 <= j < len(order) else ""
    return (f'<nav class="chapters" aria-label="chapters of the semantics"><span>Chapter {i + 1} of {len(order)}</span>'
            f'{link(i - 1, "&larr; " + html.escape(order[i - 1][0].split(":")[0]) if i else "")}'
            f'{link(i + 1, html.escape(order[i + 1][0].split(":")[0]) + " &rarr;" if i + 1 < len(order) else "")}</nav>')


# Mermaid's one-file bundle, served by the site itself: fetched at build time and pinned by digest (`page` sets the address).
MERMAID_PACKAGE = ("https://registry.npmjs.org/mermaid/-/mermaid-11.4.1.tgz", "ec7b61b391aaa24bf666fd20e48d0a626eeb4a95b95bc6b3016a122d7f0bc2af")
MERMAID = ('<script src="#mermaid"></script><script>'
           'mermaid.initialize({ startOnLoad: false, theme: "neutral", flowchart: { nodeSpacing: 18, rankSpacing: 46, padding: 8, subGraphTitleMargin: { top: 4, bottom: 10 }, curve: "basis", useMaxWidth: matchMedia("(max-width: 52rem)").matches } }); mermaid.run();</script>')
# the four kinds of node of the wiki's pictures: the site colours them by its theme (style.css), GitHub by these lines
THEMED = re.compile(r"^ *classDef (?:src|open|out|ty-\w+) .*\n?", re.M)


def markdown(text):
    """The page's HTML; a Mermaid block becomes a diagram drawn in the browser."""
    # GitHub's math in the form older pandocs know too
    text = re.sub(r"(?ms)^```math\n(.*?)^```$", r"$$\1$$", re.sub(r"\$`([^`\n]+)`\$", r"$\1$", text))
    body = run("pandoc", "-f", "gfm+tex_math_dollars", "-t", "html5", "--mathml", "--syntax-highlighting=none", "--wrap=none", input=text)
    body, charts = re.subn(r'<pre class="mermaid"><code>(.*?)</code></pre>', lambda m: f'<pre class="mermaid">{THEMED.sub("", m[1])}</pre>', body, flags=re.S)
    # a film moves in the page, where site.ts steps it, and both it and the architecture take the theme's colours
    def drawn(m):
        svg = ROOT / "doc/wiki/img" / m[1]
        text = svg.read_text() if svg.is_file() else ""
        return text if re.search(r'class="(film|map)"', text) else m[0]
    body = re.sub(r'<img src="img/([\w-]+\.svg)"[^>]*>', drawn, body)
    return body + MERMAID if charts else body


def tex_blocks(body, satex, work):
    """The page's TeX blocks coloured, each command with its card (`data-cs`), and under each what SaTeX computes of it:
    the text it typesets and the errors TeX raises. A fragment runs as the body of an article, one that ends in `\\bye` in
    plain TeX on pdfTeX, as the wiki's own examples do (`tex` lacks its primitives)."""
    def computed(source):
        whole, plain = "\\documentclass" in source, "\\bye" in source
        # a line of a package reads `@` as a letter
        letters = "\\makeatletter" if re.search(r"\\[A-Za-z]*@", source) and "\\catcode" not in source and "\\makeat" not in source else ""
        first = 0 if whole else 1
        text = (source if whole else f"% !TeX program = pdftex\n{source}\n" if plain
                else f"\\documentclass{{article}}\\begin{{document}}{letters}\n{source}\n\\end{{document}}\n")
        dir = work / "blocks" / digest(text.encode())
        dir.mkdir(parents=True, exist_ok=True)
        (dir / "block.tex").write_text(text)
        env = dict(os.environ, SATEX_CACHE=str(work / f"cache-{KERNELS[0][0]}"))
        ask = lambda *a: json.loads(proc([str(satex), *a, "-f", "block.tex", "--format", "json"], cwd=dir, env=env, capture_output=True, text=True).stdout or "[]")
        own = lambda r: r.get("line") and Path(str(r.get("path") or r.get("file"))).name == "block.tex"
        texts = [r["detail"] for r in ask("query", "typeset") if r.get("kind") == "paragraph" and own(r) and r.get("detail")]
        errors = [(r["line"] - first, r["message"]) for r in ask("lint") if r.get("severity") == "error" and own(r)]
        return texts, errors

    def block(m):
        source = html.unescape(m[1]).rstrip("\n")
        lines = "\n".join(tex_html(l, n) for n, l in enumerate(source.split("\n")))
        pre = f'<pre class="tex"><code>{lines}</code></pre>'
        if satex is None:
            return pre
        texts, errors = memo(work, "block", [source, inspect.getsource(tex_blocks)], lambda: computed(source), key=VIEW, later=([], []))
        said = [f'typesets {" ¶ ".join(f"<samp>{html.escape(t)}</samp>" for t in texts)}'] if texts else []
        # a message's `\\name` in code, as the findings show it
        coded = lambda t: re.sub(r"`([^`]+)`", r"<code>\1</code>", html.escape(t))
        said += [f'<span class="f-error">line {n}: {coded(t)}</span>' for n, t in errors]
        return f'<figure class="snip">{pre}<figcaption><b>SaTeX</b> {" · ".join(said)}</figcaption></figure>' if said else pre
    return re.sub(r'<pre class="(?:tex|latex)"><code>(.*?)</code></pre>', block, body, flags=re.S)


def code_blocks(body):
    """The page's other code (YAML, shell, JSON, …) coloured by pandoc in the editor's token classes, one call a page."""
    found = re.compile(r'<pre class="(yaml|bash|sh|js|json|lua|rust|toml)"><code>(.*?)</code></pre>', re.S)
    blocks = found.findall(body)
    if not blocks:
        return body
    fence = "`" * 8
    text = "\n\n".join(f"{fence}{lang}\n{html.unescape(code).rstrip(chr(10))}\n{fence}" for lang, code in blocks)
    shown = run("pandoc", "-f", "gfm", "-t", "html5", "--wrap=none", input=text)
    lines = [re.sub(r'<span id="cb[\d-]+"><a [^>]*></a>(.*?)</span>(?=\n|$)', r"\1", c, flags=re.S)
             for c in re.findall(r'<code class="sourceCode[^"]*">(.*?)</code></pre></div>', shown, flags=re.S)]
    assert len(lines) == len(blocks), "pandoc coloured another number of blocks"
    tokens = {"co": "com", "st": "str", "ch": "str", "ss": "str", "vs": "str", "fu": "cmd", "ex": "cmd", "bu": "cmd", "at": "arg", "kw": "br",
              "cf": "def", "dv": "num", "fl": "num", "bn": "num", "cn": "atom", "va": "atom", "dt": "atom"}
    colour = lambda c: re.sub(r'<span class="(\w\w)">', lambda m: f'<span class="tok-{tokens[m[1]]}">' if m[1] in tokens else "<span>", c)
    done = iter(lines)
    return found.sub(lambda m: f'<pre class="{m[1]}"><code>{colour(next(done))}</code></pre>', body)


def search_sections(dst, title, body):
    """The sections of a page for the docs search: address, page title, heading, text. A section runs from one heading
    to the next."""
    # a table's row is a sentence of its own, else its last cell runs into the next row's first
    plain = lambda t: re.sub(r"\s+", " ", html.unescape(re.sub(r"<[^>]+>", " ", t.replace("</tr>", "; ")))).strip()
    body = re.sub(r"<(script|style|svg|nav|button)\b.*?</\1>|<a class=\"self\".*?</a>|<!--.*?-->", " ", body, flags=re.S)
    parts = re.split(r"(<h[1-4]\b[^>]*>.*?</h[1-4]>)", body, flags=re.S)
    sections = [[dst, title, "", plain(parts[0])]]
    for head, text in zip(parts[1::2], parts[2::2]):
        level, at = head[2], re.match(r'<h\d\b[^>]*\bid="([^"]*)"', head)
        if level == "1" or not at:
            # no address of its own: part of the section before it
            sections[-1][3] = f"{sections[-1][3]} {plain(head) if level != '1' else ''} {plain(text)}".strip()
        else:
            sections.append([f"{dst}#{at[1]}", title, plain(head), plain(text)])
    return [s for s in sections if s[2] or s[3]]


# A folder under someone's home: what a published page must not name. `web_user` is the browser's own, `runner` the build machine's.
HOME_FOLDER = re.compile(r"(?<![\w.-])(?:/home/|/Users/|[A-Za-z]:\\+Users\\+)(?!(?:web_user|runner)\b)[\w.-]+[/\\]")
PUBLISHED_TEXT = {".html", ".js", ".css", ".json", ".svg", ".txt", ".xml", ".map", ".yaml"}


def check_published(out):
    bad = []
    for f in sorted(out.rglob("*")):
        if f.suffix in PUBLISHED_TEXT and f.is_file() and (found := HOME_FOLDER.search(f.read_text(errors="replace"))):
            bad.append(f"{f.name} names {found[0]}")
    if bad:
        raise sem.Missing("; ".join(bad[:8]))


def bind_commit_links(body):
    """Each commit link on the line of the word before it, never alone on one."""
    return re.sub(r'(?<=\S)(?<!<p>)(?<!<li>)\s+(?=<a href="[^"]*/(?:commit|compare)/)', "\xa0", body)


def check_chrome(out, database):
    """Every page has the same header with the version and the navigation, the same footer, and names the browser's
    search. Draw stands alone to embed, `texlive/` only leads on, `play/texfiles/` is no page of the site."""
    bad, seen = [], {}
    for f in sorted(out.rglob("*.html")):
        name = f.relative_to(out).as_posix()
        if name == "texlive/index.html" or name.startswith("play/texfiles/"):
            continue
        text, root = f.read_text(), "../" * name.count("/")
        if database and not re.search(rf'<link\b[^>]*rel="?search"?[^>]*href="?{re.escape(root)}opensearch\.xml', text):
            bad.append(f"{name} does not name opensearch.xml")
        if name == "draw/index.html":
            continue
        for part, mark in (("header", 'class="?top'), ("footer", "")):
            found = [m for m in re.findall(rf"<{part}\b.*?</{part}>", text, re.S) if re.search(mark, m) and (mark or "MIT license" in m)]
            if len(found) != 1:
                bad.append(f"{name} has {len(found)} of the site's {part}s")
                continue
            # one page's from another's: the way to the root, and the mark of the page shown
            plain = re.sub(r"\s+", " ", re.sub(rf'((?:href|src)="?){re.escape(root)}(?![\x22#]|\.\./|https?:)', r"\1/", re.sub(r' aria-current="?page"?| data-season="[^"]*"', "", found[0])))
            first, was = seen.setdefault(part, (name, plain))
            if plain != was:
                bad.append(f"the {part} of {name} is not that of {first}")
            if part == "header" and database and "db/index.html" not in plain:
                bad.append(f"{name} has no Database in its header")
    if bad:
        raise sem.Missing(f"{len(bad)} pages without the site's frame, e.g. " + "; ".join(bad[:8]))


def rewrite(body, source, table, homepage, repo, out, root):
    """Points links at the site: Markdown pages to their HTML, the site's own
    absolute URLs to relative ones, repository files to copies or GitHub."""
    base = Path(source).parent
    site_pages = {dst.removesuffix(".html"): dst for dst in table.values()}
    wiki_names = wiki(table)

    def fix(m):
        attr, url = m.group(1), html.unescape(m.group(2))
        if url.startswith(homepage):
            rest, _, anchor = url[len(homepage):].partition("#")
            if rest.strip("/") in ("db", "texlive"):
                return f'{attr}="{root}db/index.html{"#" + anchor if anchor else ""}"' if TEXLIVE else m.group(0)
            dst = site_pages.get(rest.strip("/"), "index.html" if not rest.strip("/") else rest)
            return f'{attr}="{root}{dst}{"#" + anchor if anchor else ""}"'
        if re.match(r"^[a-z]+:|^#|^/", url):
            return m.group(0)
        path, _, anchor = url.partition("#")
        resolved = os.path.normpath(base / path).replace(os.sep, "/")
        anchor = "#" + anchor if anchor else ""
        if resolved in table:
            return f'{attr}="{root}{table[resolved]}{anchor}"'
        if "." not in path and "/" not in path and path.lower() in wiki_names:  # a GitHub wiki link
            return f'{attr}="{root}{wiki_names[path.lower()]}{anchor}"'
        if (ROOT / resolved).is_file() and not resolved.endswith(".md"):
            (out / resolved).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(ROOT / resolved, out / resolved)
            return f'{attr}="{root}{resolved}{anchor}"'
        kind = "tree" if (ROOT / resolved).is_dir() else "blob"
        if resolved.startswith(".."):  # GitHub-relative, as `../../releases`
            return f'{attr}="{repo}/{url.lstrip("./")}"'
        return f'{attr}="{repo}/{kind}/main/{resolved}{anchor}"'
    return re.sub(r'\b(href|src)="([^"]*)"', fix, body)


def strip_banner(text):
    """Drops the generated marker and the centered wordmark the header already shows."""
    text = re.sub(r"^<!--.*?-->\s*", "", text, flags=re.S)
    return re.sub(r'^<p align="center"><a href="[^"]*"><img [^>]*></a></p>\s*', "", text)


def title_of(text):
    m = re.search(r"^# (.+)$", text, flags=re.M)
    return m.group(1).strip() if m else "satex"


def intro(text):
    """The README's block between its first two rules (who makes SaTeX, and how), with its link
    definitions. The opening above the first rule says what the landing page's hero already does."""
    refs = "\n".join(re.findall(r"^\[[^\]]+\]: .*$", text, flags=re.M))
    return strip_banner(text).split("\n----", 2)[1] + "\n\n" + refs


def section(text, heading):
    """The README section under `## heading`, up to the next heading or `<details>`."""
    body = text.split(f"\n## {heading}\n", 1)[1]
    return re.split(r"\n(?:#+ |<details>)", body, maxsplit=1)[0].strip()


def install(text):
    """The README's install and editor sections, for the landing page."""
    return section(text, "Install") + "\n\n" + section(text, "Editor integration")


def logo(work):
    """doc/logo/logo.tex, typeset and converted to SVG without its white page.
    Pages: 3 the wordmark, 4 and 5 the tagline's lines (shown side by side, as page 2), 6 the plain name."""
    shutil.copy2(ROOT / "doc/logo/logo.tex", work / "logo.tex")
    run("pdflatex", "-interaction=nonstopmode", "-halt-on-error", "logo.tex", cwd=work)
    svgs = {}
    for page, name in (("3", "mark"), ("4", "line1"), ("5", "line2"), ("6", "name")):
        run("pdftocairo", "-svg", "-f", page, "-l", page, "logo.pdf", f"logo-{name}.svg", cwd=work)
        text = (work / f"logo-{name}.svg").read_text()
        # the white page and the line's near-white backdrop go: the logo sits on the page's own background
        svgs[name] = re.sub(r'<path[^>]*fill="rgb\(9[5-9][.\d]*%, 9[5-9][.\d]*%, (?:9[5-9][.\d]*|100)%\)"[^>]*/>|<path[^>]*fill="rgb\(100%, 100%, 100%\)"[^>]*/>', "", text).encode()
    run("pdftocairo", "-png", "-f", "6", "-l", "6", "-singlefile", "-transp", "-scale-to", "64", "logo.pdf", "favicon", cwd=work)
    # the favicon follows the browser's scheme: dark text on light, light on dark
    style = "<style>*{fill:#14213d}@media (prefers-color-scheme:dark){*{fill:#f2f4f8}}</style>"
    svgs["favicon"] = re.sub(rb"(<svg[^>]*>)", lambda m: m.group(1) + style.encode(), svgs["name"], count=1)
    svgs["favpng"] = (work / "favicon.png").read_bytes()
    return svgs


EXAMPLES = SITE / "examples"


def roots(samples):
    # a LaTeX document, or one whose magic comment names its engine (a plain TeX file)
    root = lambda t: "\\documentclass" in t or re.search(r"^%\s*!T[eE]X\s+(?:TS-)?program\s*=", t, re.M)
    # an example package is a document of its own: SaTeX reads it as one
    packages = samples.glob("*.sty") if samples == EXAMPLES else ()
    return sorted([p.name for p in samples.glob("*.tex") if root(p.read_text(errors="replace"))]) + sorted(p.name for p in packages)


@functools.cache
def files_beside():
    """`{document: the files it reads}`, by `satex query files` of each."""
    environment = dict(os.environ)
    return {
        doc: {(doc.parent / f).resolve() for f in files_read(SATEX, KERNELS[0][2], doc, doc.parent, environment)}
        for doc in sources()
    }


def carried():
    """The examples an example package brings: each document that reads it, offered with it and not on its own."""
    packages = {path.resolve(): path.name for path in EXAMPLES.glob("*.sty")}
    examples = {doc.name: read for doc, read in files_beside().items() if doc.parent == EXAMPLES and doc.suffix == ".tex"}
    return {name: packages[path] for name, read in examples.items() for path in sorted(read & packages.keys())}


def runs_on(kernel, doc):
    """Whether the build reads `doc` with `kernel`: one whose magic comment asks for pdfLaTeX has that kernel only."""
    return kernel == "pdftex" or not re.search(r"^%\s*!T[eE]X\s+program\s*=\s*pdflatex", doc.read_text(errors="replace"), re.M)


def sources():
    """The documents the playground offers: the site's examples, then the repository's samples."""
    out = [EXAMPLES / n for n in roots(EXAMPLES)] + [ROOT / "samples" / n for n in roots(ROOT / "samples")]
    # the playground keys its documents by name
    twice = sorted({d.name for d in out if [e.name for e in out].count(d.name) > 1})
    if twice:
        sys.exit(f"build.py: an example and a sample share a name: {', '.join(twice)}")
    return out


# The kernels the playground offers: a name, a label, the flags that select it.
# pdfTeX comes with the page; each other one is a bundle of its own, fetched when chosen.
KERNELS = [("pdftex", "pdfTeX", ["--set", "engine=pdftex"]), ("xetex", "XeTeX", ["--set", "engine=xetex"]),
           ("plain", "plain TeX", ["--set", "engine=tex", "--set", "kernel=plain"]),
           ("luatex", "LuaTeX", ["--set", "engine=luatex"])]
# Each kernel's format family, as its cache files are named (`format-<family>-<key>-<hash>.postcard`): its archive
# holds that format alone, whatever other kernels a run of its sample built (a lint rule's run under another engine).
FORMAT_FAMILY = {"pdftex": "pdftex", "xetex": "xetex", "plain": "tex-plain", "luatex": "luahbtex"}
# Engines offered on another kernel's bundle, never built or run on their own: (id, label, the kernel they use).
# satex has no ConTeXt kernel to read, so ConTeXt runs on LuaTeX's.
ALIASES = [("context", "ConTeXt", "luatex")]
# Kernels that are offered but flagged, with the badge and the plain statement shown in the menu.
EXPERIMENTAL = {"luatex": ("experimental", "Experimental. LaTeX documents run on the LuaTeX engine model. Lua code (\\directlua, luacode) is not executed, only modelled, "
                           "and fontspec and other LuaTeX-only packages may report spurious findings."),
                "context": ("experimental", "Experimental. Runs on the LuaTeX bundle. satex does not interpret the ConTeXt kernel: it recognizes \\starttext documents "
                            "and models the LuaTeX primitives, so ConTeXt commands are unknown and findings may be spurious or missing.")}
# Listed, not offered: why each one is missing.
UNAVAILABLE = []


SAMPLE = "thesis.tex"  # the document the playground opens with: the first download holds what it reads


def file_of(name):
    """The file a package (`name`) or class (`name.cls`) is."""
    return name if name.endswith(".cls") else f"{name}.sty"


def most_used():
    """packages.txt's section of the most used: each gets cache entries, loaded by an example or not."""
    section = re.search(r"^# the most used.*\n((?:[^#\n].*\n)+)", (SITE / "packages.txt").read_text(), re.M)
    return section.group(1).split() if section else []


def probe_doc(probes, name):
    stem = name.removesuffix(".cls")
    head = f"\\documentclass{{{stem}}}" if name.endswith(".cls") else f"\\documentclass{{article}}\n\\usepackage{{{stem}}}"
    # Not `{stem}.tex`: a package that `\input`s its own name (chemfig.sty reads chemfig.tex) would read the probe.
    doc = probes / f"probe-{stem}.tex"
    doc.write_text(head + "\n\\begin{document}\nText.\n\\end{document}\n")
    return doc


# The page's server keeps each call's arguments (completion reads them). A cache recorded without them serves no
# such run: the browser then read every package of the sample again (~8 s).
AS_SERVER = ["--set", "record_arguments=true"]


# Kernels: the sample's files and the cache entries of running it. A kernel's
# cache directory stays from the last build: satex rebuilds what this binary cannot use, and
# `cache export` writes only the valid entries.
def kernel_caches(satex, work, project, kernel, flags):
    # The kernel's archive holds the format and what the sample loads, nothing else: the shared
    # directory gathers every package any run met, which would ship with the first download.
    shared, alone = work / f"cache-{kernel}", work / f"cache-{kernel}-sample"
    archive = work / f"satex-cache-{kernel}.bin"
    stamp = archive.with_suffix(".key")
    texts = [(project / n).read_text() for n in [SAMPLE, *projects()[SAMPLE]]]
    want = f"{KEY} {digest(json.dumps([FORMAT_FAMILY[kernel], SAMPLE, *texts, *AS_SERVER]).encode())}"
    built = stamp.read_text() if stamp.is_file() else None
    if archive.is_file() and built == want:
        return archive
    # A fast pass keeps another kernel's last archive (the page rebuilds what this binary cannot use),
    # never pdfTeX's: its kernel is what the first visit analyzes with, minutes to build in the browser.
    if FAST and archive.is_file() and kernel != "pdftex":
        SKIPPED.append("kernel caches")
        return archive
    shutil.rmtree(alone, ignore_errors=True)
    alone.mkdir(parents=True)
    shared.mkdir(parents=True, exist_ok=True)
    own = f"format-{FORMAT_FAMILY[kernel]}-"
    for f in shared.glob(own + "*"):
        shutil.copy2(f, alone / f.name)
    kenv = dict(os.environ, SATEX_CACHE=str(alone))
    proc([str(satex), *flags, *AS_SERVER, "lint", "-f", SAMPLE], cwd=project, env=kenv, capture_output=True, check=False)
    # another kernel's format the sample's run built (XeTeX's, ~25 MB) is no part of this one's first download
    for f in alone.glob("format-*"):
        if not f.name.startswith(own):
            f.unlink()
    run(str(satex), "cache", "export", str(archive), env=kenv)
    stamp.write_text(want)
    # a format built here keeps the shared directory warm for the next build
    for f in alone.glob("format-*"):
        if not (shared / f.name).exists():
            shutil.copy2(f, shared / f.name)
    return archive


def cache_files(data):
    """The files of a `satex cache export` archive, by their path in the browser's cache directory: there they are in
    place, no run of satex imports them. None of another build's archive, which the page would download for nothing.
    crates/cli/src/cli/cache/archive.rs `Archive` in postcard: the magic, the key and a list of names with their bytes, each
    behind its length as a varint."""
    at = 0
    def number():
        nonlocal at
        n = shift = 0
        while True:
            n, at, shift = n | (data[at] & 0x7F) << shift, at + 1, shift + 7
            if not data[at - 1] & 0x80:
                return n
    def piece():
        nonlocal at
        size = number()
        at += size
        return data[at - size:at]
    _, key = piece(), piece().decode()
    return {f"/cache/{piece().decode()}": piece() for _ in range(number())} if key == KEY else {}


def in_place(files):
    """`files` of a bundle with its cache archives unpacked ([`cache_files`])."""
    return {p: d for path, data in files.items() for p, d in (cache_files(data) if path.endswith("/satex-cache.bin") else {path: data}).items()}


def bundle(satex, work, listings_only=False):
    """What the browser downloads, by the same steps for every kernel and package.
    A kernel's bundle: the TeX files the default sample reads, laid out like texmf-dist,
    and the cache entries (`satex cache export`) running it builds. A package's or class's
    bundle, for each kernel: the files and cache entries a document loading it adds to those,
    less what the bundles of the packages it loads itself hold (its `needs`).
    Returns the kernels' file tables, the packages' entries, the sample names and the project."""
    docs = sources()
    dist = Path(run("kpsewhich", "-var-value", "TEXMFDIST").strip()).resolve()
    tree, project, probes = work / "texmf.bundle", work / "work", work / "probes"
    for d in (tree, project, probes):
        shutil.rmtree(d, ignore_errors=True)
    probes.mkdir(parents=True)
    env = dict(os.environ, SATEX_CACHE=str(work / "cache-install"))
    bundled = lambda p: f"/texmf.bundle/{p.relative_to(dist).as_posix()}"

    metrics = {p.stem: p for p in dist.glob("fonts/tfm/**/*.tfm")}

    @functools.cache
    def fonts_named(path):
        """The metrics of every size a font table in `path` names (amsmath's `<8>cmex8`): one document reads a few of them."""
        if path.suffix not in (".sty", ".cls", ".fd", ".def", ".ltx"):
            return set()
        tables = re.findall(r"\\DeclareFontShape(.*?)(?:\n\s*\n|\Z)", path.read_text("latin-1"), re.S)
        return {metrics[n] for t in tables for n in re.findall(r"[A-Za-z][\w-]*", t) if n in metrics}

    def listed(job):
        flags, doc, cwd = job
        read = {(cwd / e).resolve() for e in files_read(satex, flags, doc, cwd, env) if (cwd / e).resolve().is_relative_to(dist)}
        # a file it looked for that TeX Live has goes with it too: without it the playground's run takes another path
        read |= {p for p in kpsewhich(files_read(satex, flags, doc, cwd, env, absent=True), work).values() if p.is_relative_to(dist)}
        # What another option would read instead (`[11pt]`: size11.clo for size10.clo, `\Large\bfseries`:
        # cmbx12.tfm for cmr10.tfm): the files of the same kind beside each one read. Classes, packages,
        # documents, ConTeXt's macros, hyphenation patterns and pictures load by name.
        by_name = (".sty", ".cls", ".tex", ".ltx", ".mkii", ".pat", ".pdf", ".png", ".jpg")
        option = lambda p: (p.relative_to(dist).parts[0] == "tex" and p.suffix not in by_name) or p.suffix in (".tfm", ".vf")
        # A package's own images (mwe's example-image): \includegraphics finds them on the tree's ls-R.
        images = {q for p in read if p.suffix == ".sty" for q in p.parent.iterdir() if q.suffix in (".pdf", ".png", ".jpg")}
        return read | images | {m for p in read for m in fonts_named(p)} | {q for p in read if option(p) for q in p.parent.glob(f"*{p.suffix}")}

    absent = {}
    reads = {}  # (kernel, document or package) -> the distribution files it reads
    # Names the installation has (test fixtures' names are not); plain TeX loads no LaTeX package.
    installed = lambda names: [n for n in names if file_of(n) in set(Path(p).name for p in subprocess.run(
        ["kpsewhich", *map(file_of, names)], capture_output=True, text=True).stdout.split())] if names else []
    probe = lambda names: [(kernel, flags, name) for kernel, _, flags in KERNELS if kernel != "plain" for name in names]

    def listing(job):
        kernel, flags, it = job
        return listed((flags, it, ROOT) if isinstance(it, Path) else (flags, probe_doc(probes, it), probes))

    def take(jobs, label):
        done = parallel(label, jobs, listing)
        save_listings()
        for (kernel, _, it), paths in zip(jobs, done):
            if isinstance(it, Path):
                reads[(kernel, it.name)] = paths
            elif file_of(it) in {p.name for p in paths}:
                reads[(kernel, it)] = paths
            else:
                absent.setdefault(kernel, []).append(it)

    # The listed packages go beside the examples; the packages an example reads besides go after.
    listed_names = installed(package_names())
    take([(kernel, flags, doc) for kernel, _, flags in KERNELS for doc in docs if runs_on(kernel, doc)] + probe(listed_names), "[4/4] files read by examples and packages")
    more = installed(list(dict.fromkeys(sorted(f"{p.stem}.cls" if p.suffix == ".cls" else p.stem
                                               for (_, it), paths in list(reads.items()) if it in {d.name for d in docs}
                                               for p in paths if p.suffix in (".sty", ".cls")))))
    more = [n for n in more if n not in listed_names]
    take(probe(more), "[4/4] files read by their packages")
    if listings_only:
        return
    # tikz's libraries are named in \usetikzlibrary, so every one is in its bundle, not only those a probe reads
    libraries = {q for p in dist.glob("tex/*/pgf") for q in p.rglob("*") if re.fullmatch(r"(?:tikz|pgf)library.*\.code\.tex", q.name)}
    # and beamer's themes, named in \usetheme{…}: the analysis finds and offers only files the bundle holds
    themes = {q for p in dist.glob("tex/latex/beamer") for q in p.rglob("beamer*theme*.sty")}
    for key in reads:
        if key[1] == "tikz":
            reads[key] = reads[key] | libraries
        elif key[1] == "beamer.cls":
            reads[key] = reads[key] | themes
    every = listed_names + more
    for kernel, names in absent.items():
        print(f"playground: {len(names)} packages not offered under {kernel} (they do not load there)", file=sys.stderr)
    # the code points the typeset text reads encodings through (`query.rs` `encoding_slots`)
    unicode = Path(run("kpsewhich", "tuenc.def").strip())
    for path in set().union(*reads.values()) | ({unicode.resolve()} if unicode.is_file() else set()):  # the build tree: every file any of them reads
        target = tree / path.relative_to(dist)
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(path, target)
    if (dist.parent / "release-texlive.txt").is_file():  # names the TeX Live year
        shutil.copy2(dist.parent / "release-texlive.txt", tree / "release-texlive.txt")
    # Files no listing finds (an engine or Lua reads them): bundle-extra.txt names them by tree and glob.
    extra = {}  # path in the bundle -> file
    for line in re.sub(r"#.*", "", (SITE / "bundle-extra.txt").read_text()).splitlines():
        if line.split():
            var, pattern = line.split(maxsplit=1)
            root = Path(run("kpsewhich", "-var-value", var).strip()).resolve()
            extra.update({path.relative_to(root).as_posix(): path for path in sorted(root.glob(pattern.strip())) if path.is_file()})
    for rel, path in extra.items():
        (tree / rel).parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(path, tree / rel)
    config = (SITE / "playground.yaml").read_text().replace("/texmf.bundle", str(tree))
    shutil.copytree(ROOT / "samples", project, ignore=shutil.ignore_patterns("satex.yaml"))
    for doc in docs[:len(roots(EXAMPLES))]:
        shutil.copy2(doc, project / doc.name)
    for doc in sources():
        for companion in projects()[doc.name]:
            shutil.copy2(doc.parent / companion, project / companion)
    (project / "satex.yaml").write_text(config)
    (probes / "satex.yaml").write_text(config)
    # The check: each example, run over the bundle tree as the playground runs it, looks for no file TeX Live has
    # and the tree lacks (the playground's Files view calls what it looks for "absent in TeX Live too").
    looked = parallel("[4/4] examples over the bundle", [d for d in docs if d.suffix == ".tex"],
                      lambda d: files_read(satex, KERNELS[0][2], project / d.name, project, env, config=config.encode(), absent=True))
    # a gap is a warning, never a failed build: the playground then says the file is not in the playground
    lacking = sorted({f"{d.name}: {n}" for d, names in zip([d for d in docs if d.suffix == ".tex"], looked) for n in kpsewhich(names, work)})
    if lacking:
        print(f"playground: warning: examples look for TeX Live files the bundle lacks: {', '.join(lacking)}", file=sys.stderr)

    # Packages: the files a probe document reads. The cache entries are those the examples' runs, from a
    # copy of the kernel's caches, made for a package, whichever document loaded it: a package's entry
    # holds the state of everything loaded before it, so a probe's own would rarely match a document's.
    def fresh(kernel, flags):
        """One cache archive per package or class held by the entries running every example made,
        from a copy of the kernel's caches (`satex cache export --only`)."""
        # the runs of every example: a --fast build ships no package caches (the page makes them)
        return memo(work, f"fresh-{kernel}", [kernel, flags, tree_digest(project), most_used(), AS_SERVER], lambda: fresh_run(kernel, flags),
                    key=KEY, later={}, reuse=False)

    def fresh_run(kernel, flags):
        cache = work / f"cache-docs-{kernel}"
        shutil.rmtree(cache, ignore_errors=True)
        cache.mkdir(parents=True)
        penv = dict(os.environ, SATEX_CACHE=str(cache))
        # from what ships, not from the shared directory: a package keeps its last few variants, and those of the
        # build's other runs (other configurations) there pushed out an example's, which the page then built itself
        run(str(satex), "cache", "import", str(work / f"satex-cache-{kernel}.bin"), env=penv)
        # packages.txt's first section gets entries even when no example loads them: a probe document's.
        # Not its classes: a KOMA class's entries are about 9 MiB gz each.
        first = [probe_doc(probes, n) for n in installed(most_used()) if kernel != "plain" and not n.endswith(".cls")]
        # all kernels' runs share the JOBS slots (proc), so a kernel done early leaves no core idle
        def lint(cwd, doc):
            command = [str(satex), *flags, *AS_SERVER, "lint", "-f", doc.name]
            proc(command, cwd=cwd, env=penv, capture_output=True, check=False)
        examples = [d for d in docs if runs_on(kernel, d)]
        with concurrent.futures.ThreadPoolExecutor(JOBS) as inner:
            list(inner.map(lint, [project] * len(examples) + [probes] * len(first), examples + first))
        # Runs writing one package's cache at once lose each other's variants: each example once more, one at a time,
        # its document's own cache gone, which would answer for it.
        for held_run in cache.glob("document-*"):
            held_run.unlink()
        for doc in examples:
            lint(project, doc)
        out = work / f"export-{kernel}.bin"
        held = set(json.loads(run(str(satex), "--format", "json", "cache", "export", str(out), env=penv))["holds"].values())
        archives = {}
        for stem in sorted(held):
            run(str(satex), "cache", "export", str(out), "--only", stem, env=penv)
            archives[stem] = out.read_bytes()
        out.unlink()
        shutil.rmtree(cache, ignore_errors=True)
        return archives

    # Per kernel, its caches and then the packages' from a copy of them: kernels need not wait for each other.
    both = parallel("[4/4] kernel and package caches", KERNELS, lambda k: (kernel_caches(satex, work, project, k[0], k[2]), fresh(k[0], k[2])))
    archives = [a for a, _ in both]
    ran = {k: r for (k, _, _), (_, r) in zip(KERNELS, both)}
    tables, have, names = [], set(), {d.name for d in docs}
    for (kernel, _, _), archive in zip(KERNELS, archives):
        # the sample's files, and what any example reads that no package's bundle holds (a heading's font)
        packaged = set().union(*(paths for (k, n), paths in reads.items() if k == kernel and n not in names))
        shown = set(reads[(kernel, SAMPLE)]).union(*(reads.get((kernel, d.name), set()) for d in docs)) - (packaged - set(reads[(kernel, SAMPLE)]))
        files = {bundled(p): p.read_bytes() for p in sorted(shown) if bundled(p) not in have}
        # the page starts with the first kernel and fetches the chosen one: each other bundle adds to the first alone
        have = have or set(files)
        tables.append({**files, f"/kernels/{kernel}/satex-cache.bin": archive.read_bytes()})
    kernels = [k for k, _, _ in KERNELS]

    parts = {}  # (kernel, name) -> [files, cache archive, direct needs]
    for (kernel, name) in reads:
        if name in {d.name for d in docs}:
            continue
        k = kernels.index(kernel)
        held = set(tables[0]) | set(tables[k])
        seen = {p.name for p in reads[(kernel, name)]}
        parts[(kernel, name)] = [
            {bundled(p): p for p in reads[(kernel, name)] if bundled(p) not in held},
            ran[kernel].get(name),
            # a package loads no class: the probe document's class is no need of it
            {x for x in every if x != name and (kernel, x) in reads and file_of(x) in seen and (name.endswith(".cls") or not x.endswith(".cls"))}]
    # needs: the packages it loads, transitively. Their items are not repeated here, unless they need this one back.
    need = {}
    for (kernel, name), (_, _, direct) in parts.items():
        reach, stack = set(), list(direct)
        while stack:
            x = stack.pop()
            if x not in reach:
                reach.add(x)
                stack += parts[(kernel, x)][2]
        need[(kernel, name)] = reach
    packages = []
    for (kernel, name), (files, cache, _) in sorted(parts.items()):
        covered = [parts[(kernel, x)] for x in need[(kernel, name)] if name not in need[(kernel, x)]]
        files = {f: p.read_bytes() for f, p in files.items() if not any(f in c[0] for c in covered)}
        parts[(kernel, name)][:2] = [files, cache]
    for (kernel, name), (files, cache, _) in sorted(parts.items()):
        if cache:
            files = {**files, f"/kernels/{kernel}/{name}/satex-cache.bin": cache}
        if files:
            packages.append((kernel, name, files, sorted(x for x in need[(kernel, name)] if parts[(kernel, x)][0] or parts[(kernel, x)][1])))
    for path in sorted(project.iterdir()):
        if path.is_file() and path.name != "satex.yaml":
            tables[0][f"/work/{path.name}"] = path.read_bytes()
    # The tree's file list (kpathsea's ls-R) names every file a bundle holds, fetched or not: completion
    # offers each package, and loading one the page has not fetched is a missing file it then fetches.
    for rel, path in extra.items():
        tables[0][f"/texmf.bundle/{rel}"] = path.read_bytes()
    held = sorted({p for files in [*tables, *(f for _, _, f, _ in packages)] for p in files if p.startswith("/texmf.bundle/")})
    listing = {}
    for p in held:
        d, _, f = p.removeprefix("/texmf.bundle/").rpartition("/")
        listing.setdefault(d, []).append(f)
    tables[0]["/texmf.bundle/ls-R"] = "".join(f"./{d}:\n" + "".join(f"{f}\n" for f in fs) + "\n" for d, fs in sorted(listing.items())).encode()
    # The catalogue's line for each bundled package (`shortdesc`): completion shows it and finds packages by it.
    dist = Path(run("kpsewhich", "-var-value", "TEXMFDIST").strip()).resolve()
    tables[0]["/texmf.bundle/tlpkg/texlive.tlpdb"] = catalogue(dist, {p.removeprefix("/texmf.bundle/") for p in held if p.endswith((".sty", ".cls"))})
    if (tree / "release-texlive.txt").is_file():
        tables[0]["/texmf.bundle/release-texlive.txt"] = (tree / "release-texlive.txt").read_bytes()
    tables[0]["/work/satex.yaml"] = config.replace(str(tree), "/texmf.bundle").encode()
    tables[0]["/cache/previews.json"] = previews(satex, work, tree)
    tables[0]["/texmf.bundle/exports.tsv"] = exports(satex, work, dist, sorted({p.rpartition("/")[2] for p in held if p.endswith((".sty", ".cls"))}))
    return tables, packages, [p.name for p in docs], project


def previews(satex, work, tree):
    """Completion's and the drawing canvas's pictures of the arrow tips, patterns and node shapes the bundled TikZ libraries declare,
    drawn by TeX here (`satex query previews`): the browser has no TeX to draw them."""
    libs = sorted(p.name.removeprefix("tikzlibrary").removesuffix(".code.tex") for p in tree.rglob("tikzlibrary*.code.tex"))
    data = memo(work, "previews", [libs], lambda: previews_run(satex, work, libs), key=VIEW, later=b"{}")
    PREVIEWS.update(json.loads(data))
    return data


# The pictures of arrow tips, patterns and node shapes (`kind:name` -> SVG), for the playground's completion and the wiki's hover cards.
PREVIEWS = {}


def PREVIEW_NAMES():
    """The names (without their kind) that have a picture."""
    return {k.split(":", 1)[1] for k in PREVIEWS}


def exports(satex, work, dist, held):
    """Every name the installed packages define, with the file to load for it (`satex query exports`), one
    `file<TAB>name<TAB>name…` line per file: the bundle holds a few packages only, so the browser's fixes and
    completion read the rest here (linter/shared.rs `exports`). Of the packages and classes `held` (those the site
    has) all names and what they load: a document's text says its names before a run does."""
    # the index is what this binary's code reads off the trees (caches/exports.rs), not cached analysis: its key
    # a fast build takes the last index, and makes one where there is none: without it the page's
    # package fixes and completion know no package outside the bundle
    return memo(work, "exports", [str(dist), "loads", held, *signed()], lambda: exports_run(satex, work, set(held)), key=BINARY, stale=True)


def signed():
    """The files whose commands the index says the arguments of: the standard classes and the first download."""
    return ["article.cls", "report.cls", "book.cls", *sorted(n if n.endswith(".cls") else f"{n}.sty" for n in most_used())]


def signatures(satex, work, names):
    """`names` (file: its commands) to the letters of their arguments (`args` of `satex query explain`, what the page's
    own list says once the document ran) where a call on trial shows them all, empty for none. Under a class also
    the kernel's names (`~name`), which a call may need the class for: `\\caption` is an error without a float. Without
    them a page whose document has not run writes `\\subsection` without braces."""
    # the kernel's commands that answered under the first class: one a class defines anew is among its own, so the
    # others mean the same under every class, and only those without an answer are asked again
    known = {}
    def asked(job):
        file, commands = job
        doc = probe_doc(work / "exports", file if file.endswith(".cls") else file.removesuffix(".sty"))
        ask = lambda *query: json.loads(run(str(satex), "--format", "json", "query", *query, "-f", str(doc), cwd=doc.parent))
        kernel = []
        if file.endswith(".cls"):
            held = {r["name"][1:] for r in ask("scope") if r.get("package") == "kernel" and re.fullmatch(r"\\[A-Za-z]{3,}", r["name"])}
            kernel = sorted(held - set(commands) - known.keys())
        out = {(file, f"~{n}"): known[n] for n in held & known.keys() - set(commands)} if file.endswith(".cls") else {}
        for mark, some in (("", commands), ("~", kernel)):
            # a few names a run: the command line has a longest length
            for at in range(0, len(some), 200):
                for r in ask("explain", *(f"\\{n}" for n in some[at:at + 200])):
                    if r.get("args") is not None and r["name"].startswith("\\"):
                        out.setdefault((file, mark + r["name"][1:]), r["args"])
        return out
    jobs = [(f, tuple(n)) for f, n in names.items() if n or f.endswith(".cls")]
    first = next((j for j in jobs if j[0].endswith(".cls")), None)
    out = asked(first) if first else {}
    known.update({n[1:]: args for (_, n), args in out.items() if n.startswith("~")})
    for got in parallel("[4/4] arguments of the commands offered first", [j for j in jobs if j != first], asked):
        out.update(got)
    return out


def exports_run(satex, work, held):
    doc = work / "exports" / "exports.tex"
    doc.parent.mkdir(parents=True, exist_ok=True)
    doc.write_text("\\documentclass{article}\n\\begin{document}\n\\end{document}\n")
    rows = json.loads(run(str(satex), "--format", "json", "query", "exports", "-f", str(doc), cwd=doc.parent))
    # `file#n#whole#wider#always`: how many files load it, the package it is a part of, those that replace it, and what
    # it loads itself; `=name`: a further file that defines it
    always = {r["file"]: (r["always"], str(r["loads"])) for r in rows if "always" in r and r["file"] in held}
    rows = [r for r in rows if r["name"] and (r["file"] in held or not re.match("=[A-Za-z]", r["name"]))]
    by, loads = {f: [] for f in always}, {f: n for f, (_, n) in always.items()}
    for r in rows:
        loads[r["file"]] = max(loads.get(r["file"], ""), "#".join([str(r["loads"]), r.get("whole", ""), r.get("wider", "")]).rstrip("#"), key=len)
    # those `signed`, and the packages they are made of or stand for: graphics' `\\includegraphics` is graphicx's
    sure = set(signed())
    sure |= {r["file"] for r in rows if sure & {r.get("whole", ""), *r.get("wider", "").split(",")}}
    asked = {f: [] for f in sure if f.endswith(".cls")}
    for r in rows:
        if r["file"] in sure and re.fullmatch("=?[A-Za-z]{3,}", r["name"]):
            asked.setdefault(r["file"], []).append(r["name"].lstrip("="))
    said = signatures(satex, work, asked)
    for r in rows:
        args = said.get((r["file"], r["name"].lstrip("=")))
        by.setdefault(r["file"], []).append(r["name"] + ("" if args is None else f"#{args}"))
    for (file, name), args in sorted(said.items()):
        if name.startswith("~") and file in by:
            by[file].append(f"{name}#{args}")
    loads.update({f: "#".join([*(loads[f].split("#") + ["", ""])[:3], a]) for f, (a, _) in always.items()})
    return "".join("\t".join([f"{f}#{loads[f]}", *names]) + "\n" for f, names in sorted(by.items())).encode()


def library(satex, work):
    """The library search's index (search.html): every name the installation's packages, classes and kernel define and the
    keys of a run loading TikZ, each with its manual's text (`satex query library`)."""
    return memo(work, "library", [], lambda: library_run(satex, work), key=BINARY, stale=True)


def library_run(satex, work):
    doc = work / "library" / "library.tex"
    doc.parent.mkdir(parents=True, exist_ok=True)
    doc.write_text("\\documentclass{article}\n\\usepackage{tikz}\n\\begin{document}\n\\end{document}\n")
    rows = json.loads(run(str(satex), "--format", "json", "query", "library", "-f", str(doc), cwd=doc.parent))
    return json.dumps(rows, ensure_ascii=False, separators=(",", ":")).encode()


def previews_run(satex, work, libs):
    doc = work / "previews" / "previews.tex"
    doc.parent.mkdir(parents=True, exist_ok=True)
    doc.write_text("\\documentclass{article}\n\\usepackage{tikz}\n" + "".join(f"\\usetikzlibrary{{{l}}}\n" for l in libs)
                   + "\\begin{document}\n\\end{document}\n")
    env = dict(os.environ, SATEX_CACHE=str(work / "cache-previews"))
    rows = json.loads(run(str(satex), "--format", "json", "query", "previews", "-f", str(doc), cwd=doc.parent, env=env))
    return json.dumps({r["name"]: r["svg"] for r in rows if r["svg"]}).encode()


def providers(satex, work, missing):
    """The packages that define the control sequences `missing`, by `satex query`'s `providers`: the installed files whose
    text defines each name through a definer the run saw: `name.sty` for a package, `name.cls` for a class."""
    if not missing:
        return set()
    doc = work / "cards" / "providers.tex"
    doc.write_text("\\documentclass{article}\n\\begin{document}\n\\end{document}\n")
    request = json.dumps({"file": doc.name, "queries": [{"type": "providers", "names": sorted(missing)}]})
    env = dict(os.environ, SATEX_CACHE=str(work / "cache-cards"))
    done = proc([str(satex), *KERNELS[0][2], "query", "--request", "-", "-f", doc.name], input=request, cwd=doc.parent,
                          env=env, capture_output=True, text=True)
    try:
        rows = json.loads(done.stdout)[0]["records"]
    except (json.JSONDecodeError, IndexError, KeyError):
        return set()
    return {r["package"] for r in rows}


# Loaded first for the names of the hover cards: what the pages write about most beside the packages they load.
COMMON = ["beamer.cls", "scrbook.cls", "geometry.sty", "tagpdf.sty"]


def scope_cards(satex, work, names):
    """What `satex query scope --all` knows of the control sequences the pages name, for their hover cards: the records
    by name from a document loading the packages the pages use, and each engine's primitives. Memoized.
    In a satex cache of its own: it runs beside the playground's runs, whose caches ship."""
    found = re.compile(r"\\(?:usepackage|RequirePackage)\s*(?:\[[^\]]*\])?\s*\{([^{}#\\]*)\}")
    texts = [p.read_text() for p in [ROOT / "README.md", ROOT / "SEMANTICS.md", *(ROOT / "doc/wiki").glob("*.md")]]
    wanted = sorted({n.strip() for t in texts for g in found.findall(t) for n in g.split(",") if re.fullmatch(r"[A-Za-z][\w-]*", n.strip())})
    wanted = [n for n in wanted if subprocess.run(["kpsewhich", f"{n}.sty"], capture_output=True, text=True).stdout.strip()]
    tmp = work / "cards"
    tmp.mkdir(exist_ok=True)

    def scope(kernel, flags, text, extra=(), name=None):
        # own file per run: runs go in parallel
        doc = tmp / f"{name or kernel}.tex"
        doc.write_text(text)
        env = dict(os.environ, SATEX_CACHE=str(work / "cache-cards"))
        done = proc([str(satex), *flags, "--format", "json", "query", "scope", "--all", *extra, "-f", doc.name], cwd=tmp, env=env, capture_output=True, text=True)
        try:
            return json.loads(done.stdout)
        except json.JSONDecodeError:
            return []

    def probe(text):
        doc = tmp / "shapes.tex"
        doc.write_text(text)
        done = proc([str(satex), *KERNELS[0][2], "--format", "json", "query", "diagnostics", "-f", doc.name], cwd=tmp,
                              env=dict(os.environ, SATEX_CACHE=str(work / "cache-cards")), capture_output=True, text=True)
        try:
            return json.loads(done.stdout)
        except json.JSONDecodeError:
            return []

    def make():
        text = "\\documentclass{article}\n" + "".join(f"\\usepackage{{{n}}}\n" for n in wanted) + "\\begin{document}\n\\end{document}\n"
        records = {r["name"]: r for r in scope("pdftex", KERNELS[0][2], text)}
        # a name no loaded package defines: the installed packages that define it, each loaded alone
        # a class (beamer's \mode, \uncover) is the document's class, a package is loaded by article
        head = lambda n: f"\\documentclass{{{n[:-4]}}}\n" if n.endswith(".cls") else f"\\documentclass{{article}}\n\\usepackage{{{n.removesuffix('.sty')}}}\n"
        missing = [x for x in names if x not in records and re.fullmatch(r"\\[A-Za-z@]+", x)]
        # `providers` reads the written definers: a package with its own (alphalph) is tried by name, the common classes always
        own = [f"{x[1:]}.sty" for x in missing if subprocess.run(["kpsewhich", f"{x[1:]}.sty"], capture_output=True).returncode == 0]
        alone = list(dict.fromkeys([*COMMON, *own, *sorted(providers(satex, work, missing))]))
        runs = parallel("hover cards: packages alone", alone, lambda n: scope("pdftex", KERNELS[0][2], head(n) + "\\begin{document}\n\\end{document}\n", name=f"alone-{n}"))
        for more in runs:
            for r in more:
                if r["name"] in names:
                    records.setdefault(r["name"], r)
        # the usage lines by a probe of each card's name, its arguments named by role (`scope` reads parameter texts only)
        doc = tmp / "pdftex.tex"
        doc.write_text(text)
        asked = sorted(n for n in names if n in records and records[n].get("tag") != "primitive")
        env = dict(os.environ, SATEX_CACHE=str(work / "cache-cards"))
        done = proc([str(satex), *KERNELS[0][2], "--format", "json", "query", "explain", *asked, "-f", doc.name], cwd=tmp, env=env,
                              capture_output=True, text=True) if asked else None
        try:
            seen = set()
            for r in json.loads(done.stdout) if done else []:
                # the first record is the meaning in force
                # the manual's names (`scope`'s usage) win over the probe's places
                if r.get("usage") and r["name"] in records and r["name"] not in seen and "⟨" not in records[r["name"]].get("usage", ""):
                    records[r["name"]]["usage"] = r["usage"]
                seen.add(r["name"])
        except json.JSONDecodeError:
            pass
        kernels = [k for k in KERNELS if k[0] != "plain"]
        prims = parallel("hover cards: primitives per engine", kernels, lambda k: scope(k[0], k[2], "\\documentclass{article}\n\\begin{document}\n\\end{document}\n", ["--filter", "tag=primitive"], name=f"prims-{k[0]}"))
        engines = {label: {r["name"] for r in got} for (kernel, label, flags), got in zip(kernels, prims)}
        return records, engines, templates(scope, probe, names)
    return memo(work, "cards-scope-keyed4", [wanted, sorted(names)], make, key=VIEW, later=({}, {}, []))


# Declarations whose names are made from a key: the probe declares one key, a record naming it is a template for any key.
KEYED = ["\\newcounter{KEY}", "\\newglossaryentry{KEY}{name={n},description={d}}", "\\newlabel{KEY}{{1}{1}}", "\\bibcite{KEY}{1}", "\\newif\\ifKEY"]


def templates(scope, probe, names):
    """[(regex, record, declaration)]: the names the run of each `KEYED` declaration defines, with the key a hole. `scope` lists the
    named definitions. A name a `\\csname` makes (`\\r@key`) is no definition there, so each shape `\\x@key` among `names` is asserted
    defined after the declaration in a probe, and kept where the assertion holds."""
    key = "qzk"
    uses = KEYED
    text = "\\documentclass{article}\n\\usepackage{glossaries}\n\\begin{document}\n" + "".join(u.replace("KEY", key) + "\n" for u in uses) + "\\end{document}\n"
    out = []
    for r in scope("pdftex", KERNELS[0][2], text):
        if r.get("package") == "document" and key in r["name"] and 4 <= r["line"] < 4 + len(uses):
            rx = re.compile("[A-Za-z@]+".join(map(re.escape, r["name"].split(key))))
            out.append((rx, r, uses[r["line"] - 4].replace("KEY", "⟨key⟩")))
    shapes = sorted({re.sub(r"[A-Za-z]+$", key, n) for n in names if re.fullmatch(r"\\[A-Za-z]@[A-Za-z]+", n)})
    for u in KEYED:
        body = "".join(f"\\@ifundefined{{{x[1:]}}}{{\\count@=0 }}{{\\count@=1 }}\n%\\satex@assert{{\\count@ = 1}}\n" for x in shapes)
        for d in probe("\\documentclass{article}\n\\makeatletter\n" + u.replace("KEY", key) + "\n" + body + "\\begin{document}\n\\end{document}\n"):
            if d.get("code") == "assert-holds" and d["line"] >= 5 and d["line"] % 2 == 1:
                x = shapes[(d["line"] - 5) // 2]
                out.append((re.compile("[A-Za-z]+".join(map(re.escape, x.split(key)))), {"tag": "macro"}, u.replace("KEY", "⟨key⟩")))
    return out


def folders(names):
    """name -> the installation directory of its file, for the names the installation has."""
    found = {}
    for at in range(0, len(names), 400):
        found |= {Path(p).name: Path(p).resolve().parent for p in subprocess.run(["kpsewhich", *map(file_of, names[at:at + 400])], capture_output=True, text=True).stdout.split()}
    return {n: found[file_of(n)] for n in names if file_of(n) in found}


def mine(satex, work, names, covered=()):
    """The manuals' records for the packages `names`, mined from the installation (a `satex query`'s `docs` each).
    The records are those of the documentation directory of each file a probe reads, and a directory's files share
    it: one probe per directory of `names` not `covered`, of the package or class named like the directory
    (`beamer.cls` for tex/latex/beamer, a real document) or else the shortest package. A class alone is no probe."""
    probes, flags = work / "manuals", KERNELS[0][2]
    probes.mkdir(exist_ok=True)
    env = dict(os.environ, SATEX_CACHE=str(work / "cache-install"))
    groups = {}
    for name, d in folders(sorted(names)).items():
        if d not in covered:
            groups.setdefault(d, []).append(name)
    def pick(d, ns):
        own = [n for n in ns if n.removesuffix(".cls") == d.name]
        return own[0] if own else min((n for n in ns if not n.endswith(".cls")), key=lambda n: (len(n), n))
    picks = sorted(pick(d, ns) for d, ns in groups.items() if any(not n.endswith(".cls") for n in ns))

    def mined(name):
        doc = probe_doc(probes, name)
        request = json.dumps({"file": doc.name, "queries": [{"type": "docs"}]})
        done = proc([str(satex), *flags, "query", "--request", "-", "-f", doc.name], input=request, cwd=probes, env=env,
                              capture_output=True, text=True)
        try:
            return json.loads(done.stdout)[0]["records"]
        except (json.JSONDecodeError, IndexError, KeyError):
            return []
    # beside the bundle's own steps: half the workers each
    return memo(work, "manuals", [picks], lambda: [r for rs in parallel("[4/4] package manuals", picks, mined) for r in rs], key=VIEW, later=[])


def manuals(satex, work, tables, packages, offered, records):
    """What the bundled packages' manuals say about their commands (`satex query`'s `docs`), mined here
    because the bundle has no documented sources: a `.satex-docs` file in each package's documentation
    directory, in the bundle (a kernel's or a package's) that holds the file it was mined for. `records`
    were mined for the `offered` packages, the rest are mined now. Returns the stems of the packages with a manual."""
    dist = Path(run("kpsewhich", "-var-value", "TEXMFDIST").strip()).resolve()
    # the installation itself, not the bundle's tree: its packages' documented sources are beside them
    # a directory an offered package's probe read is mined already; an offered class may stand in for the rest of its directory
    rest = sorted({name for _, name, _, _ in packages} - {n for n in offered if not n.endswith(".cls")})
    records = records + (mine(satex, work, rest, {Path(r["package_file"]).resolve().parent for r in records}) if rest else [])
    real = functools.cache(lambda path: Path(path).resolve())  # many records name one file
    by_file = {}
    for r in records:
        by_file.setdefault(str(real(r.pop("package_file"))), {}).setdefault(r.pop("dir"), {})[r["name"]] = r
    documented = set()
    for files in [*tables, *(f for _, _, f, _ in packages)]:
        # any file of a package, pgf's `.code.tex` too. A lookup reads all of a directory's files: equal ones once
        copied = set()
        for held in [p for p in files if p.startswith("/texmf.bundle/")]:
            native = str(dist / held.removeprefix("/texmf.bundle/"))
            for d, rows in by_file.get(native, {}).items():
                if real(d).is_relative_to(dist):
                    target = f"/texmf.bundle/{real(d).relative_to(dist).as_posix()}/{Path(native).stem}.satex-docs"
                    manual = json.dumps(list(rows.values()), ensure_ascii=False).encode()
                    if (d, manual) not in copied:
                        copied.add((d, manual))
                        files[target] = manual
                    documented.add(real(native).parent)
    # a directory's packages share its manual
    return {n.removesuffix(".cls") for n, d in folders(sorted({n for _, n, _, _ in packages} | set(offered))).items() if d in documented}


def catalogue(dist, held):
    """The blocks of the database of the TeX Live whose tree is `dist` that list a file of `held` (paths in that
    tree), each cut to its description and those files, as the bundle's tree holds them: what `satex`'s completion
    reads (crates/core/src/plugins/docs `Catalogue`)."""
    tlpdb, tree = dist.parent / "tlpkg/texlive.tlpdb", dist.name + "/"
    out = []
    for block in (tlpdb.read_text(errors="replace").split("\n\n") if tlpdb.is_file() else []):
        desc = next((l for l in block.splitlines() if l.startswith("shortdesc ")), None)
        files = [f for l in block.splitlines() if l.startswith(" ") and (f := l.split()[0].removeprefix(tree)) in held]
        if desc and files:
            out.append("\n".join([desc, *(" " + f for f in files)]))
    return "\n\n".join(out).encode()


def package_names():
    """The packages and classes to offer: those the tests' fixtures, the examples and samples
    load, satex.yaml's `cache.index.common`, then doc/site/packages.txt, each once.
    A class is `name.cls`; a name no installation file backs is dropped when probed."""
    name = r"[A-Za-z][\w.-]*"
    found = re.compile(r"\\+(documentclass|usepackage|RequirePackage)\s*(?:\[[^\]]*\])?\s*\{([^{}#\\]*)\}")
    texts = [p.read_text(errors="replace") for pattern in ("tests/**/*.tex", "tests/**/*.rs", "tests/**/*.sty", "samples/*.tex", "doc/site/examples/*.tex", "doc/site/examples/*.sty")
             for p in sorted(ROOT.glob(pattern))]
    scanned = []
    for text in texts:
        for kind, names in found.findall(text):
            scanned += [n.strip() + (".cls" if kind == "documentclass" else "") for n in names.split(",") if re.fullmatch(name, n.strip())]
    listed = re.sub(r"#.*", "", (SITE / "packages.txt").read_text()).split()
    config = (ROOT / "satex.yaml").read_text()
    common = re.search(r"^\s*common:\s*\[([^\]]*)\]", config, flags=re.M)
    if not common and re.search(r"^\s*common:", config, flags=re.M):
        sys.exit("build.py: satex.yaml's cache.index.common must stay a [a, b, ...] flow list")
    configured = [n.strip() for n in (common.group(1).split(",") if common else []) if n.strip()]
    return list(dict.fromkeys(sorted(scanned) + configured + listed))


def commands():
    """`examples/commands.txt`: the command each example runs, `lint` unless named there."""
    named = dict(line.split(": ", 1) for line in (EXAMPLES / "commands.txt").read_text().splitlines() if line and not line.startswith("#"))
    return {name: named.get(name, "lint") for name in roots(EXAMPLES)}


@functools.cache
def projects():
    """The files each document reads beside itself (`satex query files`): tabs next to it,
    analyzed together with it. Its own build files (`thesis.aux`) are not among them."""
    out = {}
    for doc, read in files_beside().items():
        here = doc.parent.resolve()
        out[doc.name] = sorted(p.name for p in read if p.parent == here and p.stem != doc.stem and p.exists())
    for name, sty in carried().items():
        out[sty] = sorted({*out[sty], name})
        out[name] = []  # no project of its own: its package is not hidden behind it
    return out


# inline verbatim, by the editor's own rule: its groups 1-4 are site.ts's
INLINE_VERB = re.search(r"^  const INLINE_VERB = /(.*)/;$", (SITE / "site.ts").read_text(), re.M).group(1)
TOKEN = re.compile(INLINE_VERB + r"|(?P<com>%.*)|(?P<cmd>\\(?:[A-Za-z@]+|.))|(?P<br>[{}\[\]])|(?P<num>\d+(?:\.\d+)?)")


def tex_tokens(line):
    """The tokens of a source line: `(from, to, class, text)`. An inline verbatim's body is one string: no `%` a comment there."""
    out = []
    for m in TOKEN.finditer(line):
        if m[1] is None:
            out.append((m.start(), m.end(), m.lastgroup))
            continue
        a, b = m.span(2 if m[2] is not None else 4)
        out += [(m.start(), re.compile(r"\\[a-z]+").match(line, m.start()).end(), "cmd"), (a - 1, a, "br"), (a, b, "str"), (b, b + 1, "br")]
    return [(a, b, c, line[a:b]) for a, b, c in out if a < b]


# Findings about the typeset text itself: marked on their few characters, not only underlined.
TYPOGRAPHIC = re.compile(r"dash|spac|quote|ellips|ligature|hyphen|tie|punct")


def tex_html(line, n, lints=()):
    """Source line `n` (0-based) with the token classes of the editor's tokenizer (CodeMirror's
    stex mode), so it is colored without JS. A command carries its name (`data-cs`), the text
    a finding covers the finding's indices (`data-lint`)."""
    cover = []
    for k, d in enumerate(lints):
        (sl, sc), (el, ec) = d["start"], d["end"]
        if not sl <= n <= el:
            continue
        a, b = (sc if sl == n else 0), (ec if el == n else len(line))
        if b <= a:  # an empty range marks one character
            a, b = (a, a + 1) if a < len(line) else (max(a - 1, 0), a)
        if b > a:
            cover.append((a, b, k))
    tokens = tex_tokens(line)
    cuts = sorted({0, len(line), *(x for t in tokens for x in t[:2]), *(x for c in cover for x in c[:2])})
    out = []
    for a, b in zip(cuts, cuts[1:]):
        tok = next((t for t in tokens if t[0] <= a < t[1]), None)
        ks = [k for x, y, k in cover if x <= a < y]
        classes, attrs = [], ""
        if tok:
            classes.append(f"tok-{tok[2]}")
            if tok[2] == "cmd":
                classes.append("src-cs")
                attrs += f' data-cs="{html.escape(tok[3])}"'
        if ks:
            worst = min(ks, key=lambda k: lints[k]["rank"])
            classes += ["lint", f"f-{lints[worst]['severity']}"] + (["typo"] if any(lints[k]["typo"] for k in ks) else [])
            attrs += f' data-lint="{" ".join(map(str, ks))}"'
        text = html.escape(line[a:b])
        out.append(f'<span class="{" ".join(classes)}"{attrs}>{text}</span>' if classes else text)
    return "".join(out)


def explained(satex, project, env, name, names, dist):
    """`satex query explain` of each of `names` in example `name`, records by name. Paths are the
    playground's: a distribution file under /texmf.bundle, a project file by its name."""
    if not names:
        return {}
    return memo(work_of(env), "explained", [name, sorted(names), tree_digest(project), str(dist), inspect.getsource(playground_paths)],
                lambda: explained_run(satex, project, env, name, names, dist), key=VIEW, later={})


def explained_run(satex, project, env, name, names, dist):
    done = proc([str(satex), "query", "explain", *sorted(names), "--format", "json", "-f", name], cwd=project, env=env,
                          capture_output=True, text=True)
    by = {}
    for r in playground_paths(json.loads(done.stdout or "[]"), dist):
        by.setdefault(r["name"], []).append(r)
    return by


def playground_paths(value, dist):
    """`value` (records, whatever they nest) with each absolute `path` as the playground names it."""
    if isinstance(value, list):
        return [playground_paths(v, dist) for v in value]
    if not isinstance(value, dict):
        return value
    out = {k: playground_paths(v, dist) for k, v in value.items()}
    path = out.get("path")
    if isinstance(path, str) and Path(path).is_absolute():
        p = Path(path).resolve()
        out["path"] = f"/texmf.bundle/{p.relative_to(dist).as_posix()}" if p.is_relative_to(dist) else p.name
    return out


def work_of(env):
    """The scratch directory the cache directory of `env` lies in."""
    return Path(env["SATEX_CACHE"]).parent


def findings(satex, project, env, name, source):
    """The example's findings: ranges as the language server reports them, with the text
    each fix replaces."""
    # the language server's ranges: keyed on the whole binary
    return memo(work_of(env), "findings", [name, source, tree_digest(project), inspect.getsource(findings_run)],
                lambda: findings_run(satex, project, env, name, source), key=BINARY, later=[])


def findings_run(satex, project, env, name, source):
    lsp = json.loads(proc([str(satex), "lint", "--format", "lsp", "-f", name], cwd=project, env=env,
                                    capture_output=True, text=True).stdout or "[]")
    rows = json.loads(proc([str(satex), "lint", "--format", "json", "-f", name], cwd=project, env=env,
                                     capture_output=True, text=True).stdout or "[]")
    lines = source.splitlines()
    text = lambda p: lines[p["line"] - 1] if p["line"] - 1 < len(lines) else ""
    out = []
    # the shown file's alone: an \input chapter's findings have no line here
    for d in (d for f in lsp if urllib.parse.unquote(f["uri"]).endswith(f"/{name}") for d in f.get("diagnostics", [])):
        start, end = d["range"]["start"], d["range"]["end"]
        # the language server's code is the rule's number, its name in `data.rule`
        code = (d.get("data") or {}).get("rule") or d["code"]
        row = next((r for r in rows if r["code"] == code and r["message"] == d["message"] and Path(r.get("path", name)).name == name), {})
        edits = [{"from": text(e["start"])[e["start"]["col"] - 1:e["end"]["col"] - 1] if e["start"]["line"] == e["end"]["line"] else "",
                  "to": e["replacement"]} for e in row.get("edits", []) if e.get("path", name) == name]
        sev = ["", "error", "warning", "info", "info"][d.get("severity", 3)]
        data = d.get("data", {})
        out.append({"code": code, "number": d["code"], "message": d["message"], "severity": sev, "rank": ["error", "warning", "info"].index(sev),
                    "start": (start["line"], start["character"]), "end": (end["line"], end["character"]),
                    "fix": data.get("fix", ""), "applicability": data.get("applicability", "unsafe"), "edits": edits,
                    "typo": bool(TYPOGRAPHIC.search(code)) and start["line"] == end["line"] and end["character"] - start["character"] <= 3})
    return sorted(out, key=lambda d: (d["rank"], d["start"]))


def typeset(satex, project, env, name, source):
    """The paragraphs the example sets (`satex query typeset`), as the playground's Typeset panel shows them."""
    def make():
        # a plain TeX file (its magic comment names `tex`) runs on the plain kernel, as the playground runs it
        plain = re.search(r"^%\s*!T[eE]X\s+(?:TS-)?program\s*=\s*tex\b", source, re.M)
        flags = next(f for k, _, f in KERNELS if k == "plain") if plain else []
        done = proc([str(satex), *flags, "query", "typeset", "--format", "json", "-f", name], cwd=project, env=env, capture_output=True, text=True)
        try:
            rows = json.loads(done.stdout or "[]")
        except json.JSONDecodeError:
            return []
        keep = ("line", "marked", "detail", "keys", "fonts", "align", "ligatures", "heading", "cut")
        # the project's own files: an \\input chapter's text too, not a package's
        own = lambda path: not Path(path).is_absolute() or Path(path).resolve().is_relative_to(project.resolve())
        return [{k: r[k] for k in keep if k in r} for r in rows if r.get("kind") == "paragraph" and own(str(r.get("path", "")))]
    return memo(work_of(env), "typeset", [name, source, tree_digest(project), inspect.getsource(typeset)], make, key=VIEW, later=[])


def examples(satex, work, project):
    """Each example as a tab, analyzed at build time: its findings underlined in the source with
    a marker at the line's end, what it typesets beside it, and what `satex query explain` says of every
    command it uses, shown on hover. A last tab is the reader's own text, analyzed in the page.
    Also the showcase's live windows as they stand before the page's engine starts: name -> (source HTML, data)."""
    env = dict(os.environ, SATEX_CACHE=str(work / f"cache-{KERNELS[0][0]}"))
    dist = Path(run("kpsewhich", "-var-value", "TEXMFDIST").strip()).resolve()

    def rendered(project, name, source):
        """The source as HTML, its findings underlined and marked at the line's end, and the data site.js reads."""
        lints = findings(satex, project, env, name, source)
        used = {t[3] for line in source.splitlines() for t in tex_tokens(line) if t[2] == "cmd"}
        cs = explained(satex, project, env, name, used, dist)
        called = {x for rs in cs.values() for r in rs for x in r.get("expands", []) + [r.get("by")] if x and x not in cs}
        cs |= explained(satex, project, env, name, called, dist)
        data = json.dumps({"name": name, "source": source, "cs": cs, "lints": lints, "ts": typeset(satex, project, env, name, source)}).replace("</", "<\\/")
        # a finding's marker at the end of the line it starts on: its severity and rule
        # a finding's marker at the end of its line: its rule's number, the name on hover; one rule met on
        # lines in a row is one marker on the first, with how often
        marks = {}
        for k, d in enumerate(lints):
            n = d["start"][0]
            run = next((m for m in marks.get(n - 1, []) if m[0] == d["code"]), None)
            if run:
                run[1].append(k)
                marks.setdefault(n, []).append(run)
            else:
                marks.setdefault(n, []).append([d["code"], [k], d, n])
        def ends(n):
            out = []
            for code, ks, d, first in marks.get(n, []):
                if first != n:
                    continue
                times = f" ×{len(ks)}" if len(ks) > 1 else ""
                out.append(f'<span class="eol f-{d["severity"]}" data-lint="{" ".join(map(str, ks))}" title="{html.escape(code)}{times}">{html.escape(d.get("number") or code)}{times}</span>')
            return "".join(out)
        return "\n".join(f'<span class="ln" data-l="{n + 1}">{tex_html(l, n, lints)}{ends(n)}</span>' for n, l in enumerate(source.splitlines())), data

    def one(job):
        i, name = job
        lines, data = rendered(project, name, (EXAMPLES / name).read_text())
        sel = "true" if i == 0 else "false"
        tab = (f'<button role="tab" aria-selected="{sel}" aria-controls="ex-{i}" id="ex-tab-{i}">{html.escape(name)}</button>')
        return tab, (
            f'<figure class="example" role="tabpanel" id="ex-{i}" aria-labelledby="ex-tab-{i}"{"" if i == 0 else " hidden"}>\n'
            f'<figcaption><span class="muted live-status" aria-live="polite">Click into the source to edit it.</span>'
            f'<span class="ex-acts"><button type="button" class="ghost small ex-reset" hidden>Reset</button>'
            f'<a class="button ghost small" href="play/index.html#{name}">Open in the playground →</a></span></figcaption>\n'
            f'<pre class="src"><code>{lines}</code></pre>\n'
            f'<div class="ex-side typeset live-ts" aria-label="what SaTeX computes it typesets"></div>\n'
            f'<script type="application/json" class="ex-data">{data}</script></figure>')
    shown = [l.strip() for l in (EXAMPLES / "landing.txt").read_text().splitlines() if l.strip() and not l.startswith("#")]
    jobs = list(enumerate(n for n in shown if n in roots(EXAMPLES)))
    tabs, panels = zip(*parallel("[4/4] examples", jobs, one))
    own = len(jobs)
    tab = f'<button role="tab" aria-selected="false" aria-controls="ex-{own}" id="ex-tab-{own}">your own</button>'
    panel = (f'<figure class="example live" role="tabpanel" id="ex-{own}" aria-labelledby="ex-tab-{own}" hidden>\n'
             f'<figcaption><span class="muted live-status" aria-live="polite">Type LaTeX. SaTeX reads it as you type (about 10&nbsp;MB, loaded once).</span>'
             f'<a class="button ghost small" href="play/index.html">Open the playground →</a></figcaption>\n'
             f'<div class="src live-src"></div>\n<div class="ex-side typeset live-ts" aria-label="what SaTeX computes it typesets"></div></figure>')
    def live(s):
        # its own directory: the text is the showcase's, no example's
        project = work / "showcase-live"
        project.mkdir(exist_ok=True)
        (project / s["file"]).write_text(s["text"])
        return s["name"], rendered(project, s["file"], s["text"])
    spec = [s for s in json.loads((SITE / "showcase/shots.json").read_text())["shots"] if s.get("live")]
    windows = dict(parallel("[4/4] showcase windows", [(s["name"], s) for s in spec], lambda job: live(job[1]))) if spec else {}
    return f'<div class="tabs" role="tablist">{"".join(tabs)}{tab}</div>' + "\n".join([*panels, panel]), windows


# The browser's TeX (tex-worker.js): BusyTeX's pdfTeX and pdf.js, pinned by digest and fetched at build time.
# Upstream licences are collected in play/tex-NOTICE.txt beside them.
TEX_BUILD = "46ebb6216a5c1fe63dd1dc885831d1a8cef2dc86"
TEX_RELEASE = f"https://github.com/TeXlyre/texlyre-busytex-build/releases/download/build_wasm_{TEX_BUILD}_31802832436_1/"
TEX_FILES = {
    "busytex.js": (TEX_RELEASE + "busytex.js", "875b87795162cb26b15bd93cffa2e8739bcb900d623ab904029b39402508a1a4"),
    "busytex.wasm": (TEX_RELEASE + "busytex.wasm", "8d1988fc58cd1611c3cbd6bd986c3e607e5ff44f1d94252207ff7aae4cee72e0"),
    "basic.tar.gz": (TEX_RELEASE + "texlive-basic.tar.gz", "e6f32ef14c518c8d5461ca9d28549b8a5ffe36fda6cc88c74af17c619a78c72a"),
    "pdftex.map": ("https://github.com/TeXlyre/texlyre-busytex-build/releases/download/texlive-full-2026.1.0/pdftex.map", "fa308280648c0cd8bb271b3526f176d975801f16fb7cb33fa2ebfa5414163252"),
    "LICENSE": (f"https://raw.githubusercontent.com/TeXlyre/texlyre-busytex-build/{TEX_BUILD}/LICENSE", "8486a10c4393cee1c25392769ddd3b2d6c242d6ec7928e1414efff7dfb2f07ef"),
    "pdfjs.tgz": ("https://registry.npmjs.org/pdfjs-dist/-/pdfjs-dist-6.5.438.tgz", "7461aefcd27c4ef0dd76f9ca5760f09466eb6b3f934432670c12132e7b3d6faa"),
}
# What the release's basic tree reads and does not hold itself. The installation the packages come from may be newer and
# have it under another name.
TEX_BASE = {
    "tex/latex/pdfmanagement-testphase/pdfmanagement-testphase.sty": (
        "https://texlive2026.texlyre.org/26/pdfmanagement-testphase.sty",
        "bee9d9958819f78e63bb46c46bb1932230f3825d86ff5d939c25dda21ecdef6e",
    ),
}
# The package sources Compile asks by default, in order (`SATEX_TEX_SOURCES`, one per line, overrides them at build time):
# this site's own mirror of the packages it offers and of every file an example's build reads, then TeXlyre's
# TeX Live 2026 server for the rest. An example's build asks no other host (`compile_reads`).
TEX_SOURCES = ["play/texfiles/{name}", "https://texlive2026.texlyre.org/{format}/{name}"]
TEX_TIMEOUT_MS = 8000
TEX_TAGGING = ["tex/latex/pdfmanagement-testphase", "tex/latex/tagpdf", "tex/latex/latex-lab", "tex/generic/colorprofiles"]
TEX_NOT_MIRRORED = re.compile(r"\.(bin|satex-docs|lua|otf|ttf|pdf|txt|md|json|html)$|/(README|LICENSE|CHANGES)[^/]*$")
TEX_MAP = "texmf-var/fonts/map/pdftex/updmap/pdftex.map"
# What the site does not ship of TeX Live's basic tree: other engines, sources, fonts past Computer Modern.
# The package server has all of it.
TEX_LEFT_OUT = re.compile(r"""^(
    fonts/(afm|opentype|source|sfd|misc|pk|truetype)/
    | fonts/type1/(?!public/amsfonts/(cm|cmextra|symbols|latxfont)/)
    | tex/(luatex|lualatex|xelatex|xetex|optex|context|fontinst|plain|latex-dev)/
    | tex/generic/(hyph-utf8|unicode-data|hyphen|ruhyphen|ukrhyph)/
    | tex/latex/texfindpkg/ | texmf-var/luatex-cache/ | texmf-var/web2c/(xetex|luatex|luahbtex|tex)/
    | texmf-var/fonts/map/(dvips|dvipdfmx)/ | bibtex/bib/ | scripts/ | doc/
    | .*\.lua$ | .*/latexrelease\.sty$
)""", re.X)


def tex_core(tar, added):
    """The TeX Live files the site ships, as `[[path, size]…]` and their bytes one after the other: those of `tar` and
    `added` (path below the tree -> bytes)."""
    files, blob = [], bytearray()
    with tarfile.open(fileobj=io.BytesIO(tar)) as t:
        for m in t:
            _, tree, rest = m.name.partition("texmf-dist/")
            if m.isfile() and tree and not TEX_LEFT_OUT.match(rest) and rest != TEX_MAP:
                data = t.extractfile(m).read()
                # kpathsea finds in this tree only what its database names
                if rest == "ls-R":
                    data += "".join(f"\n./{os.path.dirname(p)}:\n{os.path.basename(p)}\n" for p in added).encode()
                files.append([f"/texlive/texmf-dist/{rest}", len(data)])
                blob += data
    for path, data in added.items():
        files.append([f"/texlive/texmf-dist/{path}", len(data)])
        blob += data
    return files, bytes(blob)


def tex_mirror(out, tables, packages, core, pdftex_map, compiles):
    """`play/texfiles/NAME`: the pdfTeX files of the packages the playground offers, flat, the first of a name kept,
    the Type 1 fonts, encodings and virtual fonts of their metrics, and every file an example's build reads
    (`compiles`, name -> path). What the core has stays out. The first source of Compile, on the site's own host.
    Returns the virtual fonts TeX Live lacks of those metrics: asked of nobody."""
    have, size = {Path(p).name for p, _ in core}, 0
    keep = out / "play/texfiles"
    keep.mkdir(parents=True, exist_ok=True)
    def write(name, data):
        nonlocal size
        if name not in have and "/" not in name:
            have.add(name)
            size += len(data)
            (keep / name).write_bytes(data)
    sets = [files for (kernel, _, _), files in zip(KERNELS, tables) if kernel == "pdftex"] + [files for kernel, _, files, _ in packages if kernel == "pdftex"]
    metrics = {Path(p).name for p, _ in core if p.endswith(".tfm")}
    for files in sets:
        for path, data in files.items():
            if path.startswith("/texmf.bundle/") and not TEX_NOT_MIRRORED.search(path):
                write(Path(path).name, data)
                if path.endswith(".tfm"):
                    metrics.add(Path(path).name)
    fonts = set()
    for line in pdftex_map.decode("latin-1").splitlines():
        if line.split(" ", 1)[0] + ".tfm" in metrics:
            fonts.update(re.findall(r"<+\[?([\w.-]+\.(?:pfb|enc))", line))
    # pdfTeX asks for a virtual font of every metric it loads: TeX Live's ships here, the others are absent
    fonts = sorted(fonts - have)
    metrics |= {n for found, _ in compiles.values() for n in found if n.endswith(".tfm")}
    virtual = sorted({f"{Path(m).stem}.vf" for m in metrics} - have)
    found = set()
    for names in (fonts, virtual):
        for at in range(0, len(names), 200):
            for path in proc(["kpsewhich", *names[at:at + 200]], capture_output=True, text=True).stdout.split():
                write(Path(path).name, Path(path).read_bytes())
                found.add(Path(path).name)
    # an example's own reads, whatever their kind: its build then asks no other host
    for name, path in sorted({n: p for found, _ in compiles.values() for n, p in found.items()}.items()):
        write(name, Path(path).read_bytes())
    # a tagged PDF (`\\DocumentMetadata`) reads other files with each of its settings: all of them
    dist = Path(run("kpsewhich", "-var-value", "TEXMFDIST").strip())
    for folder in TEX_TAGGING:
        for path in sorted(p for p in (dist / folder).rglob("*") if p.is_file()):
            write(path.name, path.read_bytes())
    print(f"playground: site mirror of TeX files: {sum(1 for _ in keep.iterdir())} files, {size / 2**20:.0f} MiB", file=sys.stderr)
    return sorted(set(virtual) - found)


def seeds(satex, work, project, packages):
    """Per example, the pdfTeX bundles holding a file its run reads that no named package's closure brings
    (listings' `lstlang1.sty`): the page fetches them before the first run, else that run finds them absent
    and runs again. From the listings of the bundle step's check (`files_read`), no run of its own."""
    tree, kernel = work / "texmf.bundle", KERNELS[0]
    config = (SITE / "playground.yaml").read_text().replace("/texmf.bundle", str(tree)).encode()
    env = dict(os.environ, SATEX_CACHE=str(work / "cache-install"))
    holders, size = {}, {}  # path -> the bundles holding it; bundle -> its bytes
    for k, name, files, _ in packages:
        if k == kernel[0]:
            size[f"{k}/{name}"] = sum(map(len, files.values()))
            for path in files:
                holders.setdefault(path, []).append(f"{k}/{name}")
    out = {}
    for doc in [d for d in sources() if d.suffix == ".tex" and (project / d.name).is_file()]:
        read = files_read(satex, kernel[2], project / doc.name, project, env, config=config)
        each = [holders[key] for p in read if Path(p).is_relative_to(tree) and (key := f"/texmf.bundle/{Path(p).relative_to(tree).as_posix()}") in holders]
        # a file several bundles hold: one already taken, else the smallest
        ids = {h[0] for h in each if len(h) == 1}
        for h in each:
            if not ids.intersection(h):
                ids.add(min(h, key=size.get))
        if ids:
            out[doc.name] = sorted(ids)
    return out


# kpathsea's answer to one lookup (`-kpathsea-debug=32`): the names tried, then the paths found, none when absent
KPSE_SEARCH = re.compile(r"^kdebug:returning from (?:generic )?search\(\[?([^\])]*)\]?\) =>(.*)$", re.M)


def is_context(doc):
    return bool(re.search(r"^%\s*!T[eE]X\s+program\s*=\s*context", doc.read_text(errors="replace"), re.M))


def context_runs(doc):
    """ConTeXt's MkII on pdfTeX, as tex-worker.ts runs it: its format, then the document."""
    tex = ["pdftex", "-kpathsea-debug=32", "-no-shell-escape", "-interaction=nonstopmode"]
    return [[*tex, "-ini", "-etex", "-jobname=cont-en", "cont-en.mkii"],
            [*tex, "-fmt=cont-en", f"-jobname={doc.stem}", f"\\setupoutput[pdftex]\\input {doc.name} "]]


def compile_reads(work, project):
    """Per document the playground offers, what the installation's pdfLaTeX looks up building it (kpathsea's trace,
    two passes with their PDF, so the fonts too; BibTeX's style from the .aux), as `(found, absent)`: the TeX Live files
    it read (name -> path) with the preamble format's `mylatexformat.ltx`, and the names TeX Live lacks (`cmr10.vf`,
    `lstlocal.cfg`). The browser's pdfTeX finds the first on the site and asks nobody for the second.
    A file LaTeX says is not found is said loudly: the browser would ask a package server for it."""
    trees = [Path(t).resolve() for v in ("TEXMFDIST", "TEXMFLOCAL", "TEXMFSYSVAR") if (t := run("kpsewhich", "-var-value", v).strip())]
    def one(doc):
        build = work / "compile-reads" / doc.stem
        shutil.rmtree(build, ignore_errors=True)
        shutil.copytree(project, build, ignore=shutil.ignore_patterns("satex.yaml"))
        read, absent = {run("kpsewhich", "mylatexformat.ltx").strip()}, set()
        latex = ["pdflatex", "-kpathsea-debug=32", "-no-shell-escape", "-interaction=nonstopmode"]
        for args in context_runs(doc) if is_context(doc) else [[*latex, doc.name]] * 2:
            trace = proc(args,
                         cwd=build, capture_output=True, text=True, errors="replace", timeout=300, check=False).stderr
            for names, found in KPSE_SEARCH.findall(trace):
                if found.split():
                    read |= set(found.split())
                else:
                    absent |= set(names.split())
            aux = build / f"{doc.stem}.aux"
            styles = [f"{b.strip()}.bst" for b in re.findall(r"\\bibstyle\{([^}]*)\}", aux.read_text(errors="replace") if aux.is_file() else "")]
            read |= {str(p) for p in kpsewhich(styles, build).values()}
        log = build / f"{doc.stem}.log"
        missing = re.findall(r"^! LaTeX Error: File `([^']+)' not found", log.read_text(errors="replace") if log.is_file() else "", re.M)
        paths = {(build / r).resolve() for r in read if r}
        own = {p.name for p in build.iterdir()}
        shutil.rmtree(build, ignore_errors=True)
        found = {p.name: str(p) for p in sorted(paths) if p.is_file() and any(p.is_relative_to(t) for t in trees) and (p.suffix not in (".fmt", ".map", ".cnf") or is_context(doc) and p.suffix == ".map" and p.name != "pdftex.map") and p.name != "ls-R"}
        # the document's own files and what its runs write are the build's, never TeX Live's
        return missing, found, sorted(n for n in absent - set(found) if n not in own and Path(n).stem.split(".")[0] != doc.stem and "/" not in n and n != "aliases")
    docs = [d for d in sources() if d.suffix == ".tex"]
    done = parallel("[4/4] files each example's build reads", docs, one)
    for d, (missing, _, _) in zip(docs, done):
        if missing:
            print(f"::warning::playground: {d.name}'s build looks for files TeX Live lacks, the browser's TeX asks the package server: {', '.join(missing)}", file=sys.stderr)
    return {d.name: (found, absent) for d, (_, found, absent) in zip(docs, done)}


LM_FACES = {"regular": ("normal", "normal"), "bold": ("bold", "normal"), "italic": ("normal", "italic"), "bolditalic": ("bold", "italic")}


def lm_faces(out):
    """LM Roman 10's text faces as the site serves them, each with its CSS weight and style (GUST Font License)."""
    dist = Path(run("kpsewhich", "-var-value", "TEXMFDIST").strip()).resolve()
    faces = [(dist / "fonts/opentype/public/lm" / f"lmroman10-{n}.otf", w, st) for n, (w, st) in LM_FACES.items()]
    return [{"url": emit(out, f"play/fonts/{f.name}", f.read_bytes()), "weight": w, "style": st} for f, w, st in faces if f.exists()]


def first_answer(satex, out, work, project):
    """The build of the unedited start document the page shows before TeX runs in the browser (tex.ts `shipped`):
    exactly the texts it was made from, and what satex's own build with this machine's TeX wrote of them."""
    files = {n: (project / n).read_text() for n in [SAMPLE, *projects()[SAMPLE]]}
    def built():
        at = work / "first-answer"
        shutil.rmtree(at, ignore_errors=True)
        at.mkdir(parents=True)
        for name, text in files.items():
            (at / name).parent.mkdir(parents=True, exist_ok=True)
            (at / name).write_text(text)
        env = dict(os.environ, SATEX_CACHE=str(work / "cache-install"), SOURCE_DATE_EPOCH="0")
        done = proc([str(satex), "--set", "compile.system=satex", "--set", "compile.explain=false", "--set", "compile.warm=false", "compile", "-f", SAMPLE],
                    cwd=at, env=env, capture_output=True, text=True, errors="replace", check=False)
        wrote = {p.relative_to(at).as_posix(): p.read_bytes() for p in sorted(at.rglob("*"))
                 if p.is_file() and not p.is_relative_to(at / ".satex-build") and p.relative_to(at).as_posix() not in files and p.suffix != ".fls"}
        shutil.rmtree(at, ignore_errors=True)
        return wrote if done.returncode == 0 and f"{Path(SAMPLE).stem}.pdf" in wrote else {}
    wrote = memo(work, "first-answer", [files, installation_stamp(), inspect.getsource(first_answer)], built)
    if not wrote:
        left_out(f"the playground's first PDF: {SAMPLE} does not build here")
        return None
    return {"main": SAMPLE, "files": files, "job": Path(SAMPLE).stem, "command": f"satex compile {SAMPLE}",
            "outputs": [[n, len(d)] for n, d in wrote.items()], "at": emit(out, "play/first.bin.gz", gz(b"".join(wrote.values())))}


def visits(out, work, manifest):
    """What a first visit of each example leaves for the second one (`visit.mjs`: the page's own engine opens it here):
    the states and files of its run, a bundle the page fetches with the example's packages, so its first run is a second
    one. Its `seeds` with the bundles that run found absent at first. Of the start document also the findings and typeset
    rows, which the page shows until that run ends. The engine
    finds the files under keys of its own (text, settings, satex build): one edited or made by another build has none."""
    listing = work / "visit-manifest.json"
    listing.write_text(json.dumps({k: manifest[k] for k in ("js", "wasm", "wasmSize", "kernels", "packages", "seeds", "projects", "texts")}))
    first = manifest["kernels"][0]
    # the page opens a document of another engine with that engine
    opened = [n for n in manifest["samples"] if re.search(r"\.tex$", n) and "\\documentclass" in manifest["texts"][n]
              and not re.search(r"^%\s*!T[eE]X\s+(?:TS-)?program\s*=\s*(?!pdflatex|latex|pdftex)", manifest["texts"][n], re.M)]
    def opens(name):
        at = work / "visits" / name
        shutil.rmtree(at, ignore_errors=True)
        with SLOTS:
            done = subprocess.run(["node", str(SITE / "visit.mjs"), f"{out.resolve().as_uri()}/", str(listing), name, str(at)],
                                  capture_output=True, text=True, errors="replace")
        if done.returncode:
            left_out(f"the stored run of {name}, it opens slowly: {done.stderr[-600:]}")
            return None
        print(f"playground: visit of {done.stdout.strip()}", file=sys.stderr)
        return {**json.loads((at / "view.json").read_text()), "data": (at / "files").read_bytes()}
    parts = [manifest["js"], manifest["wasm"], digest((SITE / "worker.ts").read_bytes()), digest((SITE / "visit.mjs").read_bytes()), first["bundle"], first["args"]]
    texts = lambda n: [manifest["texts"][f] for f in [n, *manifest["projects"].get(n, [])]]
    seen = parallel("[4/4] a first visit of each example", opened, lambda n: memo(
        work, f"visit-{n}", [*parts, texts(n), manifest["seeds"].get(n), [p["bundle"] for p in manifest["packages"]]], lambda: opens(n)))
    entries = {}
    for name, view in zip(opened, seen):
        if view and view["files"]:
            packed = gz(view["data"])
            entries[name] = {"id": f"visit/{name}", "kernel": first["id"], "needs": [], "label": f"{name}'s stored run", "size": len(packed),
                             "bundle": emit_local(out, f"play/visit/{Path(name).stem}.bin.gz", packed), "files": view["files"]}
    start = dict(zip(opened, seen)).get(SAMPLE) or {}
    beside = {**manifest["seeds"], **{n: view["seeds"] for n, view in zip(opened, seen) if view}}
    return {"visits": entries, "seeds": {n: ids for n, ids in beside.items() if ids}, "findings": start.get("findings") or {}, "rows": start.get("rows")}


def sample_texts(project, samples):
    """The texts of the documents the page offers: it shows them before the engine and its bundle are there."""
    return {n: (project / n).read_text() for n in sorted({*samples, *(c for cs in projects().values() for c in cs)})}


def pinned(keep, name, url, want):
    """The bytes of `url`, only if their SHA-256 is `want`; kept in `keep`."""
    keep.mkdir(parents=True, exist_ok=True)
    path = keep / f"{want}-{name}"
    if path.exists() and hashlib.sha256(data := path.read_bytes()).hexdigest() == want:
        return data
    # the release host answers 504 at times: curl retries, `site-work` keeps what landed
    data = subprocess.run(["curl", "-fsSL", "--proto", "=https", "--retry", "4", "--retry-all-errors", "--max-time", "300", url], capture_output=True, check=True).stdout
    got = hashlib.sha256(data).hexdigest()
    if got != want:
        raise ValueError(f"{url}: digest {got}, not {want}")
    path.write_bytes(data)
    return data


def mermaid(out, work):
    """The site's copy of Mermaid and its licence; empty when the download fails, the charts then show as their source."""
    try:
        data = pinned(work / "vendor", "mermaid.tgz", *MERMAID_PACKAGE)
    except (OSError, ValueError, subprocess.CalledProcessError) as e:
        left_out(f"Mermaid, its charts stay source text: {e}")
        return ""
    with tarfile.open(fileobj=io.BytesIO(data)) as t:
        emit(out, "vendor/mermaid-LICENSE.txt", t.extractfile("package/LICENSE").read())
        return emit(out, "vendor/mermaid.min.js", t.extractfile("package/dist/mermaid.min.js").read())


def browser_tex(satex, out, work, tables, packages, project):
    """The manifest's `tex`, or None when a download fails: Compile on a static host then says it has none."""
    obtain = lambda name: pinned(work / "browser-tex", name, *TEX_FILES[name])
    try:
        engine, wasm, tar, map_, licence, pdfjs = map(obtain, TEX_FILES)
        base = {path: pinned(work / "browser-tex", Path(path).name, *at) for path, at in TEX_BASE.items()}
    except (OSError, ValueError, subprocess.CalledProcessError) as e:
        left_out(f"the browser's TeX, Compile on this site says so: {e}")
        return None
    # the installation's font map lines the release's lacks (sansmathaccent's `mathkerncmssi10`): without one pdfTeX
    # looks for a bitmap font of that name, at a package server
    have = {l.split(" ", 1)[0] for l in map_.decode("latin-1").splitlines()}
    local = Path(run("kpsewhich", "pdftex.map").strip()).read_text("latin-1").splitlines()
    map_ += "".join(f"{l}\n" for l in local if l and l[0] not in "%#" and l.split(" ", 1)[0] not in have).encode("latin-1")
    files, blob = tex_core(tar, {**base, TEX_MAP: map_})
    packed = gz(blob)
    texts = [(d.name, d.read_bytes()) for d in sources()] + [(c, (d.parent / c).read_bytes()) for d in sources() for c in projects()[d.name]]
    compiles = memo(work, "compile-reads", [texts, installation_stamp(), inspect.getsource(compile_reads)], lambda: compile_reads(work, project))
    novf = tex_mirror(out, tables, packages, files, map_, compiles)
    with tarfile.open(fileobj=io.BytesIO(pdfjs)) as t:
        lib, worker, pdfjs_licence = (t.extractfile(f"package/{n}").read() for n in ("legacy/build/pdf.min.mjs", "legacy/build/pdf.worker.min.mjs", "LICENSE"))
    with tarfile.open(fileobj=io.BytesIO(tar)) as t:
        terms = b"".join(t.extractfile(f"build/texlive-basic/{n}").read() + b"\n" for n in ("LICENSE.TL", "LICENSE.CTAN"))
    notice = (SITE / "tex-NOTICE.txt").read_bytes().replace(b"__BUILD__", TEX_BUILD.encode())
    return {"worker": emit(out, "play/tex-worker.js", script("tex-worker.js")),
            "engine": emit(out, "play/busytex.engine.js", engine), "wasm": emit(out, "play/busytex.wasm", wasm), "wasmSize": len(wasm),
            "core": emit(out, "play/tex-core.bin.gz", packed), "coreSize": len(packed), "files": files,
            "pdfjs": emit(out, "play/pdf.min.mjs", lib), "pdfWorker": emit(out, "play/pdf.worker.min.mjs", worker),
            "notice": emit(out, "play/tex-NOTICE.txt", b"\n\n".join((notice, licence, pdfjs_licence, terms))), "sources": os.environ.get("SATEX_TEX_SOURCES", "\n".join(TEX_SOURCES)).split(), "timeoutMs": TEX_TIMEOUT_MS,
            # per example, what its build reads beyond the core: fetched side by side before its first pass;
            # and what any example's build looks up that TeX Live lacks (a font's `.vf`): asked of nobody
            "reads": {doc: sorted(set(found) - {Path(p).name for p, _ in files}) for doc, (found, _) in compiles.items()},
            "shipped": first_answer(satex, out, work, project),
            # what any ConTeXt document needs
            "context": sorted({n for d in sources() if is_context(d) for n in compiles[d.name][0]} - {Path(p).name for p, _ in files}),
            "absent": sorted({n for _, absent in compiles.values() for n in absent} | set(novf))}


def tlver_cache(satex, work):
    """`(env, problem)` for a satex run on the version database: the builder's cache, else one fetched into WORK."""
    default = Path(os.environ.get("XDG_CACHE_HOME") or Path.home() / ".cache") / "satex"
    cache = Path(os.environ.get("SATEX_TLVER") or os.environ.get("SATEX_CACHE") or default)
    if not any((cache / "tlver").glob("*/*")):
        cache = work / "cache-tlver"
    env = dict(os.environ, SATEX_CACHE=str(cache), SATEX_NO_SETUP="1")
    if any((cache / "tlver").glob("*/*")):
        return env, None
    fetched = proc([str(satex), "cache", "tlver", "fetch"], env=env, capture_output=True, text=True, check=False)
    return env, fetched.stderr.strip() if fetched.returncode else None


LEFT_OUT = []


def left_out(what):
    """Notes a part this build could not make. A whole build ends by naming them all, and the Pages workflow is red for one."""
    LEFT_OUT.append(" ".join(what.split()))
    print(f"::warning::site: left out: {LEFT_OUT[-1]}", file=sys.stderr)


def texlive_lists(work, repo):
    """The folder of one tlpdb per release the TeX Live page is made from: `SATEX_TLPDB`, else WORK/tlpdb,
    filled by [`fetch_lists`]."""
    if os.environ.get("SATEX_TLPDB"):
        return Path(os.environ["SATEX_TLPDB"])
    lists = work / "tlpdb"
    lists.mkdir(exist_ok=True)
    for year in [] if FAST else fetch_lists(lists, repo, SITE / "texdb"):
        if year < datetime.date.today().year:
            left_out(f"TeX Live {year} on the TeX Live page: no package list")
    return lists


def bulk_list(work, name, url, unpack, valid):
    """One published list of packages, `(path, date)`: fetched when a build runs, else the last one. None without either."""
    path = work / name
    if not FAST:
        try:
            with urllib.request.urlopen(url, timeout=60) as r:
                data = unpack(r.read())
            if not valid(data):
                raise ValueError("not the list expected")
            path.write_bytes(data)
        except (OSError, EOFError, ValueError, KeyError, lzma.LZMAError, tarfile.TarError) as e:
            print(f"texlive: {name} not from {url}: {e}", file=sys.stderr)
    if not path.exists():
        return None
    return path, f"{datetime.datetime.fromtimestamp(path.stat().st_mtime, datetime.timezone.utc):%Y-%m-%d}"


def ctan_list(work):
    """Every package of CTAN, one request for all of them."""
    return bulk_list(work, "ctan-packages.json", "https://ctan.org/json/2.0/packages", bytes,
                     lambda d: isinstance(l := json.loads(d), list) and len(l) > 1000 and all("key" in c for c in l))


def ctan_topics(work):
    """CTAN's own words for its topics."""
    return bulk_list(work, "ctan-topics.json", "https://ctan.org/json/2.0/topics", bytes, lambda d: isinstance(l := json.loads(d), list) and len(l) > 100)


def miktex_list(work):
    """What MiKTeX's package manager reads: the manifests of all its packages, in one archive on CTAN."""
    def unpack(data):
        with tarfile.open(fileobj=io.BytesIO(lzma.decompress(data))) as t:
            return t.extractfile("package-manifests.ini").read()
    return bulk_list(work, "miktex-manifests.ini", "https://mirrors.ctan.org/systems/win32/miktex/tm/packages/miktex-zzdb3-2.9.tar.lzma",
                     unpack, lambda d: d.count(b"\n[") > 1000)


def fill(text, values):
    return re.sub(r"\{\{(\w+)\}\}", lambda m: values.get(m.group(1), m.group(0)), text)


def database_page(out, data, values):
    """The Database page of the manifest `data`, a path below `db/`, its entry for a browser's search box, and
    `now.json`, by which an open page finds the data that replaced its own and the scripts that read it."""
    # a search box needs an absolute address, a preview has its own
    site = os.environ.get("SITE_URL", "https://eagleoutice.github.io/satex-analyzer").rstrip("/")
    search = fill((SITE / "opensearch.xml").read_text(), {"site": site, "icon": values["favicon"]})
    (out / "opensearch.xml").write_text(search)
    values = values | {
        "first": str(FIRST_RELEASE),
        "data": data,
        "texlivejs": emit(out, "texlive.js", script("texlive.js")),
        "modeljs": emit(out, "texlive-model.js", script("texlive-model.js")),
        "optionsjs": emit(out, "texlive-options.js", script("texlive-options.js")),
    }
    (out / "db/index.html").write_text(minify_html(fill((SITE / "texlive.html").read_text(), values)))
    now = {"data": data, "scripts": [values["modeljs"], values["optionsjs"], values["texlivejs"]]}
    (out / "db/now.json").write_text(json.dumps(now))
    # the page's old address: the words and filters asked for come along
    (out / "texlive").mkdir()
    (out / "texlive/index.html").write_text(MOVED)


def texlive(satex, work, out, repo):
    """The Database page's data below `db/`, the path of its manifest there, or None without the package lists."""
    lists = texlive_lists(work, repo)
    if not releases_in(lists):
        left_out(f"the TeX Live page: no package lists in {lists}")
        return None
    kernels = {}
    env, problem = tlver_cache(satex, work)
    if not problem:
        report = proc([str(satex), "cache", "tlver", "report"], env=env, capture_output=True, text=True, check=False)
        kernels = {int(y): (d, int(p)) for y, p, d in re.findall(r"^(\d{4}) .*? patch level (\d+) kernel (\d{4}-\d\d-\d\d) ", report.stdout, re.M)}
    packed = work / "texlive-data"
    shutil.rmtree(packed, ignore_errors=True)
    ctan, miktex, topics = ctan_list(work), miktex_list(work), ctan_topics(work)
    if not ctan:
        left_out("the packages that are only on CTAN: no CTAN list")
    if not miktex:
        left_out("which packages MiKTeX has: no MiKTeX list")
    known = database_facts(work)
    if not known:
        # no `left_out`: such a build is whole, and the page says so itself
        print("texlive: no facts from satex, scripts/texdb.py collect makes them", file=sys.stderr)
    files = tlpdb_site.write(
        lists, packed, kernels, json.loads(ctan[0].read_bytes()) if ctan else None, ctan[1] if ctan else "", known,
        manifests(miktex[0].read_text(errors="replace")) if miktex else None, miktex[1] if miktex else "",
        json.loads(topics[0].read_bytes()) if topics else None)
    data = f"data/{shards.written(files, out / 'db/data')}"
    sizes = {n: len(gzip.compress(files[n], 9, mtime=0)) for n in ("index.json", "text.json")}
    print(f"texlive: {len(releases_in(lists))} releases, first download {sizes['index.json'] // 1024} KiB gz, "
          f"descriptions {sizes['text.json'] // 1024} KiB gz, {sum(map(len, files.values())) // 1024} KiB in all", file=sys.stderr)
    return data


def tlver_data(satex, work, tables, packages):
    """The TeX Live version database `texlive-compat` and `satex query compat` read, cut to the files
    this playground has: `(bytes, releases)`, or None without one (the page then says it does not check).
    Its layers are those of the builder's satex cache (`SATEX_TLVER` names another), else the base pack
    `satex cache tlver fetch` downloads."""
    held = {p.rsplit("/", 1)[-1] for files in [*tables, *(f for _, _, f, _ in packages)] for p in files if p.startswith("/texmf.bundle/")}
    names, out = work / "tlver-files.txt", work / "tlver.tlv"
    names.write_text("".join(f"{n}\n" for n in sorted(held)))
    env, problem = tlver_cache(satex, work)
    if problem:
        # the database is a release asset the maintainer uploads (tlver.yml): a warning, the site goes out without
        print(f"::warning::site: no TeX Live compatibility check, no version database: {' '.join(problem.split())}", file=sys.stderr)
        return None
    out.unlink(missing_ok=True)
    built = proc([str(satex), "cache", "tlver", "build", "--files", str(names), "--out", str(out)], env=env, capture_output=True, text=True, check=False)
    years = re.search(r"releases \(([\d ]+)\)", built.stdout)
    if built.returncode or not years:
        left_out(f"the playground's TeX Live compatibility check, no version database: {built.stderr.strip()}")
        return None
    return out.read_bytes(), [int(y) for y in years[1].split()]


def playground(satex, wasm, work, out):
    offered = package_names()
    # mining the manuals needs no bundle: it runs beside the caches and the rest
    side = concurrent.futures.ThreadPoolExecutor(1)
    mining = side.submit(mine, satex, work, offered)
    sources_ = [(d.name, d.read_bytes()) for d in sources()] + [(c, (d.parent / c).read_bytes()) for d in sources() for c in projects()[d.name]]
    tables, packages, samples, project = memo(
        work, "bundle", [STAMP, offered, sources_, tree_digest(ROOT / "samples"), (SITE / "playground.yaml").read_text(),
                         inspect.getsource(bundle)],
        lambda: bundle(satex, work), key=VIEW, stale=True)  # VIEW: it holds the previews query
    # A --fast build takes the last bundle, made under another key when the interpreter changed: a kernel
    # cache of another key does not load, and the first visit would build the kernel in the browser for minutes.
    # Each kernel's archive is this key's (kernel_caches), a package's of another key is no download.
    for (kernel, _, flags), files in zip(KERNELS, tables):
        files[f"/kernels/{kernel}/satex-cache.bin"] = kernel_caches(satex, work, project, kernel, flags).read_bytes()
    tables, packages = [in_place(files) for files in tables], [(k, n, in_place(files), needs) for k, n, files, needs in packages]
    # a run of a document's own reads these, the stored run of an example (`visits`) does not: a download of its own
    caches = [{p: files.pop(p) for p in [*files] if p.startswith("/cache/package-")} for files in tables]
    # one a package's bundle holds comes with that package, when a document names it
    held = {p for _, _, files, _ in packages for p in files}
    caches = [{p: d for p, d in cached.items() if p not in held} for cached in caches]
    PREVIEWS.update(json.loads(tables[0].get("/cache/previews.json") or b"{}"))
    documented = manuals(satex, work, tables, packages, offered, mining.result())
    side.shutdown()
    # `cargo playground` builds the wasm meanwhile and names it done here.
    ready = os.environ.get("SATEX_WASM_READY")
    while ready and not Path(ready).exists():
        time.sleep(1)
    if ready and Path(ready).read_text() != "ok":
        sys.exit("playground: the wasm build failed")
    wasm_bytes = (wasm / "satex.wasm").read_bytes()
    tlver = tlver_data(satex, work, tables, packages)
    compat = None
    if tlver:
        data, years = tlver
        # a package is checked from the oldest release the data has, until the reader chooses another
        oldest = "".join(f"  {k}: {{texlive: {{min: {years[0]}}}}}\n" for k in ("package", "class"))
        tables[0]["/work/satex.yaml"] += f"profiles:\n{oldest}".encode()
        # fetched only when a package is opened: no part of the first download
        packed = gz(data)
        compat = {"years": years, "bundle": emit(out, "play/tlver.tlv.gz", packed), "label": "TeX Live releases", "size": len(packed),
                  "id": "compat", "files": [["/cache/tlver/db.tlv", len(data)]]}
    # zlib lets go of the GIL: the bundles a change touched are packed side by side
    # The manuals' descriptions follow the first download as the caches do. What each package defines stays in it: the
    # completions before the first run read that.
    for files, later in zip(tables, caches):
        later.update({p: files.pop(p) for p in [*files] if p.endswith(".satex-docs")})
    with concurrent.futures.ThreadPoolExecutor(os.cpu_count()) as pool:
        packs = list(pool.map(lambda files: gz(b"".join(files.values())), [*tables, *caches, *(f for _, _, f, _ in packages)]))
    kernels = []
    for (kernel, label, flags), files, packed, cached, stored in zip(KERNELS, tables, packs, caches, packs[len(tables):]):
        kernels.append({"id": kernel, "label": label, "args": flags, "size": len(packed),
                        **({"badge": EXPERIMENTAL[kernel][0], "note": EXPERIMENTAL[kernel][1]} if kernel in EXPERIMENTAL else {}),
                        "bundle": emit_local(out, f"play/{kernel}.bin.gz", packed),
                        "files": [[path, len(data)] for path, data in files.items()],
                        **({"caches": {"id": f"{kernel}/caches", "kernel": kernel, "needs": [], "label": "package caches and docs", "size": len(stored),
                                       "bundle": emit_local(out, f"play/{kernel}-caches.bin.gz", stored),
                                       "files": [[path, len(data)] for path, data in cached.items()]}} if cached else {})})
    for engine, label, uses in ALIASES:
        base = next(k for k in kernels if k["id"] == uses)
        kernels.append({**base, "engine": engine, "label": label,
                        **({"badge": EXPERIMENTAL[engine][0], "note": EXPERIMENTAL[engine][1]} if engine in EXPERIMENTAL else {})})
    extra = []
    for (kernel, name, files, needs), packed in zip(packages, packs[2 * len(tables):]):
        extra.append({"id": f"{kernel}/{name}", "name": name.removesuffix(".cls"), "kernel": kernel, "needs": needs, "label": name,
                      "size": len(packed), "bundle": emit_local(out, f"play/pkg/{kernel}-{name}.bin.gz", packed),
                      "manual": name.removesuffix(".cls") in documented,
                      "files": [[path, len(data)] for path, data in files.items()]})
    def facts():
        """What satex says about itself: its queries, which of them name their file, its rules, its completions."""
        listed = json.loads(run(str(satex), "query", "--list", "--format", "json"))
        queries = [q["name"] for q in listed]
        about = {q["name"]: q["about"] for q in listed}
        env = dict(os.environ, SATEX_CACHE=str(work / f"cache-{KERNELS[0][0]}"))
        sample = (EXAMPLES / roots(EXAMPLES)[0]).name

        def per_file(query):
            """Whether the query's rows name their file: the playground then shows the open file's rows only."""
            done = proc([str(satex), "query", query, "--filter", f"file={sample}", "--format", "json", "-f", sample],
                                  cwd=project, env=env, capture_output=True, text=True)
            try:
                return done.returncode == 0 and len(json.loads(done.stdout or "[]")) > 0
            except json.JSONDecodeError:
                return False
        rules = {r["code"]: {**r, **json.loads(run(str(satex), "lint", "--explain", r["code"], "--format", "json"))}
                 for r in json.loads(run(str(satex), "lint", "--rules", "--format", "json"))}
        # each example's type plugins: where a plugin shows on it (`places`) makes it the plugin's demo
        plugged = {ex: json.loads(run(str(satex), "query", "type-plugins", "--format", "json", "-f", ex, cwd=project, env=env)) for ex in roots(EXAMPLES)}
        return queries, [q for q in queries if per_file(q)], rules, json.loads(run(str(satex), "completions", "json")), about, plugged
    queries, filtered, rules, completion, query_about, plugged = memo(work, "facts", [tree_digest(project), inspect.getsource(facts)], facts, key=BINARY, stale=True)
    table, files = memo(work, "symbols", [ICON_PACKAGES, inspect.getsource(icons), inspect.getsource(emoji), inspect.getsource(symbols), inspect.getsource(comprehensive), inspect.getsource(categories), GLYPH],
                        lambda: symbols(satex, project, dict(os.environ, SATEX_CACHE=str(work / f"cache-{KERNELS[0][0]}"))), key=VIEW, stale=True)
    table["weight"] = {**established(work, sorted({row[5] for row in table["rows"]})), "kernel": 1, "unicode-math": 1}
    # every rule's card on any page (site.js), from the same records the playground's findings show
    (out / "rules.json").write_text(json.dumps(rules))
    tiles = plugin_tiles(plugged)
    (out / "type-plugins.json").write_text(json.dumps(tiles))
    manifest = {
        "js": emit_local(out, "play/satex.js", (wasm / "satex.js").read_bytes()),
        "wasm": emit_local(out, "play/satex.wasm", wasm_bytes), "wasmSize": len(wasm_bytes),
        "kernels": kernels, "packages": extra, "seeds": seeds(satex, work, project, packages), "unavailable": UNAVAILABLE, "queries": queries, "queryAbout": query_about, "filtered": filtered, "rules": rules,
        "programs": {program: e["kernel"] for e in json.loads((ROOT / "doc/site/engines.json").read_text()) for program in e["programs"]},
        "compat": compat, "firstRelease": FIRST_RELEASE,
        "tex": browser_tex(satex, out, work, tables, packages, project), "tips": [t[0] for t in json.loads((SITE / "tips.json").read_text())],
        "completion": completion, "samples": [s for s in samples if s not in carried()], "sample": SAMPLE, "texts": sample_texts(project, samples), "root": "../",
        "commands": {name: command for name, command in commands().items() if command != "lint"}, "projects": {n: p for n, p in projects().items() if n not in carried()}, "plugins": plugins(), "typePlugins": tiles,
        "symbols": emit(out, "play/symbols.json", json.dumps({**table, "glyphs": emit(out, "play/glyphs.bin.gz", gz(table["glyphs"])),
                                                                "fonts": [emit(out, f"play/fonts/{f.name}", f.read_bytes()) for f in files]}).encode()),
        "xmas": emit(out, "play/penguin.svg", (SITE / "season/penguin-problems.svg").read_bytes()),
        "schema": emit(out, "play/satex.schema.json", (ROOT / "satex.schema.json").read_bytes()),
        # the echo's Latin Modern text faces, for glyphs a page's font subset lacks (a bold title's letters)
        "lm": lm_faces(out),
        # the playground's own settings' defaults (playground.js `play`), from the schema
        # (a map's default is its listed keys' defaults: `shortcuts`)
        "playground": {k: p["default"] if "default" in p else {n: q.get("default") for n, q in p.get("properties", {}).items()} if p.get("type") == "object" else None
                       for k, p in json.loads((ROOT / "satex.schema.json").read_text())["properties"]["playground"]["properties"].items()},
    }
    manifest.update(visits(out, work, manifest))
    kept = manifest["visits"]
    print(f"playground: stored runs of {len(kept)} examples, {sum(v['size'] for v in kept.values()) / 2**20:.1f} MiB gz, "
          f"{kept[SAMPLE]['size'] / 2**20 if SAMPLE in kept else 0:.1f} MiB of it with the page", file=sys.stderr)
    sizes = {k["id"]: f"{k['size'] / 2**20:.1f} MiB gz, {len(k['files'])} files, caches {k.get('caches', {}).get('size', 0) / 2**20:.1f} MiB gz" for k in kernels}
    print(f"playground: wasm {len(wasm_bytes) / 2**20:.1f} MiB, {sizes}; {len(extra)} package bundles on demand, "
          f"{sum(p['size'] for p in extra) / 2**20:.1f} MiB gz in all", file=sys.stderr)
    return manifest, *examples(satex, work, project)


# Icon packages whose own files map each command to a character of their own font.
ICON_PACKAGES = ["fontawesome", "fontawesome5", "fontawesome6", "fontawesome7", "academicons"]


def icons(dist, package):
    r"""[command, codepoint, font file, icon name] of each icon `package` defines, read off its own files: fontawesome5's
    and later's `\__fontawesome_def_icon:nnnnn`, else a `\def\faX{\faicon{name}}` with the name's `\symbol{"…}`.
    The font is the package's own OpenType or TrueType file, the brands one for a brands icon."""
    sty = run("kpsewhich", f"{package}.sty").strip()
    if not sty:
        return []
    texts = "\n".join(p.read_text(errors="replace") for p in Path(sty).parent.iterdir() if p.suffix in (".sty", ".def", ".tex"))
    fonts = sorted(p for d in ("opentype", "truetype") for p in (dist / "fonts" / d / "public" / package).glob("*.[ot]tf"))
    if not fonts:
        return []
    def font(part):
        brands = part.startswith("brands")
        # a brand's one face, else the solid one: the package's default style
        return next((f for f in fonts if ("Brands" in f.name) == brands and (brands or "Solid" in f.name)), fonts[0])
    out = [[cmd, int(code, 16), font(part), name] for cmd, name, part, code in
           re.findall(r'\\__fontawesome_def_icon:nnnnn\{(\\\w+)\}\{([\w-]+)\}\{(\w+)\}\{\d+\}\{"([0-9A-Fa-f]+)\}', texts)]
    codes = dict(re.findall(r'\\csname \w+@([\w-]+)\\endcsname\{+(?:\\\w+)?\\symbol\{"([0-9A-Fa-f]+)\}', texts))
    out += [[cmd, int(codes[name], 16), fonts[0], name] for cmd, name in re.findall(r'\\def(\\\w+)\{+\\\w+icon\{([\w-]+)\}\}', texts) if name in codes]
    return out


def emoji(dist):
    r"""[codepoint, name, description] of each emoji of the `emoji` package that is one character (a variation selector aside):
    `\emoji{name}` sets it, drawn here in the monochrome Noto Emoji font. Empty without the package or the font."""
    table, font = run("kpsewhich", "emoji-table.def").strip(), dist / "fonts/truetype/google/noto-emoji/NotoEmoji-Regular.ttf"
    if not table or not font.is_file():
        return []
    found = re.findall(r"\\__emoji_def:nnnnn \{([^}]*)\} \{([^}]*)\} \{([^}]*)\} \{([^}]*)\}", Path(table).read_text(errors="replace"))
    out = []
    for chars, name, aliases, about in found:
        codes = [int(c, 16) for c in re.findall(r"\^+([0-9a-fA-F]+)", chars) if int(c, 16) != 0xFE0F]
        if len(codes) == 1:
            out.append([codes[0], name, " ".join([about.replace("~", " ").lower(), *re.split(r",\s*", aliases)]).strip()])
    return out


def plugins():
    """satex's plugins, each folder of crates/core/src/plugins with the first sentence of its module docs: the
    playground's Settings lists them with the keys each one reads."""
    out = []
    for path in sorted((ROOT / "crates/core/src/plugins").iterdir()):
        source = path / "mod.rs" if path.is_dir() else path
        if source.suffix != ".rs" or source.stem == "mod" and not path.is_dir() or not source.is_file():
            continue
        doc = " ".join(l.removeprefix("//!").strip() for l in source.read_text().splitlines() if l.startswith("//!"))
        out.append({"name": path.stem, "about": re.split(r"(?<=\.)\s", doc, maxsplit=1)[0] if doc else ""})
    return out


def plugin_tiles(plugged):
    """The type plugins' tiles (site.js `pluginTiles`): `satex query type-plugins` by category, each plugin with
    its switch and default from the schema, its section of the wiki page and, as its demo, the example whose
    run gives it the most places."""
    records = next(iter(plugged.values()), [])
    text = (ROOT / "doc/wiki/type-plugins.md").read_text()
    heads = [(m.start(), m[1].strip()) for m in re.finditer(r"^#{2,3} (.+)$", text, re.M)]
    spans = [(start, end, head) for (start, head), (end, _) in zip(heads, heads[1:] + [(len(text), "")])]
    slug = lambda h: re.sub(r"\s", "-", re.sub(r"[^\w\s-]", "", h.lower()))
    def docs(name):
        head = next((h for _, _, h in spans if h == name), None) or next((h for a, b, h in spans if f"`{name}`" in text[a:b]), None)
        return "wiki/type-plugins.html" + (f"#{slug(head)}" if head else "")
    schema = json.loads((ROOT / "satex.schema.json").read_text())["properties"]
    def switch(name):
        key = f"type_plugins.{name}" if name in schema["type_plugins"]["properties"] else name
        node = {"properties": schema}
        for part in key.split("."):
            node = node.get("properties", {}).get(part, {})
        return f"{key}.enabled", node.get("properties", {}).get("enabled", {}).get("default", True)
    def demo(name):
        places = {ex: next((r.get("places", 0) for r in rs if r["name"] == name), 0) for ex, rs in plugged.items()}
        best = max(places, key=places.get, default=None)
        return best if best and places[best] else None
    out = []
    for r in records:
        if not out or out[-1]["name"] != r["category"]:
            out.append({"name": r["category"], "about": r.get("purpose") or "", "plugins": []})
        key, default = switch(r["name"])
        out[-1]["plugins"].append({"name": r["name"], "about": r["about"], "types": r["types"], "features": r["features"], "works_in": r.get("works_in", {}),
                                   "key": key, "default": default, "docs": docs(r["name"]), "demo": demo(r["name"])})
    return out


GLYPH = 32


def below_words(y0, cell, x0, its, cells):
    """The top `y0` of the glyph box of `cell`, moved below the words over it: a caption or a column head (a line
    without commands) is no part of the symbol."""
    return max([y0, *(d["top"] + d["h"] for d in its
                      if re.search(r"[A-Za-z]{3}", d["txt"]) and d["top"] + d["h"] <= cell["top"]
                      and d["left"] < cell["left"] and d["left"] + d["w"] > x0
                      and not any(abs(d["top"] - e["top"]) < 8 for e in cells))])


def symbol_piece(cols, gap):
    r"""The first and last inked column of the leftmost piece of ink (pieces are over `gap` apart): a symbol, not the
    second column of `\Big` versions or a description, nor the hairline the text before the cell leaves at its edge."""
    starts = [0, *(i for i in range(1, len(cols)) if cols[i] - cols[i - 1] > gap), len(cols)]
    pieces = [cols[a:b] for a, b in zip(starts, starts[1:])]
    piece = next((p for p in pieces if len(p) > 2), pieces[0])
    return piece[0], piece[-1]


def comprehensive(dist):
    r"""The Comprehensive LaTeX Symbol List's inventory, read off its typeset PDF, which shows every symbol
    whatever font or package sets it: [command, package, kind, table title, glyph] of each row of its
    tables, the glyph a bitmap, the bytes width and height then the pixels, 1 bit each (at most GLYPH wide) cut from the page's
    cell left of the monospaced command. The tables' packages are those of the list of tables (`AMS` is
    what the list's introduction says it is), none for the kernel's own. A package that is not installed
    leaves its rows out; a command is kept with its arguments unless they are the examples `{A}`."""
    pdf = dist / "doc/latex/comprehensive/symbols-a4.pdf"
    source = dist / "doc/latex/comprehensive/source/symbols.tex"
    if not pdf.is_file() or not shutil.which("pdftohtml") or not shutil.which("pdftoppm"):
        return []
    import io
    import numpy
    from PIL import Image
    xml = run("pdftohtml", "-xml", "-i", "-stdout", str(pdf))
    fonts = {i: re.sub(r"^\w+\+", "", name) for i, name in re.findall(r'<fontspec id="(\d+)"[^>]* family="([^"]+)"', xml)}
    pages = []
    for chunk in xml.split('<page number="')[1:]:
        its = [{"top": int(t), "left": int(l), "w": int(w), "h": int(h), "font": fonts[f], "txt": html.unescape(re.sub(r"</?[a-z][^>]*>", "", x))}
               for t, l, w, h, f, x in re.findall(r'<text top="(-?\d+)" left="(-?\d+)" width="(\d+)" height="(\d+)" font="(\d+)">(.*?)</text>', chunk)]
        pages.append((int(chunk[:chunk.index('"')]), its))
    size = re.search(r'<page number="1" position="absolute" top="0" left="0" height="(\d+)" width="(\d+)"', xml)
    height, width = int(size[1]), int(size[2])
    ams = re.search(r"means to use the \\AMS\{\} packages, viz\.\\ \\pkgname\{(\w+)\}", source.read_text(errors="replace")) if source.is_file() else None
    # the list of tables: each table's packages and title
    toc = {}
    for _, its in pages:
        for it in its:
            m = re.match(r"Table (\d+):", it["txt"])
            if m and it["left"] < 140 and "SFRM" in it["font"]:
                line = [x for x in its if abs(x["top"] - it["top"]) <= 3 and 150 < x["left"] < 770]
                pkgs = [x["txt"].strip() for x in line if "SFRM" not in x["font"] and re.fullmatch(r"[\w-]+", x["txt"].strip())]
                title = " ".join([it["txt"][len(m[0]):]] + [x["txt"] for x in line if "SFRM" in x["font"]])
                title = re.sub(r"(\s*\.)+\s*\d*\s*$", "", re.sub(r"L A TEX 2\S*", "LaTeX2e", title)).strip()
                toc.setdefault(int(m[1]), ([ams[1] if p == "AMS" and ams else p for p in pkgs], title))
    wanted = sorted({p for ps, _ in toc.values() for p in ps})
    have = {Path(p).stem for p in subprocess.run(["kpsewhich", *[f"{w}.sty" for w in wanted]], capture_output=True, text=True).stdout.split()}
    scale = 3

    def page(number, its, chapter, table):
        """The rows of one page as [table, kind, command, example, glyph], and the table its end is in."""
        caps = sorted((it["top"], int(its[i + 1]["txt"].split(":")[0])) for i, it in enumerate(its[:-1])
                      if it["txt"] == "Table" and "CSC" in it["font"] and re.match(r"\d+:", its[i + 1]["txt"]))
        cells = [it for it in its if re.search(r"TT|Mono", it["font"]) and it["top"] > 130]
        for it in its:
            m = re.fullmatch(r"Chapter (\d+)\.", it["txt"])
            if m and it["top"] < 130:
                chapter = int(m[1])
        out, shot = [], None
        for c in cells:
            tab = table
            for top, n in caps:
                if c["top"] >= top - 2:
                    tab = n
            m = re.match(r"\\(?:[A-Za-z@]+|.)((?:\{[^{}]*\}|\[[^\]]*\])*)", c["txt"])
            name = (m[0] if m[1] not in ("", "{A}", "{}") else m[0][:len(m[0]) - len(m[1])]) if m else c["txt"] if len(c["txt"]) <= 3 and c["txt"].strip() else None
            if not name or tab not in toc or chapter < 2:
                continue
            # prose mentioning a command is no table row: a word right before it
            if any(abs(d["top"] - c["top"]) < 8 and 0 <= c["left"] - d["left"] - d["w"] < 5 and re.search(r"[A-Za-z]{3}", d["txt"]) and d not in cells for d in its):
                continue
            column = sorted((d for d in cells if abs(d["left"] - c["left"]) <= 6), key=lambda d: d["top"])
            i = column.index(c)
            mid = lambda a, b: (a["top"] + a["h"] / 2 + b["top"] + b["h"] / 2) / 2
            y0 = mid(column[i - 1], c) if i else c["top"] - 40
            y1 = mid(c, column[i + 1]) if i + 1 < len(column) else c["top"] + c["h"] + 40
            row = [d["left"] + d["w"] for d in cells if d is not c and d["left"] + d["w"] <= c["left"] + 2 and d["top"] < y1 and d["top"] + d["h"] > y0]
            x0 = max(row, default=c["left"] - 260)
            y0 = below_words(y0, c, x0, its, cells)
            if shot is None:
                shot = numpy.asarray(Image.open(io.BytesIO(subprocess.run(
                    ["pdftoppm", "-gray", "-f", str(number), "-l", str(number), "-scale-to-x", str(width * scale), "-scale-to-y", str(height * scale), str(pdf)],
                    capture_output=True).stdout)).convert("L"))
            cell = shot[int(max(y0, 0) * scale):int(y1 * scale), int(max(x0, 0) * scale):int((c["left"] - 3) * scale)]
            # any colour off the page's white is ink: a flag's yellow stripe as much as its black
            ink = cell < 240
            cols = numpy.flatnonzero(ink.any(0))
            if not len(cols):
                continue
            first, last = symbol_piece([int(col) for col in cols], 9 * scale)
            ink = ink[:, first:last + 1]
            rows = numpy.flatnonzero(ink.any(1))
            if ink.sum() < 4:
                continue
            ink = ink[rows[0]:rows[-1] + 1]
            k = GLYPH / max(ink.shape)
            img = Image.fromarray((ink * 255).astype("uint8")).resize((max(1, round(ink.shape[1] * k)), max(1, round(ink.shape[0] * k))), Image.LANCZOS)
            mask = numpy.asarray(img) > 90
            # a sliver or a speck is a cut that missed the symbol: no glyph beats a blank one
            if mask.sum() < 12 or (min(mask.shape) <= 2 and mask.sum() < max(mask.shape)):
                continue
            out.append([tab, ("text", "math")[chapter == 3] if chapter in (2, 3) else "other", name, c["txt"],
                        bytes(mask.shape[::-1]) + numpy.packbits(mask).tobytes()])
        return out, (caps[-1][1] if caps else table), chapter

    state, found = (None, 0), []
    for number, its in pages:
        if number >= 14:
            out, *state = page(number, its, state[1], state[0])
            found += out
    seen, result = set(), []
    for tab, kind, name, example, glyph in found:
        pkgs, title = toc[tab]
        for pkg in [p for p in pkgs if p in have] or ([] if pkgs else ["kernel"]):
            if (name, pkg) not in seen:
                seen.add((name, pkg))
                result.append([name, pkg, kind, title, glyph])
    return result


def categories(listing):
    """The symbol list's table titles as categories, without the packages they name (`lilyglyphs Named
    Noteheads`: Named Noteheads): the titles, and each name's category as an index into them, from the first table showing it."""
    pkgs = {pkg for _, pkg, *_ in listing}
    # a package's name leads in lowercase (`lilyglyphs Clefs`) or stands between slashes
    clean = lambda t: re.sub(r"^(?:[a-z][\w-]*\s+)+", "", " ".join(w for w in t.split() if w not in pkgs and w != "/")).strip(" ,")
    titles, kinds = [], {}
    for name, _, _, title, _ in listing:
        t = clean(title)
        if t and name not in kinds:
            if t not in titles:
                titles.append(t)
            kinds[name] = titles.index(t)
    return titles, kinds


def database_facts(work):
    """Where satex's runs of the packages are: `--database`, what `scripts/texdb.py collect` keeps, CI's newest pack, the repository's
    pack. None: nowhere."""
    return DATABASE or first_with_results(work / "texdb", work / "texdb-pack", SITE / "texdb")


def established(work, styles):
    """How much each of `styles` is relied on, 0 to 1: the log of how many packages load it, as the database counts
    them ([`loads_of`]), against the most loaded one. 0 for all where no run is there."""
    releases, known = releases_in(work / "tlpdb"), database_facts(work)
    pages = results(known, {year: read(path) for year, path in releases.items()})["pages"] if known else {}
    found = loads_of(pages)
    loads = {name: len(found.get(f"{name}.sty", ())) for name in styles}
    top = math.log1p(max(loads.values(), default=0)) or 1
    return {name: round(math.log1p(count) / top, 2) for name, count in loads.items()}


def symbols(satex, project, env):
    """The symbols the playground's drawing pad matches against, each drawn in the font that sets it:
    unicode-math's table of the installation in unicode-math's default font, and the icon packages'
    commands in their own fonts, then what the symbol list shows beside them. Rows are
    `[codepoint, name, class, description, font, package]`; a font is an index into `fonts`, a package the
    one to load for the name (`satex` `providers`, else the table's own package). A symbol no font here
    sets has font -1 and a seventh field, its index into `glyphs`: the bitmaps (see `comprehensive`) one after the other."""
    dist = Path(run("kpsewhich", "-var-value", "TEXMFDIST").strip()).resolve()
    fonts, rows = [], []
    def font(path):
        if path not in fonts:
            fonts.append(path)
        return fonts.index(path)
    table = run("kpsewhich", "unicode-math-table.tex").strip()
    xetex = run("kpsewhich", "unicode-math-xetex.sty").strip()
    default = re.search(r"\\setmathfont\{([^}]+\.otf)\}", Path(xetex).read_text()) if xetex else None
    math_font = default and run("kpsewhich", default[1]).strip()
    if table and math_font:
        found = re.findall(r'\\UnicodeMathSymbol\{"([0-9A-Fa-f]+)\}\{(\\[A-Za-z]+)\s*\}\{\\math(\w+)\}\{([^}]*)\}', Path(table).read_text())
        math = [[int(c, 16), name, cls, about] for c, name, cls, about in found]
        # the kernel's `\alpha` is math italic, as TeX sets a small Greek letter (`\mitalpha`), a capital
        # `\Gamma` upright (`\mupGamma`)
        names = {n for _, n, *_ in math}
        italic = {n[4:]: c for c, n, cls, _ in math if n.startswith("\\mit") and cls == "alpha"}
        math += [[italic.get(n[4:], c) if "small" in about else c, "\\" + n[4:], cls, about] for c, n, cls, about in list(math)
                 if n.startswith("\\mup") and cls == "alpha" and "\\" + n[4:] not in names]
        request = json.dumps({"file": SAMPLE, "queries": [{"type": "providers", "names": sorted({n for _, n, *_ in math})}]})
        done = proc([str(satex), "query", "--request", "-", "-f", SAMPLE], input=request, cwd=project, env=env, capture_output=True, text=True)
        try:
            provider = {r["name"]: r["package"] for r in json.loads(done.stdout)[0]["records"]}
        except (json.JSONDecodeError, IndexError, KeyError):
            provider = {}
        f = font(Path(math_font))
        rows += [[c, name, cls, about, f, provider.get(name, "unicode-math")] for c, name, cls, about in math]
        # the plain text characters, which no list of commands shows: `?` is typed as it is, the special ones as TeX spells them
        spelled = {"#": r"\#", "$": r"\$", "%": r"\%", "&": r"\&", "_": r"\_", "{": r"\{", "}": r"\}", "~": r"\textasciitilde", "^": r"\textasciicircum", "\\": r"\textbackslash"}
        rows += [[ord(c), spelled.get(c, c), "text", unicodedata.name(c).lower(), f, "kernel"] for c in map(chr, range(33, 127))]
    for package in ICON_PACKAGES:
        # the icon's own name (`skull-crossbones`) is what a search finds it by
        rows += [[code, cmd, "icon", name.replace("-", " "), font(path), package] for cmd, code, path, name in icons(dist, package)]
    # the emoji package's, a set of its own that the drawing pad leaves out unless asked (draw.js `DRAW.off`)
    noto = dist / "fonts/truetype/google/noto-emoji/NotoEmoji-Regular.ttf"
    rows += [[code, f"\\emoji{{{name}}}", "icon", about, font(noto), "emoji"] for code, name, about in emoji(dist)]
    # the symbol list's rows: a command a font already sets only gains the packages the list gives it; the
    # rest (text characters and commands, accents, other fonts' symbols) are drawn from the list's own page
    known, taken, glyphs = {}, {(r[1], r[5]) for r in rows}, {}
    for r in rows:
        known.setdefault(r[1], r)
    # a cell of these tables shows a sample (an accent on letters, `\arg` as a word), not a symbol to draw
    sample = re.compile(r"(?<!Musical )Accents|Log-like|Alphabets")
    listing = comprehensive(dist)
    titles, kinds = categories(listing)
    for name, pkg, kind, title, bitmap in listing:
        if (name, pkg) in taken or sample.search(title):
            continue
        taken.add((name, pkg))
        base = known.get(name)
        rows.append([*base[:5], pkg] if base and base[4] >= 0 else [0, name, kind, title, -1, pkg, glyphs.setdefault(bitmap, len(glyphs))])
    return {"fonts": [p.name for p in fonts], "rows": rows, "glyphs": b"".join(glyphs), "categories": titles, "kinds": kinds}, fonts


def release_anchors(changelog):
    """Each release's heading in the changelog page, as pandoc's `gfm` names it."""
    return {v: f"v{v.replace('.', '')}-{date}" for v, date in bench_releases.released(changelog)}


def compile_stats(path):
    """The landing page's line on compile speed: the benchmark page only, which has every number
    and its spread (scripts/bench_compile.py). The page itself shows none: ratios this close to
    latexmk's say little at a glance."""
    return '<p class="small"><a href="bench/index.html#compile">Compile benchmarks</a></p>'


def check_described(satex, work, texts):
    """Fails at once where `texts` name a primitive that has no description: the hover cards would only after
    every long step."""
    names = set().union(*(sem.mark_cards(markdown(t), ())[1] for t in texts))
    probe = work / "probes" / "described.tex"
    probe.parent.mkdir(parents=True, exist_ok=True)
    probe.write_text("\\documentclass{article}\n\\begin{document}\nText.\n\\end{document}\n")
    def bare(kernel):
        ask = ["query", "scope", "--all", "--filter", "tag=primitive", "--format", "json", "-f", str(probe)]
        said = run(str(satex), *kernel[2], *ask)
        return {r["name"] for r in json.loads(said) if not r.get("does")}
    jobs = [(k[0], k) for k in KERNELS if k[0] != "plain"]
    found = set().union(*parallel("primitives the pages name", jobs, lambda job: bare(job[1])))
    if lacking := sorted(n for n in names & found if n.removeprefix("\\") not in sem.DESCRIBE):
        raise sem.Missing(f"no description for {', '.join(lacking)}: add it to its entry and run satex-doc")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--satex", type=Path, required=True, help="the native satex binary")
    ap.add_argument("--wasm", type=Path, default=Path("."), help="directory with the Emscripten satex.js and satex.wasm")
    ap.add_argument("--out", type=Path, required=True)
    ap.add_argument("--work", type=Path, help="scratch directory (default: OUT/../site-work)")
    ap.add_argument("--precompress", action="store_true",
                    help="write a .gz beside each compressible file, for a server that serves those as GitHub Pages compresses")
    ap.add_argument("--no-minify", action="store_true", help="ship scripts, styles and pages as written (no source maps), for debugging")
    ap.add_argument("--docs-only", action="store_true", help="only the documentation pages (the wiki, the semantics and the hover cards): no playground, home, draw or bench pages")
    ap.add_argument("--from-disk", action="store_true", 
                    help="write what a playground opened from disk loads, without a server (a third more of the site)")
    ap.add_argument("--fast", action="store_true",
                    help="leave the slow steps (package caches, hover cards, manuals, the examples' results, showcase captures) "
                         "to the next build: take their last results, else none")
    ap.add_argument("--database", type=Path, metavar="PACK", help="only the Database page, of this pack of scripts/texdb.py")
    ap.add_argument("--listings-only", action="store_true",
                    help="only run satex over every example and package in every kernel, and fail if one crashes or lists a name no file has")
    ap.add_argument("--fresh", action="store_true", help="redo every satex run instead of reusing WORK/listings.json and WORK/memo")
    ap.add_argument("--keep-listings", action="store_true",
                    help="reuse the files each package was listed to read across satex builds (a development loop: "
                         "a file a changed interpreter reads besides is missing from the bundle until --fresh)")
    args = ap.parse_args()
    # The build makes the caches it ships itself: no satex run of it starts a background builder that
    # outlives the build (`satex cache build --background`, cli/cache/background.rs).
    os.environ["SATEX_NO_SETUP"] = "1"
    # Ctrl+C stops the build: the terminal signals the satex runs too, and worker threads must not
    # start more of them, so the process ends at once instead of unwinding the main thread only.
    for stop in (signal.SIGINT, signal.SIGTERM):
        signal.signal(stop, lambda number, _: os._exit(128 + number))
    global MINIFY, SCRATCH, BINARY, KEY, VIEW, FRESH, FAST, FROM_DISK, SATEX, SITE, EXAMPLES, LISTINGS_FILE, STAMP, DATABASE
    DATABASE = args.database and args.database.resolve()
    SATEX, MINIFY = args.satex.resolve(), not args.no_minify
    about = json.loads(subprocess.run([str(SATEX), "--format", "json", "--version"], capture_output=True, text=True).stdout or "{}")
    BINARY, FRESH, FAST = binary_digest(SATEX, about), args.fresh, args.fast
    FROM_DISK = args.from_disk
    # `--version` names the key at once; `satex cache` (an older binary) first builds the kernel's cache for it
    KEY = BINARY if args.docs_only else about.get("cache_key") or json.loads(
        proc([str(SATEX), "cache", "--format", "json"], capture_output=True, text=True).stdout or "{}").get("key") or BINARY
    # a release key names no source (format.rs `cache_key`): its runs follow the whole binary
    VIEW = digest((KEY + reporting({"crates/editor/src", "src/bin"})).encode()) if re.search(r"d[0-9a-f]{16}$", KEY) else BINARY
    out, work = args.out.resolve(), (args.work or args.out.resolve().parent / "site-work").resolve()
    shutil.rmtree(out, ignore_errors=True)
    out.mkdir(parents=True)
    work.mkdir(parents=True, exist_ok=True)
    SCRATCH = work
    # One state of the site's sources for the whole build: an edit made while it runs reaches the next one,
    # never half of this one (a page from after the edit with a script from before it).
    snapshot = work / "site-src"
    shutil.rmtree(snapshot, ignore_errors=True)
    shutil.copytree(SITE, snapshot, ignore=shutil.ignore_patterns("__pycache__", "*.pyc"))
    SITE, EXAMPLES = snapshot, snapshot / "examples"
    if not (args.listings_only or args.database):
        sem.load_primitives(SATEX, work / "primitives.json")
    listings = LISTINGS_FILE = work / "listings.json"
    STAMP = installation_stamp() + ("" if args.keep_listings else ";" + KEY)
    if listings.exists() and not args.fresh:
        # a listing with a name no file has is an older satex's fault: listed again
        LISTINGS.update((k, v) for k, v in json.loads(listings.read_text()).items() if isinstance(v, dict) and all(map(str.isprintable, v["paths"])))
    if args.listings_only:
        bundle(SATEX, work, listings_only=True)
        sys.exit("\n".join(["satex is at fault:", *sorted(FAULTS)]) if FAULTS else None)

    cargo = (lambda m: m["package"] | m["workspace"]["package"])(tomllib.loads((ROOT / "Cargo.toml").read_text()))
    homepage, repo = cargo["homepage"].rstrip("/") + "/", cargo["repository"].rstrip("/")
    release, release_title = version(cargo)
    template = (SITE / "template.html").read_text()
    (out / "play").mkdir()
    svgs = logo(work)
    assets = {name: emit(out, "favicon.png" if name == "favpng" else f"logo-{name}.svg", data) for name, data in svgs.items()}
    penguins = [emit(out, f"{n}.svg", (SITE / "season" / f"{n}.svg").read_bytes()) for n in ("penguin", "penguin-wave", "penguin-problems")]
    assets |= {
        "css": emit(out, "style.css", (SITE / "style.css").read_bytes()),
        "escapejs": emit(out, "escape.js", script("escape.js")),
        "sketchjs": emit(out, "sketch.js", script("sketch.js")),
        "strokesjs": emit(out, "strokes.js", script("strokes.js")),
        "sitejs": emit(out, "site.js", script("site.js")),
        "clijs": emit(out, "cli.js", script("cli.js")),
        "cmjs": emit(out, "codemirror.js", script("codemirror.js")),
        "playjs": emit(out, "play/playground.js", script("playground.js")),
        "drawjs": emit(out, "draw.js", script("draw.js")),
        "lengthsjs": emit(out, "lengths.js", script("lengths.js")),
        "snapshotjs": emit(out, "snapshot.js", script("snapshot.js")),
        "viewsjs": emit(out, "views.js", script("views.js")),
        "texjs": emit(out, "tex.js", script("tex.js")),
        "bibjs": emit(out, "bib.js", script("bib.js")),
        "dialogsjs": emit(out, "dialogs.js", script("dialogs.js")),
        "layersjs": emit(out, "layers.js", script("layers.js")),
        "pdfeditjs": emit(out, "pdfedit.js", environment_defaults() + script("pdfedit.js")),
        "mathlayoutjs": emit(out, "mathlayout.js", script("mathlayout.js")),
        "actionsjs": emit(out, "actions.js", script("actions.js")),
        "refactorjs": emit(out, "refactor.js", script("refactor.js")),
    }
    table = pages()
    nav = sidebar(table)
    order = chapters(table)
    stamp = os.environ.get("SOURCE_DATE_EPOCH")
    when = datetime.datetime.fromtimestamp(int(stamp), datetime.UTC) if stamp else datetime.datetime.now(datetime.UTC)
    built = when.date().isoformat()
    # the version's hover says when this site was built, to the minute: a pre-release says which one it is
    release_title = f"{release_title}; built {when:%Y-%m-%d %H:%M} UTC"

    def shell(root):
        """What the template's header and footer fill, for a page `root` up from the site's root."""
        return {"root": root, "season": " ".join(root + x for x in penguins), "version": release, "versiontitle": release_title, "repository": repo, "description": html.escape(cargo["description"]),
                "crate": cargo["name"], "date": built, **assets,
                "opensearch": f'<link rel="search" type="application/opensearchdescription+xml" title="SaTeX Database" href="{root}opensearch.xml">' if TEXLIVE else "",
                "texlivenav": f'<a href="{root}db/index.html">Database</a>' if TEXLIVE else ""}

    def chrome(root):
        """The template's header and footer, for a page with its own body."""
        return {k: fill(re.search(rf"<{k}\b.*?</{k}>", template, re.S)[0], shell(root)) for k in ("header", "footer")}

    global TEXLIVE
    lists_data = None if args.docs_only else texlive(args.satex.resolve(), work, out, repo)
    TEXLIVE = bool(lists_data)
    if args.database:
        if not TEXLIVE:
            sys.exit("no page: there are no package lists")
        assets["docsearch"] = emit(out, "docs.json", b"[]")  # its search box finds no documentation: none is built
        return database_page(out, lists_data, {**shell("../"), **chrome("../")})
    charts = mermaid(out, work)
    # The Lean model: names and types from the environment, memoized while the sources stay the same.
    lean_src = ROOT / "semantics/lean"
    lean_files = sorted(lean_src.rglob("*.lean"), key=str) + [SITE / "export.lean"]
    lean_files = [p for p in lean_files if ".lake" not in p.parts]
    decls = memo(work, "lean-decls", [digest(b"".join(p.read_bytes() for p in lean_files))], lambda: sem.export(lean_src, SITE / "export.lean"))
    commit = run("git", "-C", str(ROOT), "rev-parse", "HEAD").strip()
    sem_ids = {m[1]: m[1] + "-" + re.sub(r"\s", "-", re.sub(r"[^\w\s-]", "", m[2].replace("`", "").lower())) for m in re.finditer(r"^## (\d+)\. (.+)$", (ROOT / "SEMANTICS.md").read_text(), flags=re.M)}
    lean_env, refs, lean, lean_pages, _ = sem.build(ROOT, repo, commit, decls, sem_ids)
    lean_table = {f"semantics/lean/Satex/{s}.lean": f"lean/{s.lower()}.html" for s in sem.LEAN}

    def page(dst, title, body, side=True, kind=None):
        root = "../" * dst.count("/")
        body = body.replace('src="#mermaid"', f'src="{root}{charts}"') if charts else body.replace(MERMAID, "")
        side_html = markdown(nav).replace(f'href="@ROOT@{dst}"', f'href="@ROOT@{dst}" aria-current="page"').replace("@ROOT@", root) if side else ""
        values = {"title": html.escape(title), "root": root, "body": body, "sidebar": side_html, **shell(root),
                  "class": kind or ("doc" if side else "home")}
        text = fill(template, values)
        (out / dst).parent.mkdir(parents=True, exist_ok=True)
        (out / dst).write_text(minify_html(text))

    def commit_ranges(body):
        """An entry's commit links, those next to each other in the history merged into one range link."""
        order = subprocess.run(["git", "rev-list", "--reverse", "--abbrev-commit", "HEAD"], cwd=ROOT, capture_output=True, text=True).stdout.split()
        place = {h[:7]: i for i, h in enumerate(order)}
        link = re.compile(r'<a href="([^"]*/commit/)([0-9a-f]{7,})"><code>[0-9a-f]+</code></a>')
        def merge(m):
            found = link.findall(m[0])
            base = found[0][0]
            hashes = sorted({h[:7] for _, h in found}, key=lambda h: place.get(h, -1))
            runs = []
            for h in hashes:
                if runs and h in place and runs[-1][-1] in place and place[h] == place[runs[-1][-1]] + 1:
                    runs[-1].append(h)
                else:
                    runs.append([h])
            def chip(run):
                if len(run) == 1:
                    return f'<a href="{base}{run[0]}"><code>{run[0]}</code></a>'
                compare = base.replace("/commit/", f"/compare/{run[0]}~1...{run[-1]}")
                return f'<a href="{compare}" title="{len(run)} commits"><code>{run[0]}…{run[-1]}</code></a>'
            return " ".join(chip(r) for r in runs)
        return re.sub(r'(?:<a href="[^"]*/commit/[0-9a-f]{7,}"><code>[0-9a-f]+</code></a>\s*)+', merge, body)

    def docs():
        done, names = [], page_names(table)
        for src, dst in table.items():
            text = strip_banner((ROOT / src).read_text())
            body = rewrite(markdown(text), src, table | lean_table, homepage, repo, out, "../" * dst.count("/"))
            if dst == "changelog.html":
                body = re.sub(r"<li>(?:<p>)?<code>(feat|fix|perf|docs|build)</code>", lambda m: f'<li><span class="badge b-{m[1]}">{m[1]}</span>', body)
                # the TeX Live versions an entry is for, as a second badge
                body = re.sub(r'(<span class="badge b-\w+">\w+</span>)\s*<code>(TL [^<]+)</code>', r'\1<span class="badge b-tl">\2</span>', body)
                body = bind_commit_links(commit_ranges(body))
            if dst == "wiki/formal-semantics.html":
                body = formal(body)
            body = code_blocks(tex_blocks(body, None if args.docs_only else args.satex.resolve(), work))
            nav_html = chapter_nav(dst, order)
            body = body.replace("</h1>", "</h1>" + nav_html, 1) + nav_html if nav_html else body
            done.append((dst, names.get(dst) or title_of(text), body))
        return done

    def formal(body):
        """The formal page: its two placeholders filled from semantics/mapping.md and primitives.tsv."""
        lean.prefix, lean.here, lean.used = "../lean/", None, {}
        mapped = sem.mapping((ROOT / "semantics/mapping.md").read_text().split("\n", 1)[1], lean, refs, lambda t: rewrite(markdown(t), "semantics/mapping.md", table | lean_table, homepage, repo, out, "../"))
        prims, rows = sem.primitives((ROOT / "semantics/primitives.tsv").read_text(), lean, refs)
        formal.rows = rows
        index = {n: sem.hover(d) for n, d in lean.used.items()}
        return body.replace("<!--satex-site:mapping-->", mapped).replace("<!--satex-site:primitives-->", prims) + \
            f'<script type="application/json" id="lean-decls">{json.dumps(index, ensure_ascii=False).replace("</", "<\\/")}</script>'

    def marked(body, extra=()):
        """`body` with its card keys marked, and those keys: of its code spans and its `tex` blocks."""
        body, found = sem.mark_cards(body, extra)
        blocks = re.findall(r'<pre class="tex">.*?</pre>', body, re.S)
        return body, found | {html.unescape(n) for block in blocks for n in re.findall(r'data-cs="([^"]+)"', block)}

    def cards_scope(pages_done, readme_parts):
        bodies = [body for _, _, body in pages_done.result()] + list(readme_parts.values())
        with stage("hover cards: satex query scope --all per engine"):
            return scope_cards(args.satex.resolve(), work, {n for body in bodies for n in marked(body)[1]})

    readme = (ROOT / "README.md").read_text()
    check_described(args.satex.resolve(), work, [strip_banner((ROOT / src).read_text()) for src in table])
    md = lambda text: rewrite(markdown(text), "README.md", table, homepage, repo, out, "")
    parts = {"intro": md(intro(readme)), "install": md(install(readme))}
    # The pages and the hover cards' satex runs beside the playground's, which they need none of.
    with concurrent.futures.ThreadPoolExecutor(2) as side:
        pages_done = side.submit(docs)
        scoped = side.submit(cards_scope, pages_done, dict(parts))
        manifest, shown, live = ({"symbols": ""}, "", {}) if args.docs_only else playground(args.satex.resolve(), args.wasm.resolve(), work, out)
        written = pages_done.result()
    save_listings()
    manifest["worker"] = minify_script(script("worker.js").decode())
    parts |= {"examples": shown, "manifest": json.dumps(manifest).replace("</", "<\\/"), "root": "../"}
    # Hover cards: every code span naming a control sequence, on every page; the data of those names in one JSON.
    names, pending = set(), []
    for dst, title, body in written:
        body, found = marked(body, PREVIEW_NAMES())
        names |= found
        pending.append((dst, title, body))
    for key in ("intro", "install"):
        parts[key], found = marked(parts[key], PREVIEW_NAMES())
        names |= found
    card_data = sem.cards(names, formal.rows, lean, refs, *scoped.result(), {k.split(":", 1)[1]: v for k, v in PREVIEWS.items()}, sem.example_defs(pending))
    # satex's own comment directives: no package defines them
    card_data.update((k, v) for k, v in sem.directive_cards(ROOT).items() if k in names)
    assets["cards"] = emit(out, "cs-cards.json", json.dumps(card_data, ensure_ascii=False, separators=(",", ":")).encode())
    # the command line's help on every page's `satex …` lines (cli.js), from clap's command tree
    sections = [s for d in written for s in search_sections(*d)]
    if TEXLIVE:
        sections.append(["db/index.html#", "Database", "TeX Live and CTAN packages", "TeX Live releases, commands, signatures, effects, findings, packages added removed updated, versions, documentation, license, CTAN, texdoc"])
    assets["docsearch"] = emit(out, "docs.json", json.dumps(sections, ensure_ascii=False, separators=(",", ":")).encode())
    assets["cli"] = emit(out, "cli.json", run(str(args.satex.resolve()), "completions", "json").encode())
    print(f"cards: {len(card_data)} of {len(names)} control sequences named in code spans", file=sys.stderr)
    # a name without a card is plain code: a hover never says only that it knows nothing
    print(f"cards: names without a definition: {' '.join(sorted(set(names) - set(card_data)))}", file=sys.stderr)
    pending = [(dst, title, sem.unmark(body, card_data)) for dst, title, body in pending]
    parts = {k: sem.unmark(v, card_data) if isinstance(v, str) else v for k, v in parts.items()}
    for dst, title, body in pending:
        page(dst, title, body)
    for stem, body in lean_pages.items():
        page(f"lean/{stem.lower()}.html", f"{stem}.lean", body)
    if args.docs_only:
        sem.check_links(out, refs.used)
        check_published(out)
        return
    def home():
        nav = shell("")["texlivenav"]
        db = re.search(r'href="([^"]+)"', nav)[1] if nav else ""
        parts["showcase"] = showcase(out, live, out / Path(db).parent / lists_data if db else None, db)
        parts["compilestats"] = compile_stats(SITE / "bench/compile.json")
        page("index.html", "Static Analysis for (La)TeX and Friends", fill((SITE / "home.html").read_text(), {
            **assets, **parts, "texlivelink": f'<a class="button ghost" href="{db}">Database</a>' if db else "", "version": release, "versiontitle": release_title, "repository": repo, "description": html.escape(cargo["description"])}), side=False)
    home()
    compat = '<a href="../db/index.html" target="_blank" title="TeX Live releases and packages">releases</a>' if TEXLIVE else ""
    page("play/index.html", "Playground", fill((SITE / "play.html").read_text(), {**assets, **parts, "texlivecompat": compat}), side=False, kind="play")
    if TEXLIVE:
        database_page(out, lists_data, {**shell("../"), **chrome("../")})
    # Draw alone, to embed: its own page without the site's chrome
    (out / "draw").mkdir(exist_ok=True)
    (out / "draw/index.html").write_text(minify_html(fill((SITE / "draw.html").read_text(), {**shell("../"), "symbols": manifest["symbols"]})))
    # the library search alone, as Draw
    if not args.docs_only:
        (out / "search").mkdir(exist_ok=True)
        lib = emit(out, "library.json", library(args.satex.resolve(), work))
        (out / "search/index.html").write_text(minify_html(fill((SITE / "search.html").read_text(), {**shell("../"), **chrome("../"), "library": lib, "searchjs": emit(out, "search.js", script("search.js"))})))
    (out / "bench").mkdir(exist_ok=True)
    for name in ("data.json", "compile.json"):
        data = SITE / "bench" / name
        if data.exists():
            shutil.copy2(data, out / "bench" / name)
        else:
            (out / "bench" / name).write_text("[]\n")
    changelog = (ROOT / "CHANGELOG.md").read_text()
    if lost := bench_releases.missing(changelog, json.loads((SITE / "bench/data.json").read_text())):
        print(f"bench: not measured: {', '.join(lost)}", file=sys.stderr)
    page("bench/index.html", "Benchmarks", fill((SITE / "bench.html").read_text(), {"root": "../", "repository": repo,
        "benchjs": emit(out, "bench.js", script("bench.js")), "anchors": json.dumps(release_anchors(changelog)),
        "releases": json.dumps(bench_releases.released(changelog))}), side=False, kind="bench")
    (out / ".nojekyll").write_text("")
    with stage("link check"):
        sem.check_links(out, refs.used)
        check_chrome(out, TEXLIVE)
        check_published(out)
    if SKIPPED:
        print(f"fast build: left to the next build: {', '.join(sorted(set(SKIPPED)))}", file=sys.stderr)
    else:
        prune_memo()
    with stage("offline bundle list"):
        offline(out)
    # the showcase's captures follow the UI they show: stale ones are taken again from this build
    if not FAST and recapture(out):
        home()
    if args.precompress:
        with stage("gzip of the site"):
            precompress(out)
    # a --fast build leaves out what the whole one after it makes
    if not FAST:
        (work / "left-out.txt").write_text("".join(f"{w}\n" for w in LEFT_OUT))
        if LEFT_OUT:
            print("\nsite: THIS SITE LACKS\n" + "".join(f"  - {w}\n" for w in LEFT_OUT), file=sys.stderr)


def database_window(data, db):
    """The showcase's window on the Database page: per command of DB_COMMANDS the packages that define it, the
    first one with its facts, all read from the page's own data files in `data`. Empty without satex's facts."""
    read = lambda name: json.loads((data / name).read_bytes())
    index, short = read("index.json"), read("short.json")
    part = lambda name: read(name) if (data / name).is_file() else None
    rows, esc = index["packages"], html.escape
    link = lambda pkg, cmd="": f'{db}#p={urllib.parse.quote(pkg)}' + (f"&amp;c={urllib.parse.quote(cmd)}" if cmd else "")
    facts = lambda name: read(f"p/{name}.json") if (data / f"p/{name}.json").is_file() else {}
    tabs, panels = [], []
    for cmd in DB_COMMANDS:
        owners = letters.found("n", cmd, part) or []
        page = facts(rows[owners[0]][0]) if owners else {}
        own = next((c for c in page.get("cmds", []) if c["n"] == cmd and c.get("use")), None)
        if not own:
            continue
        first, used = rows[owners[0]][0], rows[owners[0]][8]
        release = next((v for v in reversed(read(f"d-{shard_of(first)}.json")[first].get("d", [])) if v), "")
        works = [y for y, how in page.get("works", {}).items() if how == "ok"]
        about = [release and f"version {release}", works and f"SaTeX loads it in TeX Live {', '.join(works)}", used and f"loaded by {used} packages"]
        hits = []
        for at in owners[:DB_HITS]:
            name = rows[at][0]
            sig = next((c for c in facts(name).get("cmds", []) if c["n"] == cmd), {})
            use = f'<code class="db-use">{esc(sig["use"])}</code>' if sig.get("use") else ""
            more = f'<span>{esc(", ".join(a for a in about if a))}</span>' if name == first else ""
            hits.append(f'<li><a href="{link(name, cmd)}">{esc(name)}</a> {use}<span>{esc(short[at])}</span>{more}</li>')
        left = len(owners) - len(hits)
        key = re.sub(r"\W", "", cmd)
        tabs.append(f'<button type="button" role="tab" aria-selected="{"false" if tabs else "true"}" id="db-tab-{key}" aria-controls="db-{key}"><code>{esc(cmd)}</code></button>')
        panels.append(f'<div class="case db-hits" role="tabpanel" id="db-{key}" aria-labelledby="db-tab-{key}"{" hidden" if panels else ""}>'
                      f'<h4>{len(owners)} packages define <code>{esc(cmd)}</code></h4><ul>{"".join(hits)}</ul>'
                      + (f'<a href="{db}#q={urllib.parse.quote(cmd)}">{left} more →</a>' if left > 0 else "") + '</div>')
    if not tabs:
        return ""
    return (f'<figure class="shot shot-big shot-db" id="shot-database"><div class="shot-stage"><div class="shot-win db-win">'
            f'<form class="db-search" role="search" action="{db}"><input name="q" type="search" value="{esc(DB_COMMANDS[0])}" aria-label="search the database" autocomplete="off" spellcheck="false"><button>Search</button></form>'
            f'<div class="contrast" role="tablist" aria-label="example commands">{"".join(tabs)}</div>{"".join(panels)}</div></div>'
            f'<figcaption><h3><a class="shot-anchor" href="#shot-database">Database</a></h3><p>{len(rows):,} packages of TeX Live and CTAN. Search a command or a package.</p>'
            f'<a class="shot-try" href="{db}">Open the database →</a></figcaption></figure>')


def showcase(out, live, database=None, db=""):
    """The landing page's showcase: per entry of showcase/shots.json its light and dark images
    (showcase/capture.mjs takes them from a built playground), sized so the page never shifts, in a
    window frame; a `before` image beside them, a looping video over them where the capture made one.
    The small entries go into one card grid after the rest."""
    spec, src = json.loads((SITE / "showcase/shots.json").read_text()), SITE / "showcase/img"
    (out / "showcase").mkdir(exist_ok=True)
    size = lambda f: tuple(int.from_bytes(f.read_bytes()[o:o + 4], "big") for o in (16, 20))

    # git holds only the sources (a PNG still, a WebM video); the smaller formats are derived here once per
    # source, kept in the work directory, so a capture never commits five files
    derived_dir = SCRATCH / "showcase-derived"
    derived_dir.mkdir(parents=True, exist_ok=True)
    recipes = {
        "avif": lambda i, o: ["avifenc", "-q", "60", "-s", "4", "-j", "1", str(i), str(o)],
        # ImageMagick 7, else libwebp's own encoder (Debian ships no `magick`)
        "webp": lambda i, o: ["magick", str(i), "-quality", "80", "-define", "webp:method=6", str(o)] if shutil.which("magick")
        else ["cwebp", "-quiet", "-q", "80", "-m", "6", str(i), "-o", str(o)],
        "mp4": lambda i, o: ["ffmpeg", "-y", "-loglevel", "error", "-i", str(i), "-c:v", "libx264", "-crf", "27", "-preset", "slow",
                             "-profile:v", "high", "-pix_fmt", "yuv420p", "-movflags", "+faststart", "-an", str(o)],
    }

    def derive(source, ext):
        """`source` in format `ext`, made once per source content; None without the encoder."""
        target = derived_dir / f"{digest(source.read_bytes())}.{ext}"
        if not target.exists():
            cmd = recipes[ext](source, target)
            if not shutil.which(cmd[0]) or subprocess.run(cmd, capture_output=True).returncode or not target.exists():
                return None
        return target

    def pictures(stem, alt, loop=False):
        pics = []
        for scheme in ("light", "dark"):
            still, video = src / f"{stem}-{scheme}.png", src / f"{stem}-{scheme}.webm"
            width, height = size(still)
            shutil.copy2(still, out / "showcase" / still.name)
            sources = ""
            for ext, kind in (("avif", "image/avif"), ("webp", "image/webp")):
                if made := derive(still, ext):
                    shutil.copy2(made, out / "showcase" / f"{stem}-{scheme}.{ext}")
                    sources += f'<source type="{kind}" srcset="showcase/{stem}-{scheme}.{ext}">'
            # a video's name carries its content's hash: a browser's cached copy of an older take never plays
            vstem = f"{stem}-{scheme}.{digest(video.read_bytes())[:10]}" if video.exists() else ""
            if video.exists():
                shutil.copy2(video, out / "showcase" / f"{vstem}.webm")
                if made := derive(video, "mp4"):
                    shutil.copy2(made, out / "showcase" / f"{vstem}.mp4")
            pics.append(f'<picture class="shot-{scheme}">{sources}'
                        f'<img src="showcase/{stem}-{scheme}.png" width="{width}" height="{height}" style="--w:{width};--h:{height}" alt="{alt if scheme == "light" else ""}" loading="lazy" decoding="async"></picture>')
            # the video plays over its poster, the still: site.js loads it near the viewport, never under reduced motion
            if (src / f"{stem}-{scheme}.webm").exists():
                # a demo loops over its first frame, the still: no gap and no jump when it starts over
                again = f' loop poster="showcase/{still.name}?v={digest(still.read_bytes())[:8]}"' if loop else ""
                pics.append(f'<video class="shot-video shot-{scheme}" width="{width}" height="{height}"{again} muted playsinline preload="none" aria-hidden="true" '
                            f'data-src="showcase/{vstem}"></video>')
        return "".join(pics)

    # the capture as cut out, no title bar around it
    def window(stem, alt):
        return f'<div class="shot-win">{pictures(stem, alt)}</div>'

    # TikZ is written with its italic k, as its manual does
    tikz = lambda text: text.replace("TikZ", "Ti<i class=\"tk\">k</i>Z")
    # each entry's title links to it (`#shot-table`): site.js scrolls there and shows it
    title = lambda s: f'<h3><a class="shot-anchor" href="#shot-{s["name"]}">{tikz(html.escape(s["title"]))}</a></h3>'
    figures, cards = [], []
    # a live window's demo (`"demo": name`): that capture plays in the window until a click makes it the editor
    has = lambda name: all((src / f"{name}-{scheme}.png").exists() for scheme in ("light", "dark"))
    demos = {s["demo"] for s in spec["shots"] if s.get("live") and s.get("demo") and has(s["demo"])}
    for s in spec["shots"]:
        name, alt = s["name"], html.escape(f'{s["title"]}: {s.get("caption") or s["alt"]}')
        note = f'<p>{tikz(html.escape(s["caption"]))}</p>' if "caption" in s else ""
        if name in demos:
            continue
        if s.get("live"):
            # a live editor in the same frame: until site.js starts the engine in view, the build's run of
            # its text stands there, findings underlined and the typeset text beside
            lines, data = live[name]
            demo = f'<div class="live-demo">{pictures(s["demo"], "", loop=True)}</div>' if s.get("demo") in demos else ""
            # the bar under the window: one slim row, the status and, while the demo plays, the button that ends it
            go = '<button type="button" class="live-demo-hint">Click to type yourself</button>' if demo else ""
            # the window keeps the demo's aspect ratio while it plays: nothing below it moves
            ratio = ' style="--demo-ar: {} / {}"'.format(*size(src / f'{s["demo"]}-light.png')) if demo else ""
            figures.append(f'<figure class="shot shot-big shot-live" id="shot-{name}" data-name="{html.escape(s["file"])}"><div class="shot-stage"><div class="shot-win">'
                           f'<div class="live-grid"{ratio}><pre class="src live-src live-poster"><code>{lines}</code></pre><div class="ex-side typeset live-ts" aria-label="what SaTeX computes it typesets"></div>{demo}</div>'
                           f'<div class="live-bar"><p class="muted live-status" aria-live="polite">{html.escape(s["demo-status"] if demo else s["status"])}</p>{go}</div></div></div>'
                           f'<script type="application/json" class="ex-data">{data}</script>'
                           f'<figcaption>{title(s)}{note}'
                           f'<a class="shot-try" href="play/index.html">The full playground →</a></figcaption></figure>')
            continue
        if not has(name):
            continue
        # the link opens the example and, once its run is in, the widget the shot shows (playground.js `satexOpen`)
        w = s.get("open")
        # an entry `on` an example shows its own text: the link carries it, as a permalink does (playground.js `restore`)
        hash = s["file"]
        if "on" in s:
            deflate = zlib.compressobj(9, wbits=-zlib.MAX_WBITS)
            packed = deflate.compress(json.dumps({"f": s["file"], "t": s["text"]}).encode()) + deflate.flush()
            hash = "s=" + base64.urlsafe_b64encode(packed).decode().rstrip("=")
        hash += "".join(f"&{k}={urllib.parse.quote(str(v), safe='')}" for k, v in zip(("widget", "at", "k"), w or []))
        try_it = f"play/index.html#{hash}"
        tags = s.get("tags", ["Before", "After"])
        # two captures of one dialog, the first behind the second and offset: its two pages at once
        if s.get("stack") and (src / f"{name}-back-light.png").exists():
            stage = f'<div class="shot-stack">{window(f"{name}-back", "")}{window(name, alt)}</div>'
        else:
            stage = (f'<div class="shot-pair"><div><span class="shot-tag">{tags[0]}</span>{window(f"{name}-before", "")}</div>'
                     f'<div><span class="shot-tag">{tags[1]}</span>{window(name, alt)}</div></div>'
                     if (src / f"{name}-before-light.png").exists() else window(name, alt))
        (figures if s.get("big") or s.get("wide") else cards).append(
            f'<figure class="shot{" shot-big" if s.get("big") or s.get("wide") else ""}{" shot-wide" if s.get("wide") else ""}" id="shot-{name}"><a class="shot-stage" href="{html.escape(try_it)}" tabindex="-1">{stage}</a>'
            f'<figcaption>{title(s)}{note}'
            f'<a class="shot-try" href="{html.escape(try_it)}">Try it in {"the playground" if "on" in s else html.escape(s["file"])} →</a></figcaption></figure>')
    # the small entries: one grid of cards, side by side as far as the page is wide
    if database and (window_ := database_window(database, db)):
        after = next((i + 1 for i, f in enumerate(figures) if 'id="shot-tikz"' in f), len(figures))
        figures.insert(after, window_)
    return "\n".join(figures + [f'<div class="cards" role="region" aria-label="More of what SaTeX shows, {len(cards)} cards">{"".join(cards)}</div>'])


# what a showcase capture shows: the playground's code and style, besides its example and its entry
SHOT_SOURCES = ("escape.js", "tex.js", "playground.js", "lengths.js", "snapshot.js", "sketch.js", "strokes.js", "views.js", "bib.js", "dialogs.js", "layers.js", "pdfedit.js", "mathlayout.js", "actions.js", "refactor.js", "draw.js", "site.js", "style.css", "play.html", "quiet.mjs", "showcase/capture.mjs")


def recapture(out):
    """Takes again, from the built site in `out`, every showcase capture whose inputs changed since it was taken
    (showcase/img/keys.json); the rest stay. Without Chromium or the encoders the last captures stay, with a warning.
    SATEX_SHOTS=off skips it. Whether any capture is new."""
    if os.environ.get("SATEX_SHOTS") == "off":
        return False
    # the captures land in the repository, where the next build finds them, and in this build's snapshot
    spec, img = json.loads((SITE / "showcase/shots.json").read_text()), ROOT / "doc/site/showcase/img"
    keys_file = img / "keys.json"
    keys = json.loads(keys_file.read_text()) if keys_file.exists() else {}
    ui = b"".join(script(f) if f.endswith(".js") else (SITE / f).read_bytes() for f in SHOT_SOURCES)
    source = lambda s: next((d / s.get("on", s["file"]) for d in (EXAMPLES, ROOT / "samples") if (d / s.get("on", s["file"])).exists()), None)
    key = lambda s: digest(ui + json.dumps(s, sort_keys=True).encode() + source(s).read_bytes())
    # an entry whose example is not there yet (a feature still to come) waits
    due = {s["name"]: key(s) for s in spec["shots"] if not s.get("live") and source(s)}
    # entries that need the local compile server are taken against `satex-playground --dev` on this build, when it is
    # built beside the satex binary (`cargo playground`); else they keep their last images
    play = SATEX.parent / "satex-playground" if SATEX else None
    served = {s["name"] for s in spec["shots"] if s.get("server")}
    needs_server = [] if play and play.is_file() else [n for n, k in due.items() if keys.get(n) != k and n in served]
    due = {n: k for n, k in due.items() if n not in needs_server}
    # a capture that failed on these inputs waits for them to change: no retry on every build
    due = {n: k for n, k in due.items() if keys.get(n) not in (k, f"failed {k}") or keys[n] == k and not all((img / f"{n}-{c}.png").exists() for c in ("light", "dark"))}
    # `cargo playground --dev` reuses an old build: an example changed since is not in it, so its shot would wait for what never comes
    built = (out / "play/index.html").read_text()
    by_name = {s["name"]: s for s in spec["shots"]}
    size = lambda n: len(source(by_name[n]).read_bytes())
    stale = [n for n in due if (m := re.search(rf'"/work/{re.escape(by_name[n]["file"])}", (\d+)', built)) and int(m[1]) != size(n)]
    due = {n: k for n, k in due.items() if n not in stale}
    if stale:
        print(f"showcase: kept {', '.join(stale)}: the built site in {out} has an older example, rebuild it (no --dev, or delete the output) and build again", file=sys.stderr)
    if needs_server:
        print(f"showcase: kept {', '.join(needs_server)}: they compile through the local playground server, and no satex-playground stands beside {SATEX} (cargo playground builds it); retake with ONLY={','.join(needs_server)} node doc/site/showcase/capture.mjs http://127.0.0.1:8000/ while cargo playground serves", file=sys.stderr)
    if not due:
        return False
    chrome = os.environ.get("CHROME") or next(iter(sorted(Path.home().glob(".cache/ms-playwright/chromium-*/chrome-linux64/chrome"), reverse=True)), None)
    missing = [t for t in ("node", "magick", "pngquant", "optipng", "ffmpeg") if not shutil.which(t)] + ([] if chrome else ["chromium"])
    if missing:
        print(f"showcase: {len(due)} captures out of date, kept: no {', '.join(missing)}", file=sys.stderr)
        return False
    import http.server, functools
    http.server.SimpleHTTPRequestHandler.extensions_map[".wasm"] = "application/wasm"
    # cross-origin isolated from the first load, as `cargo playground` serves it (crates/cli/src/cli/gui/http.rs): every take sees
    # the page alike, not the first one without and the next ones with the isolation the service worker adds
    isolate = lambda self: (self.send_header("Cross-Origin-Opener-Policy", "same-origin"), self.send_header("Cross-Origin-Embedder-Policy", "credentialless"),
                            http.server.SimpleHTTPRequestHandler.end_headers(self))
    quiet = type("Quiet", (http.server.SimpleHTTPRequestHandler,), {"log_message": lambda *a: None, "end_headers": isolate})
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), functools.partial(quiet, directory=str(out)))
    threading.Thread(target=server.serve_forever, daemon=True).start()
    began = time.monotonic()
    # The recordings show how fast the playground is: taken on a busy machine they show a compile five times as slow
    # as it is, and their browsers load it further. A busy machine (load over a quarter of the cores) keeps the last
    # captures; SATEX_SHOTS=force takes them anyway.
    cores = os.cpu_count() or 2
    if os.getloadavg()[0] > cores / 4 and os.environ.get("SATEX_SHOTS") != "force":
        server.shutdown()
        print(f"showcase: {len(due)} captures out of date, kept: the machine is busy (load {os.getloadavg()[0]:.1f} of {cores} cores); "
              "build again when it is idle, or SATEX_SHOTS=force", file=sys.stderr)
        return False
    # browsers by what the machine has free now: about 3 GB each with the engine, two idle cores each, two at most;
    # shots that compile one at a time, so no take waits for another's engine
    idle = cores - os.getloadavg()[0]
    slots = max(1, min(2, available_memory() // (3 * 2**30), int(idle) // 2))
    if any(n in served for n in due):
        slots = 1
    names, url = list(due), f"http://127.0.0.1:{server.server_address[1]}/"
    urls, playground = {}, None
    if any(n in served for n in names):
        # a free port, then the playground server on it, the build's pages with this checkout's scripts
        import socket
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        playground = subprocess.Popen([str(play), "--dev", "--port", str(port), "--out", str(out.resolve())], cwd=ROOT, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        for _ in range(600):
            try:
                urllib.request.urlopen(f"http://127.0.0.1:{port}/play/index.html", timeout=2).close()
                break
            except Exception:
                time.sleep(0.5)
        urls = {n: f"http://127.0.0.1:{port}/" for n in names if n in served}
    print(f"showcase: recording {len(names)} shots again in {slots} browsers (load {os.getloadavg()[0]:.1f}) because their example, settings or the page code changed: {', '.join(names)}", file=sys.stderr)
    finished = [0]

    def run(part):
        t0 = time.monotonic()
        out = subprocess.run(["nice", "-n", "10", "node", str(SITE / "showcase/capture.mjs"), urls.get(part[0], url), str(img)],
                             env=dict(os.environ, ONLY=",".join(part), CHROME=str(chrome)), capture_output=True, text=True).stdout
        finished[0] += 1
        got = sorted(set(re.findall(r"^ok +\S+ (light|dark)", out, re.M)))
        print(f"showcase: [{finished[0]}/{len(names)}] {part[0]}: {' and '.join(got) or 'failed'} in {time.monotonic() - t0:.0f} s", file=sys.stderr)
        return out
    try:
        with concurrent.futures.ThreadPoolExecutor(slots) as pool:
            outputs = list(pool.map(run, [[n] for n in names]))
    finally:
        server.shutdown()
        if playground:
            playground.terminate()
            playground.wait()
    done = type("Done", (), {"stdout": "\n".join(outputs)})
    ok = re.findall(r"^ok +(\S+) (light|dark)", done.stdout, re.M)
    taken = [n for n in due if (n, "light") in ok and (n, "dark") in ok]
    keys.update((n, due[n] if n in taken else f"failed {due[n]}") for n in due)
    # only the sources go into git, and a shot whose still barely changed keeps its files (no churn in the history)
    def alike(a, b):
        try:
            from PIL import Image, ImageChops, ImageStat
            x, y = Image.open(a).convert("RGB"), Image.open(b).convert("RGB")
            return x.size == y.size and max(ImageStat.Stat(ImageChops.difference(x, y)).mean) < 1.5
        except Exception:
            return False
    repo = SITE / "showcase/img"
    same = lambda png: (repo / png.name).exists() and (png.resolve() == (repo / png.name).resolve() or alike(png, repo / png.name))
    for f in sorted(img.iterdir()):
        if f.name.split("-")[0] not in taken or f.suffix not in (".png", ".webm"):
            continue
        # a video goes with its still: kept when the still is
        if same(f.with_suffix(".png")):
            continue
        shutil.copy2(f, repo / f.name)
    keys_file.write_text(json.dumps(keys, indent=1, sort_keys=True) + "\n")
    failed = [line for line in done.stdout.splitlines() if line.startswith("FAIL")]
    print(f"showcase: {len(taken)} of {len(due)} captures taken again in {time.monotonic() - began:.0f} s" + "".join(f"\n  {f}" for f in failed), file=sys.stderr)
    return bool(taken)


def offline(out):
    """`play/offline.json` (what the service worker keeps: `core` to start, `more` in the background, with sizes)
    and `play/sw.js`, versioned by what they list."""
    page = (out / "play/index.html").read_text()
    manifest = json.loads(re.search(r'id="satex-play" type="application/json">(.*?)</script>', page, re.S).group(1).replace("<\\/", "</"))
    symbols = json.loads((out / manifest["symbols"]).read_text())
    core = sorted({m for m in re.findall(r"(?:\.\./)+([\w./-]+-[0-9a-f]{12}\.[\w.]+)", page)} | {
        manifest["js"], manifest["wasm"], manifest["schema"], manifest["symbols"], manifest["kernels"][0]["bundle"], *[v["bundle"] for n, v in manifest["visits"].items() if n == manifest["sample"]], *filter(None, [((manifest["tex"] or {}).get("shipped") or {}).get("at")]), symbols["glyphs"], *symbols["fonts"], "rules.json"})
    packages = sorted(manifest["packages"], key=lambda p: p["id"])
    kernels = manifest["kernels"]
    more = [[e["bundle"], e["size"]] for e in [*(k["caches"] for k in kernels[:1] if "caches" in k), *kernels[1:], *(k["caches"] for k in kernels[1:] if "caches" in k), *packages, *(v for n, v in manifest["visits"].items() if n != manifest["sample"])]]
    listing = {"core": core, "more": more}
    version = digest(json.dumps(listing).encode() + page.encode() + script("sw.js"))
    (out / "play/offline.json").write_text(json.dumps({"version": version, **listing}))
    (out / "play/sw.js").write_text(minify_script((SITE / "sw.js").read_text().replace("__VERSION__", version)))
    print(f"playground: offline {len(core)} files to start, {len(more)} bundles, {sum(m[1] for m in more) / 2**20:.0f} MiB gz more", file=sys.stderr)


COMPRESSIBLE = {".html", ".js", ".css", ".json", ".svg", ".wasm", ".txt", ".xml", ".map"}


def precompress(out):
    """`name.gz` beside each compressible file where it is smaller: what a server
    that compresses on the fly, as GitHub Pages does, would send."""
    for path in out.rglob("*"):
        # a file another build removed meanwhile is skipped, never a failed build
        try:
            if path.is_file() and path.suffix in COMPRESSIBLE and path.stat().st_size > 1024:
                packed = gzip.compress(path.read_bytes(), compresslevel=9, mtime=0)
                if len(packed) < path.stat().st_size:
                    path.with_name(path.name + ".gz").write_bytes(packed)
        except FileNotFoundError:
            continue


if __name__ == "__main__":
    began = time.monotonic()
    main()
    # where the time went: the satex runs' seconds against the build's, and the slowest runs
    took = sum(t for t, _ in RUNS)
    print(f"playground: {len(RUNS)} satex runs, {took:.0f} s of {JOBS} slots' time in {time.monotonic() - began:.0f} s; slowest: "
          + "; ".join(f"{t:.0f} s {c[:90]}" for t, c in sorted(RUNS, reverse=True)[:5]), file=sys.stderr)
