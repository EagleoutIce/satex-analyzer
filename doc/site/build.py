#!/usr/bin/env python3
"""Builds the project site and its playground. All content comes from the repository and the TeX installation, none is
copied by hand.

build.py --satex target/release/satex --wasm target/wasm32-unknown-emscripten/release --out site-out
"""

import argparse, contextlib, functools, io, tarfile, math, unicodedata, base64, concurrent.futures, datetime, gzip, hashlib, html, inspect, json, lzma, os, pickle, re, shutil, signal, subprocess, sys, tempfile, threading, time, tomllib, urllib.parse, urllib.request, zlib
from pathlib import Path

import semantics as sem

ROOT = Path(__file__).resolve().parents[2]
SITE = ROOT / "doc" / "site"
sys.path.insert(0, str(ROOT / "scripts"))
import bench_releases
import site_names
import tlpdb_site
from pkgdb import letters, shards, tagging, web
from pkgdb.export import commands_of
from pkgdb.pack import first_with_results, results
from pkgdb.package_pages import loads_of
from pkgdb.schema import Column, shard_of
from pkgdb.tlpdb import FIRST_RELEASE, fetch_lists, manifests, parse, read, releases_in, releases_of, whole_list, with_catalogue

MOVED = """<!doctype html>
<html lang="en"><meta charset="utf-8"><title>Database \u00b7 SaTeX</title><link rel="canonical" href="../db/index.html">
<script>location.replace('../db/index.html' + location.search + location.hash);</script>
<noscript><meta http-equiv="refresh" content="0; url=../db/index.html"></noscript>
<p><a href="../db/index.html">The Database is here.</a></p></html>
"""
TEXLIVE = False
DB_COMMANDS = ("\\toprule", "\\enquote", "\\cref", "\\includegraphics")
DB_HITS = 4


# A build must not ask the first-start question or leave the detached cache builder running, which outlives it.
os.environ.setdefault("SATEX_NO_SETUP", "1")


def ours(cwd):
    """Marks the `satex.yaml` this build wrote in `cwd` as the user's own, so it may name TeX trees."""
    own = Path(cwd or "/nowhere") / "satex.yaml"
    return ["--config", str(own.resolve())] if own.is_file() else []


def proc(cmd, **kw):
    """`subprocess.run`, limiting satex processes to JOBS at once."""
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


JOBS = int(os.environ.get("SATEX_SITE_JOBS") or max(1, min(os.cpu_count() or 2, available_memory() // 2**31)))
SLOTS, RUNS = threading.BoundedSemaphore(JOBS), []


BOARD = {"lines": {}, "drawn": 0, "lock": threading.Lock()}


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
    """`f` of each job, JOBS at a time, with a progress bar on a terminal."""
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

    def tick():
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
LISTINGS = {}
STAMP = ""
LISTINGS_FILE = None


SAVING = threading.Lock()


def save_listings(after=0):
    """Writes the listings where the last write is `after` seconds old: a stopped build keeps its runs."""
    with SAVING:
        if LISTINGS_FILE and time.time() - (LISTINGS_FILE.stat().st_mtime if LISTINGS_FILE.is_file() else 0) >= after:
            tmp = LISTINGS_FILE.with_suffix(".tmp")
            tmp.write_text(json.dumps(dict(LISTINGS)))
            tmp.replace(LISTINGS_FILE)


BINARY, KEY, VIEW, FRESH, FAST, SATEX = "", "", "", False, False, None
MEMO_USED = set()
# What this build computed anew, for its last lines: the rest was remembered.
MADE, LISTED_ANEW = [], []
SKIPPED = []
FAULTS = []


def prune_memo():
    """Removes memo files replaced by this build. Labels it did not ask for keep theirs."""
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
    """`make()`, cached in WORK/memo under `label` while `parts` (inputs) and `key` (satex code) are unchanged. With
    --fast a slow step (`later`) reuses its last result or returns `later` without storing it."""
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
    skipped, lacking = len(SKIPPED), len(LEFT_OUT)
    MADE.append(label)
    value = make()
    # nor one that lacks something: the next build tries again, and says so again
    if value is not None and len(LEFT_OUT) == lacking and (len(SKIPPED) == skipped or stale):
        path = path if len(SKIPPED) == skipped else path.with_name(f"{label}-{slot}-stale.pkl")
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(pickle.dumps(value))
    return value


def answer(done, what, default, take=lambda said: said):
    """`take` of the JSON the satex run `done` printed. A run that printed none is no empty answer: the build is left
    without `what`, and says so."""
    try:
        return take(json.loads(done.stdout))
    except (json.JSONDecodeError, IndexError, KeyError):
        left_out(f"{what}: satex gave no answer (exit {done.returncode}): {(done.stderr or done.stdout)[-300:]}")
        return default


def reporting(skip):
    """Digest of the reporting code, which changes what a run prints but not its analysis."""
    listed = re.search(r"const REPORTING: &\[&str\] = &\[(.*?)\];", (ROOT / "crates/core/build.rs").read_text(), re.S)[1]
    above = [*(f"crates/{c}/src" for c in ("reports", "rules", "editor", "cli")), *(f"src/{p.name}" for p in (ROOT / "src").iterdir())]
    paths = [ROOT / p for p in [*(f"crates/core/{p}" for p in re.findall(r'"([^"]+)"', listed)), *above] if p not in skip]
    files = sorted(f for p in paths for f in ([p] if p.is_file() else p.rglob("*")) if f.is_file())
    return digest(b"".join(str(f.relative_to(ROOT)).encode() + f.read_bytes() for f in files))


GZ_USED = set()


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
    """Digest of the binary without build time and commit, so relinking the same code keeps the caches."""
    data = satex.read_bytes()
    for stamp in filter(None, (about.get("built"), about.get("commit"))):
        data = data.replace(stamp.encode(), b"")
    return digest(data)


def tree_digest(root):
    """What the text files under `root` say."""
    return digest(b"".join(p.name.encode() + p.read_bytes() for p in sorted(root.rglob("*"))
                           if p.is_file() and p.suffix in (".tex", ".bib", ".sty", ".cls", ".yaml", ".cfg", ".def", ".txt")))


def installation_stamp():
    """What TeX files are installed. Where TeX Live has its package database, its revisions and the file lists name it:
    alike in every container of one image after the same installs, while the times of the `ls-R` files differ."""
    lsr = sorted(run("kpsewhich", "--all", "ls-R").split())
    database = Path(run("kpsewhich", "-var-value", "TEXMFROOT").strip()) / "tlpkg/texlive.tlpdb"
    if not database.is_file():
        return ";".join(f"{p}:{os.stat(p).st_mtime_ns}" for p in lsr)
    return digest(b"\0".join([database.read_bytes(), *(p.encode() + b"\0" + Path(p).read_bytes() for p in lsr)]))


def files_read(satex, flags, doc, cwd, env, config=b"", absent=False):
    """The files `satex query files` lists for `doc`, cached. With `absent`, the names looked for and not found."""
    # the paths it lists are absolute: another checkout's listing names another checkout's files
    job = digest(json.dumps([flags, str(doc), str(cwd), digest(config)]).encode())
    inputs = digest(json.dumps([doc.read_bytes().decode(errors="replace"), STAMP]).encode())
    if job in LISTINGS and LISTINGS[job]["inputs"] != inputs and FAST:
        SKIPPED.append("listings")
    elif LISTINGS.get(job, {}).get("inputs") != inputs:
        engine = " ".join(flags[1::2])
        LISTED_ANEW.append(job)
        # satex ends every run by its own limits, which count steps: a slower machine lists the same files
        done = proc([str(satex), *flags, "query", "files", "-f", str(doc), "--format", "json"],
                    cwd=cwd, env=env, capture_output=True, text=True)
        if not done.stdout.strip():
            FAULTS.append(f"{Path(doc).name} ({engine}) listed no files (exit {done.returncode})")
            print(f"playground: {FAULTS[-1]}", file=sys.stderr)
            return []
        names = [entry.get("path") or f"?{entry['file']}" for entry in json.loads(done.stdout) if "path" in entry or entry.get("kind") == "absent"]
        names = [n for n in names if "\0" not in n]  # a document can look for any text, no file has this one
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


def default_settings():
    """The schema's defaults the scripts of a page use until a run's `satex/names` tells the document's own."""
    settings = json.loads((ROOT / "satex.schema.json").read_text())["properties"]
    config = {
        "math_environments": settings["conventions"]["properties"]["completion"]["properties"]["math_environments"],
        "verbatim": settings["lints"]["properties"]["early"]["properties"]["verbatim"],
    }
    return {key: node["default"] for key, node in config.items()}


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


SHIPPED = ["src", "crates", "build.rs", "Cargo.lock", "samples", "doc/site", ":(exclude)doc/site/*test.mjs", ":(exclude)doc/site/chaos.mjs"]


def version(cargo):
    """The crate's version, starred when what the site ships differs from the release tag or there is no tag."""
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
    """The wiki's sidebar, its GitHub wiki names resolved to site pages, a group's title a link to its first page."""
    by_name = wiki(table)
    text = re.sub(r"^\*\*([^\[\]*]+)\*\*\n(- \[[^\]]*\](\([^)]+\)))", r"**[\1]\3**\n\2", sidebar_text(table), flags=re.M)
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


MERMAID_PACKAGE = ("https://registry.npmjs.org/mermaid/-/mermaid-11.16.1.tgz", "ebd9885111092c78cefc79a76f6c1dc34ed5b834b02ae8f338227ce79c003de4")
MERMAID = ('<script src="#mermaid"></script><script>'
           'mermaid.initialize({ startOnLoad: false, theme: "neutral", flowchart: { nodeSpacing: 18, rankSpacing: 46, padding: 8, subGraphTitleMargin: { top: 4, bottom: 10 }, curve: "basis", useMaxWidth: matchMedia("(max-width: 52rem)").matches } }); mermaid.run();</script>')
# the four kinds of node of the wiki's pictures: the site colours them by its theme (style.css), GitHub by these lines
THEMED = re.compile(r"^ *classDef (?:src|open|out|ty-\w+) .*\n?", re.M)


def markdown(text):
    """The page's HTML; a Mermaid block becomes a diagram drawn in the browser."""
    text = re.sub(r"(?ms)^```math\n(.*?)^```$", r"$$\1$$", re.sub(r"\$`([^`\n]+)`\$", r"$\1$", text))
    body = run("pandoc", "-f", "gfm+tex_math_dollars", "-t", "html5", "--mathml", "--syntax-highlighting=none", "--wrap=none", input=text)
    body, charts = re.subn(r'<pre class="mermaid"><code>(.*?)</code></pre>', lambda m: f'<pre class="mermaid">{THEMED.sub("", m[1])}</pre>', body, flags=re.S)
    def drawn(m):
        svg = ROOT / "doc/wiki/img" / m[1]
        text = svg.read_text() if svg.is_file() else ""
        return text if re.search(r'class="(film|map)"', text) else m[0]
    body = re.sub(r'<img src="img/([\w-]+\.svg)"[^>]*>', drawn, body)
    return body + MERMAID if charts else body


def tex_blocks(body, satex, work):
    r"""Colors the page's TeX blocks and adds what SaTeX computes for each: the typeset text and errors. A fragment
    ending in `\bye` runs as plain TeX."""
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
        coded = lambda t: re.sub(r"`([^`]+)`", r"<code>\1</code>", html.escape(t))
        said += [f'<span class="f-error">line {n}: {coded(t)}</span>' for n, t in errors]
        return f'<figure class="snip">{pre}<figcaption><b>SaTeX</b> {" · ".join(said)}</figcaption></figure>' if said else pre
    return re.sub(r'<pre class="(?:tex|latex)"><code>(.*?)</code></pre>', block, body, flags=re.S)


def films_beside(body):
    """A listing and the film right after it in one row, where both fit (style.css)."""
    listing = r'<(pre|figure) class="(?:tex|snip)">(?:(?!</\2>).)*</\2>'
    return re.sub(rf'({listing})\s*<p>(?:<!--(?:(?!-->).)*-->\s*)?(<svg class="film".*?</svg>)\s*</p>', r'<div class="with-film">\1\3</div>', body, flags=re.S)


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
            sections[-1][3] = f"{sections[-1][3]} {plain(head) if level != '1' else ''} {plain(text)}".strip()
        else:
            sections.append([f"{dst}#{at[1]}", title, plain(head), plain(text)])
    return [s for s in sections if s[2] or s[3]]


# A published page must not name a folder under someone's home. `web_user` and `runner` are the machines' own.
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


def check_chrome(out, database, roots={}):
    """Checks that every page has the same header, footer and search entry, except `texlive/` and
    `play/texfiles/`. `roots`: where the links of a page start that is served at any depth."""
    bad, seen = [], {}
    for f in sorted(out.rglob("*.html")):
        name = f.relative_to(out).as_posix()
        if name == "texlive/index.html" or name.startswith("play/texfiles/"):
            continue
        text, root = f.read_text(), roots.get(name, "../" * name.count("/"))
        if database and not re.search(rf'<link\b[^>]*rel="?search"?[^>]*href="?{re.escape(root)}opensearch\.xml', text):
            bad.append(f"{name} does not name opensearch.xml")
        for part, mark in (("header", 'class="?top'), ("footer", "")):
            found = [m for m in re.findall(rf"<{part}\b.*?</{part}>", text, re.S) if re.search(mark, m) and (mark or "MIT license" in m)]
            if len(found) != 1:
                bad.append(f"{name} has {len(found)} of the site's {part}s")
                continue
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
        if "." not in path and "/" not in path and path.lower() in wiki_names:
            return f'{attr}="{root}{wiki_names[path.lower()]}{anchor}"'
        if (ROOT / resolved).is_file() and not resolved.endswith(".md"):
            (out / resolved).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(ROOT / resolved, out / resolved)
            return f'{attr}="{root}{resolved}{anchor}"'
        kind = "tree" if (ROOT / resolved).is_dir() else "blob"
        if resolved.startswith(".."):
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
    """The README's block between its first two rules (who makes SaTeX and how). The text above repeats the landing
    page."""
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
    """The logo from doc/logo/logo.tex as SVG. Pages 3: wordmark, 4 and 5: tagline lines, 6: plain name."""
    shutil.copy2(ROOT / "doc/logo/logo.tex", work / "logo.tex")
    run("pdflatex", "-interaction=nonstopmode", "-halt-on-error", "logo.tex", cwd=work)
    svgs = {}
    for page, name in (("3", "mark"), ("4", "line1"), ("5", "line2"), ("6", "name")):
        run("pdftocairo", "-svg", "-f", page, "-l", page, "logo.pdf", f"logo-{name}.svg", cwd=work)
        text = (work / f"logo-{name}.svg").read_text()
        svgs[name] = re.sub(r'<path[^>]*fill="rgb\(9[5-9][.\d]*%, 9[5-9][.\d]*%, (?:9[5-9][.\d]*|100)%\)"[^>]*/>|<path[^>]*fill="rgb\(100%, 100%, 100%\)"[^>]*/>', "", text).encode()
    run("pdftocairo", "-png", "-f", "6", "-l", "6", "-singlefile", "-transp", "-scale-to", "64", "logo.pdf", "favicon", cwd=work)
    style = "<style>*{fill:#14213d}@media (prefers-color-scheme:dark){*{fill:#f2f4f8}}</style>"
    svgs["favicon"] = re.sub(rb"(<svg[^>]*>)", lambda m: m.group(1) + style.encode(), svgs["name"], count=1)
    svgs["favpng"] = (work / "favicon.png").read_bytes()
    return svgs


EXAMPLES = SITE / "examples"


def roots(samples):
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
    twice = sorted({d.name for d in out if [e.name for e in out].count(d.name) > 1})
    if twice:
        sys.exit(f"build.py: an example and a sample share a name: {', '.join(twice)}")
    return out


KERNELS = [("pdftex", "pdfTeX", ["--set", "engine=pdftex"]), ("xetex", "XeTeX", ["--set", "engine=xetex"]),
           ("plain", "plain TeX", ["--set", "engine=tex", "--set", "kernel=plain"]),
           ("luatex", "LuaTeX", ["--set", "engine=luatex"])]
FORMAT_FAMILY = {"pdftex": "pdftex", "xetex": "xetex", "plain": "tex-plain", "luatex": "luahbtex"}
ALIASES = [("context", "ConTeXt", "luatex")]
EXPERIMENTAL = {"luatex": ("experimental", "Experimental. LaTeX documents run on the LuaTeX engine model. Lua code (\\directlua, luacode) is not executed, only modelled, "
                           "and fontspec and other LuaTeX-only packages may report spurious findings."),
                "context": ("experimental", "Experimental. Runs on the LuaTeX bundle. satex does not interpret the ConTeXt kernel: it recognizes \\starttext documents "
                            "and models the LuaTeX primitives, so ConTeXt commands are unknown and findings may be spurious or missing.")}
UNAVAILABLE = []


SAMPLE = "thesis.tex"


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


# A cache recorded without the call arguments serves no run of the page's server, which keeps them for completion.
AS_SERVER = ["--set", "record_arguments=true"]


def kernel_caches(satex, work, project, kernel, flags):
    # Not the shared directory: it gathers every package any run met, which would then ship with the first download.
    shared, alone = work / f"cache-{kernel}", work / f"cache-{kernel}-sample"
    archive = work / f"satex-cache-{kernel}.bin"
    stamp = archive.with_suffix(".key")
    texts = [(project / n).read_text() for n in [SAMPLE, *projects()[SAMPLE]]]
    want = f"{KEY} used {digest(json.dumps([FORMAT_FAMILY[kernel], SAMPLE, *texts, *AS_SERVER]).encode())}"
    built = stamp.read_text() if stamp.is_file() else None
    if archive.is_file() and built == want:
        return archive
    # A fast pass may keep another kernel's old archive, never pdfTeX's: the first visit would spend minutes building that kernel in the browser.
    if FAST and archive.is_file() and kernel != "pdftex":
        SKIPPED.append("kernel caches")
        return archive
    shutil.rmtree(alone, ignore_errors=True)
    alone.mkdir(parents=True)
    shared.mkdir(parents=True, exist_ok=True)
    own = f"format-{FORMAT_FAMILY[kernel]}-"
    before = time.time() - 60
    for f in shared.glob(own + "*"):
        os.utime(shutil.copy2(f, alone / f.name), (before, before))
    kenv = dict(os.environ, SATEX_CACHE=str(alone))
    proc([str(satex), *flags, *AS_SERVER, "lint", "-f", SAMPLE], cwd=project, env=kenv, capture_output=True, check=False)
    # A run touches the format it reads. Neither another kernel's (XeTeX's, ~25 MB) nor one of other files is part of the first download
    used = [f for f in alone.glob(own + "*.postcard") if f.stat().st_mtime > before + 30]
    if not used:
        sys.exit(f"playground: the example loads no {kernel} kernel")
    for f in alone.glob("format-*"):
        if f not in used:
            f.unlink()
    run(str(satex), "cache", "export", str(archive), env=kenv)
    stamp.write_text(want)
    for f in alone.glob("format-*"):
        if not (shared / f.name).exists():
            shutil.copy2(f, shared / f.name)
    return archive


def cache_files(data):
    """The files of a `satex cache export` archive, keyed by their path in the browser's cache directory. An archive of
    another build gives none. Format: `Archive` in crates/cli/src/cli/cache/archive.rs, postcard."""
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


@functools.cache
def metrics_in(dist):
    return {p.stem: p for p in dist.glob("fonts/tfm/**/*.tfm")}


@functools.cache
def fonts_named(dist, path):
    """The metrics of every size a font table in `path` names (amsmath's `<8>cmex8`): one document reads a few of them."""
    if path.suffix not in (".sty", ".cls", ".fd", ".def", ".ltx"):
        return set()
    tables = re.findall(r"\\DeclareFontShape(.*?)(?:\n\s*\n|\Z)", path.read_text("latin-1"), re.S)
    metrics = metrics_in(dist)
    return {metrics[n] for t in tables for n in re.findall(r"[A-Za-z][\w-]*", t) if n in metrics}


def language_sets(satex, work, held):
    """`{set: {bundle path: bytes}}` of what babel loads by a language's name, beyond `held` (the kernels' files and
    babel's bundle): one set per language package of TeX Live's package list, with what loading its `.ldf` files
    reads, one per locale folder of babel, and `more`, babel's other files, which each of them may read."""
    dist = Path(run("kpsewhich", "-var-value", "TEXMFDIST").strip()).resolve()
    db = read(satex, dist.parent / "tlpkg/texlive.tlpdb")
    bundled = lambda p: f"/texmf.bundle/{p.relative_to(dist).as_posix()}"
    runs = lambda name: [p for f in db[name]["run"] if f.startswith(f"{dist.name}/tex/") and (p := dist / f.partition("/")[2]).is_file()]
    sets = {name.removeprefix("babel-"): set(runs(name)) for name in db if name.startswith("babel-")}
    for path in runs("babel"):
        folder = path.parent.name if path.parent.parent.name == "locale" else "more"
        # `locale/invalid` maps a name to the locale of another tag
        if folder == "invalid" and (tag := re.search(r"\\BabelBeforeIni\{([a-z]+)", path.read_text("latin-1"))):
            folder = tag[1] if (path.parents[1] / tag[1]).is_dir() else folder
        sets.setdefault(folder if folder == "more" else f"locale-{folder}", set()).add(path)
    probes = work / "language-probes"
    shutil.rmtree(probes, ignore_errors=True)
    probes.mkdir(parents=True)
    env = dict(os.environ, SATEX_CACHE=str(work / "cache-install"))
    def loads(job):
        _, option, encodings = job
        doc = probes / f"language-{option}{'-'.join(['', *encodings])}.tex"
        fontenc = f"\\usepackage[{','.join([*encodings, 'T1'])}]{{fontenc}}\n" if encodings else ""
        doc.write_text(f"\\documentclass{{article}}\n{fontenc}\\usepackage[{option}]{{babel}}\n\\begin{{document}}\n\\today\n\\end{{document}}\n")
        found = {(probes / p).resolve() for p in files_read(satex, KERNELS[0][2], doc, probes, env)}
        found |= set(kpsewhich(files_read(satex, KERNELS[0][2], doc, probes, env, absent=True), probes).values())
        found = {p for p in found if p.is_relative_to(dist) and p.is_file()}
        return found | {m for p in found for m in fonts_named(dist, p)}
    # a language of another script is written with its own font encoding (`[T2A]{fontenc}`): the ones its `.ldf`
    # names and TeX Live has a definition of are loaded beside it
    encodings = lambda p: sorted(w for w in set(re.findall(r"\b[A-Z]+[0-9A-Z]*\b", re.sub(r"(?<!\\)%.*", "", p.read_text("latin-1"))))
                                 if f"{w.lower()}enc.def" in defined and w != "T1")
    defined = {p.name for p in dist.glob("tex/**/*enc.def")}
    ldfs = {p.stem: (name, p) for name, paths in sets.items() for p in sorted(paths) if p.suffix == ".ldf" and not name.startswith("locale-") and name != "more"}
    # each with the default encoding and with its own ones beside it: either reads files the other does not
    options = [(name, stem, e) for stem, (name, p) in ldfs.items() for e in ([[]] + [encodings(p)] * bool(encodings(p)))]
    # what a document reads without any language, the format's files among them, is not a language's
    own = set().union(loads(("", "", [])), *sets.values())
    for (name, _, _), found in zip(options, parallel("[4/4] babel's languages", options, loads)):
        sets[name] |= found - own
    save_listings()
    # a locale may name the `.ldf` that defines its language (`russian` is `russianb.ldf`): its set needs that one's
    named = lambda p: re.findall(r"\\BabelDefinitionFile\{\w*\}\{([\w-]+)\}", p.read_text("latin-1"))
    needs = {name: {ldfs[n][0] for p in paths if p.suffix == ".tex" for n in named(p) if n in ldfs} for name, paths in sets.items() if name.startswith("locale-")}
    files = {name: found for name, paths in sorted(sets.items())
             if (found := {bundled(p): p.read_bytes() for p in sorted(paths) if bundled(p) not in held})}
    return {name: (found, sorted(n for n in {*needs.get(name, ()), "more"} if n in files and n != name)) for name, found in files.items()}


def shared_listings(work, ready):
    """Takes over what other jobs listed (`--share`), each once its file of `ready` exists. What one did not list is
    listed here, so a job that failed only costs time."""
    for i, flag in enumerate(map(Path, ready.split()), 1):
        while not flag.exists():
            time.sleep(1)
        part = work / f"listings-{i}" / "listings.json"
        if flag.read_text() == "ok" and part.is_file():
            LISTINGS.update({k: v for k, v in json.loads(part.read_text()).items() if k not in LISTINGS or LISTINGS[k]["inputs"] != v["inputs"]})
        else:
            print(f"playground: warning: no listings of share {i}, listing its files here", file=sys.stderr)


def not_found(site):
    """GitHub Pages' page for a wrong address, served at any depth: its links start at the site's path."""
    root = urllib.parse.urlsplit(site).path.rstrip("/") + "/"
    body = f'<h1>Page not found</h1>\n<p>No page has this address. Go to the <a href="{root}index.html">start page</a> or the <a href="{root}play/index.html">playground</a>.</p>'
    return ("404.html", "Page not found", body, False, "doc", root)


def bundle(satex, work, listings_only=False, share=None):
    """Builds the download bundles. A kernel's holds the TeX files and cache entries of the default sample, a package's
    or class's what loading it adds on top of the bundles it `needs`."""
    docs = sources()
    dist = Path(run("kpsewhich", "-var-value", "TEXMFDIST").strip()).resolve()
    tree, project, probes = work / "texmf.bundle", work / "work", work / "probes"
    for d in (tree, project, probes):
        shutil.rmtree(d, ignore_errors=True)
    probes.mkdir(parents=True)
    env = dict(os.environ, SATEX_CACHE=str(work / "cache-install"))
    bundled = lambda p: f"/texmf.bundle/{p.relative_to(dist).as_posix()}"

    def listed(job):
        flags, doc, cwd = job
        read = {(cwd / e).resolve() for e in files_read(satex, flags, doc, cwd, env) if (cwd / e).resolve().is_relative_to(dist)}
        read |= {p for p in kpsewhich(files_read(satex, flags, doc, cwd, env, absent=True), work).values() if p.is_relative_to(dist)}
        by_name = (".sty", ".cls", ".tex", ".ltx", ".mkii", ".pat", ".pdf", ".png", ".jpg")
        option = lambda p: (p.relative_to(dist).parts[0] == "tex" and p.suffix not in by_name) or p.suffix in (".tfm", ".vf")
        images = {q for p in read if p.suffix == ".sty" for q in p.parent.iterdir() if q.suffix in (".pdf", ".png", ".jpg")}
        return read | images | {m for p in read for m in fonts_named(dist, p)} | {q for p in read if option(p) for q in p.parent.glob(f"*{p.suffix}")}

    absent = {}
    reads = {}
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

    shared_listings(work, os.environ.get("SATEX_LISTINGS_READY", ""))
    # every share lists the examples: their packages are the second round
    mine = lambda jobs: jobs[share[0] - 1::share[1]] if share else jobs
    listed_names = installed(package_names())
    take([(kernel, flags, doc) for kernel, _, flags in KERNELS for doc in docs if runs_on(kernel, doc)] + mine(probe(listed_names)), "[4/4] files read by examples and packages")
    more = installed(list(dict.fromkeys(sorted(f"{p.stem}.cls" if p.suffix == ".cls" else p.stem
                                               for (_, it), paths in list(reads.items()) if it in {d.name for d in docs}
                                               for p in paths if p.suffix in (".sty", ".cls")))))
    more = [n for n in more if n not in listed_names]
    take(mine(probe(more)), "[4/4] files read by their packages")
    if listings_only:
        return
    libraries = {q for p in dist.glob("tex/*/pgf") for q in p.rglob("*") if re.fullmatch(r"(?:tikz|pgf)library.*\.code\.tex", q.name)}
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
    for path in set().union(*reads.values()) | ({unicode.resolve()} if unicode.is_file() else set()):
        target = tree / path.relative_to(dist)
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(path, target)
    if (dist.parent / "release-texlive.txt").is_file():
        shutil.copy2(dist.parent / "release-texlive.txt", tree / "release-texlive.txt")
    # Files no listing finds (an engine or Lua reads them): bundle-extra.txt names them by tree and glob.
    extra = {}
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
    looked = parallel("[4/4] examples over the bundle", [d for d in docs if d.suffix == ".tex"],
                      lambda d: files_read(satex, KERNELS[0][2], project / d.name, project, env, config=config.encode(), absent=True))
    # A gap is a warning, never a failed build: the playground then says the file is missing.
    lacking = sorted({f"{d.name}: {n}" for d, names in zip([d for d in docs if d.suffix == ".tex"], looked) for n in kpsewhich(names, work)})
    if lacking:
        print(f"playground: warning: examples look for TeX Live files the bundle lacks: {', '.join(lacking)}", file=sys.stderr)

    # A package's cache entry holds the state of everything loaded before it, so the entries are taken from the examples' runs, not only from a probe.
    def fresh(kernel, flags):
        """One cache archive per package or class held by the entries running every example made,
        from a copy of the kernel's caches (`satex cache export --only`)."""
        return memo(work, f"fresh-{kernel}", [kernel, flags, tree_digest(project), most_used(), AS_SERVER], lambda: fresh_run(kernel, flags),
                    key=KEY, later={}, reuse=False)

    def fresh_run(kernel, flags):
        cache = work / f"cache-docs-{kernel}"
        shutil.rmtree(cache, ignore_errors=True)
        cache.mkdir(parents=True)
        penv = dict(os.environ, SATEX_CACHE=str(cache))
        # Import what ships, not the shared directory: a package keeps only its last few variants, and other runs would push an example's out.
        run(str(satex), "cache", "import", str(work / f"satex-cache-{kernel}.bin"), env=penv)
        first = [probe_doc(probes, n) for n in installed(most_used()) if kernel != "plain" and not n.endswith(".cls")]
        def lint(cwd, doc):
            command = [str(satex), *flags, *AS_SERVER, "lint", "-f", doc.name]
            proc(command, cwd=cwd, env=penv, capture_output=True, check=False)
        examples = [d for d in docs if runs_on(kernel, d)]
        with concurrent.futures.ThreadPoolExecutor(JOBS) as inner:
            list(inner.map(lint, [project] * len(examples) + [probes] * len(first), examples + first))
        # Parallel writers of one package's cache lose each other's variants, so each example runs once more, alone.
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

    both = parallel("[4/4] kernel and package caches", KERNELS, lambda k: (kernel_caches(satex, work, project, k[0], k[2]), fresh(k[0], k[2])))
    archives = [a for a, _ in both]
    ran = {k: r for (k, _, _), (_, r) in zip(KERNELS, both)}
    tables, have, names = [], set(), {d.name for d in docs}
    for (kernel, _, _), archive in zip(KERNELS, archives):
        packaged = set().union(*(paths for (k, n), paths in reads.items() if k == kernel and n not in names))
        shown = set(reads[(kernel, SAMPLE)]).union(*(reads.get((kernel, d.name), set()) for d in docs)) - (packaged - set(reads[(kernel, SAMPLE)]))
        files = {bundled(p): p.read_bytes() for p in sorted(shown) if bundled(p) not in have}
        have = have or set(files)
        tables.append({**files, f"/kernels/{kernel}/satex-cache.bin": archive.read_bytes()})
    kernels = [k for k, _, _ in KERNELS]

    parts = {}
    for (kernel, name) in reads:
        if name in {d.name for d in docs}:
            continue
        k = kernels.index(kernel)
        held = set(tables[0]) | set(tables[k])
        seen = {p.name for p in reads[(kernel, name)]}
        parts[(kernel, name)] = [
            {bundled(p): p for p in reads[(kernel, name)] if bundled(p) not in held},
            ran[kernel].get(name),
            {x for x in every if x != name and (kernel, x) in reads and file_of(x) in seen and (name.endswith(".cls") or not x.endswith(".cls"))}]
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
    for rel, path in extra.items():
        tables[0][f"/texmf.bundle/{rel}"] = path.read_bytes()
    held = sorted({p for files in [*tables, *(f for _, _, f, _ in packages)] for p in files if p.startswith("/texmf.bundle/")})
    listing = {}
    for p in held:
        d, _, f = p.removeprefix("/texmf.bundle/").rpartition("/")
        listing.setdefault(d, []).append(f)
    tables[0]["/texmf.bundle/ls-R"] = "".join(f"./{d}:\n" + "".join(f"{f}\n" for f in fs) + "\n" for d, fs in sorted(listing.items())).encode()
    dist = Path(run("kpsewhich", "-var-value", "TEXMFDIST").strip()).resolve()
    tables[0]["/texmf.bundle/tlpkg/texlive.tlpdb"] = catalogue(satex, dist, {p.removeprefix("/texmf.bundle/") for p in held if p.endswith((".sty", ".cls"))}, tlpdb_folder(work))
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


PREVIEWS = {}


def PREVIEW_NAMES():
    """The names (without their kind) that have a picture."""
    return {k.split(":", 1)[1] for k in PREVIEWS}


def exports(satex, work, dist, held):
    """Every name the installed packages define and the file to load for it (`satex query exports`), so that fixes and
    completion know packages outside the bundle."""
    return memo(work, "exports", [str(dist), "loads", held, *signed()], lambda: exports_run(satex, work, set(held)), key=BINARY, stale=True)


def signed():
    """The files whose commands the index says the arguments of: the standard classes and the first download."""
    return ["article.cls", "report.cls", "book.cls", *sorted(n if n.endswith(".cls") else f"{n}.sty" for n in most_used())]


def signatures(satex, work, names):
    r"""The argument letters of the commands in `names`, found by trial runs. Without them a page that has not run writes
    `\subsection` without braces."""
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
    # the index's own marks, see `Exports::of_names`
    marks = {"first": "", "fallback": "+", "also": "="}
    rows = [{**r, "name": marks[role] + r["name"]} for r in rows for role in r.get("role", "first").split(", ")]
    rows.sort(key=lambda r: (r["name"], r["file"]))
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
    return memo(work, "library", [inspect.getsource(library_run)], lambda: library_run(satex, work), key=BINARY, stale=True)


def library_run(satex, work):
    doc = work / "library" / "library.tex"
    doc.parent.mkdir(parents=True, exist_ok=True)
    doc.write_text("\\documentclass{article}\n\\usepackage{tikz}\n\\begin{document}\n\\end{document}\n")
    rows = json.loads(run(str(satex), "--format", "json", "query", "library", "-f", str(doc), cwd=doc.parent))
    # the search shows no examples: a third of the download
    rows = [{k: v for k, v in row.items() if k != "examples"} for row in rows]
    return json.dumps(rows, ensure_ascii=False, separators=(",", ":")).encode()


def previews_run(satex, work, libs):
    doc = work / "previews" / "previews.tex"
    doc.parent.mkdir(parents=True, exist_ok=True)
    doc.write_text("\\documentclass{article}\n\\usepackage{tikz}\n" + "".join(f"\\usetikzlibrary{{{l}}}\n" for l in libs)
                   + "\\begin{document}\n\\end{document}\n")
    env = dict(os.environ, SATEX_CACHE=str(work / "cache-previews"))
    rows = json.loads(run(str(satex), "--format", "json", "query", "previews", "-f", str(doc), cwd=doc.parent, env=env))
    drawn = {r["name"]: r["svg"] for r in rows if r["svg"]}
    if libs and not drawn:
        left_out(f"completion's and the canvas's pictures: TeX drew none of {len(rows)}")
    return json.dumps(drawn).encode()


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
    return answer(done, "the packages that define the names without a hover card", set(), lambda said: {r["package"] for r in said[0]["records"]})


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
        doc = tmp / f"{name or kernel}.tex"
        doc.write_text(text)
        env = dict(os.environ, SATEX_CACHE=str(work / "cache-cards"))
        done = proc([str(satex), *flags, "--format", "json", "query", "scope", "--all", *extra, "-f", doc.name], cwd=tmp, env=env, capture_output=True, text=True)
        return answer(done, f"hover cards, the names in scope of {doc.name}", [])

    def probe(text):
        doc = tmp / "shapes.tex"
        doc.write_text(text)
        done = proc([str(satex), *KERNELS[0][2], "--format", "json", "query", "diagnostics", "-f", doc.name], cwd=tmp,
                              env=dict(os.environ, SATEX_CACHE=str(work / "cache-cards")), capture_output=True, text=True)
        return answer(done, "hover cards, the shapes of the keyed names", [])

    def make():
        text = "\\documentclass{article}\n" + "".join(f"\\usepackage{{{n}}}\n" for n in wanted) + "\\begin{document}\n\\end{document}\n"
        records = {r["name"]: r for r in scope("pdftex", KERNELS[0][2], text)}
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
        doc = tmp / "pdftex.tex"
        doc.write_text(text)
        asked = sorted(n for n in names if n in records and records[n].get("tag") != "primitive")
        env = dict(os.environ, SATEX_CACHE=str(work / "cache-cards"))
        done = proc([str(satex), *KERNELS[0][2], "--format", "json", "query", "explain", *asked, "-f", doc.name], cwd=tmp, env=env,
                              capture_output=True, text=True) if asked else None
        seen = set()
        for r in answer(done, "hover cards, the commands' arguments", []) if done else []:
            if r.get("usage") and r["name"] in records and r["name"] not in seen and "⟨" not in records[r["name"]].get("usage", ""):
                records[r["name"]]["usage"] = r["usage"]
            seen.add(r["name"])
        kernels = [k for k in KERNELS if k[0] != "plain"]
        prims = parallel("hover cards: primitives per engine", kernels, lambda k: scope(k[0], k[2], "\\documentclass{article}\n\\begin{document}\n\\end{document}\n", ["--filter", "tag=primitive"], name=f"prims-{k[0]}"))
        engines = {label: {r["name"] for r in got} for (kernel, label, flags), got in zip(kernels, prims)}
        return records, engines, templates(scope, probe, names)
    return memo(work, "cards-scope-keyed4", [wanted, sorted(names)], make, key=VIEW, later=({}, {}, []))


KEYED = ["\\newcounter{KEY}", "\\newglossaryentry{KEY}{name={n},description={d}}", "\\newlabel{KEY}{{1}{1}}", "\\bibcite{KEY}{1}", "\\newif\\ifKEY"]


def templates(scope, probe, names):
    r"""Templates for the names each KEYED declaration defines, the key left open. Names made with `\csname` are checked
    by asserting they are defined."""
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
    """Mines the manual records of the packages `names` from the installation, one probe document per documentation
    directory not yet `covered`."""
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
        # a package without a manual answers with no records, a run that failed with no answer
        return answer(done, f"the manual of {name}", [], lambda said: said[0]["records"])
    # what an installation without manuals said holds no longer once it has them
    dist = Path(run("kpsewhich", "-var-value", "TEXMFDIST").strip())
    there = sorted(str(p.relative_to(dist)) for top in ("doc", "source") for p in (dist / top).glob("*/*"))
    return memo(work, "manuals", [picks, there], lambda: [r for rs in parallel("[4/4] package manuals", picks, mined) for r in rs], key=VIEW, stale=True)


def manuals(satex, work, tables, packages, offered, records):
    """The bundle has no documented sources, so mine the manuals now into a `.satex-docs` file per package's
    documentation directory. Returns the packages that have one."""
    dist = Path(run("kpsewhich", "-var-value", "TEXMFDIST").strip()).resolve()
    rest = sorted({name for _, name, _, _ in packages} - {n for n in offered if not n.endswith(".cls")})
    records = records + (mine(satex, work, rest, {Path(r["package_file"]).resolve().parent for r in records}) if rest else [])
    if offered and not records:
        left_out(f"every package manual: {len(offered)} packages asked, not one record")
    real = functools.cache(lambda path: Path(path).resolve())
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
    return {n.removesuffix(".cls") for n, d in folders(sorted({n for _, n, _, _ in packages} | set(offered))).items() if d in documented}


def catalogue(satex, dist, held, lists):
    """A package list for the bundle's tree: of the TeX Live whose tree is `dist` the packages with a file of `held`
    (paths in that tree), each with its description and those files. satex's completion reads it. What the tree's list
    lacks of the catalogue is from the newest one in the folder `lists`."""
    tlpdb, out = dist.parent / "tlpkg/texlive.tlpdb", []
    if not tlpdb.is_file():
        left_out(f"the playground's package descriptions: no {tlpdb}")
        return b""
    data, newest = tlpdb.read_bytes(), [*releases_in(lists).values()][-1:]
    if newest and not whole_list(data):
        data = with_catalogue(data, gzip.decompress(newest[0].read_bytes()))
    for name, p in parse(satex, data).items():
        files = [f for path in p["run"] if (f := path.removeprefix(f"{dist.name}/")) in held]
        if p["short"] and files:
            out.append("\n".join([f"name {name}", f"shortdesc {p['short']}", "runfiles", *(f" {f}" for f in files)]))
    if not out:
        left_out(f"the playground's package descriptions: none in {tlpdb}")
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
        if b <= a:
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
    for r in playground_paths(answer(done, f"the hover cards of {name}", []), dist):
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
    return memo(work_of(env), "findings", [name, source, tree_digest(project), inspect.getsource(findings_run)],
                lambda: findings_run(satex, project, env, name, source), key=BINARY, later=[])


def findings_run(satex, project, env, name, source):
    lsp, rows = (answer(proc([str(satex), "lint", "--format", form, "-f", name], cwd=project, env=env, capture_output=True, text=True),
                        f"the findings of {name}", []) for form in ("lsp", "json"))
    lines = source.splitlines()
    text = lambda p: lines[p["line"] - 1] if p["line"] - 1 < len(lines) else ""
    out = []
    for d in (d for f in lsp if urllib.parse.unquote(f["uri"]).endswith(f"/{name}") for d in f.get("diagnostics", [])):
        start, end = d["range"]["start"], d["range"]["end"]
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
        rows = answer(done, f"the typeset text of {name}", [])
        keep = ("line", "marked", "detail", "keys", "fonts", "align", "ligatures", "heading", "cut")
        own = lambda path: not Path(path).is_absolute() or Path(path).resolve().is_relative_to(project.resolve())
        return [{k: r[k] for k in keep if k in r} for r in rows if r.get("kind") == "paragraph" and own(str(r.get("path", "")))]
    return memo(work_of(env), "typeset", [name, source, tree_digest(project), inspect.getsource(typeset)], make, key=VIEW, later=[])


def examples(satex, work, project):
    """Analyzes each example at build time for its tab: underlined findings, typeset text and `satex query explain` for
    the hover cards."""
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
        project = work / "showcase-live"
        project.mkdir(exist_ok=True)
        (project / s["file"]).write_text(s["text"])
        return s["name"], rendered(project, s["file"], s["text"])
    spec = [s for s in json.loads((SITE / "showcase/shots.json").read_text())["shots"] if s.get("live")]
    windows = dict(parallel("[4/4] showcase windows", [(s["name"], s) for s in spec], lambda job: live(job[1]))) if spec else {}
    return f'<div class="tabs" role="tablist">{"".join(tabs)}{tab}</div>' + "\n".join([*panels, panel]), windows


# The browser's pdfTeX (BusyTeX) and pdf.js, pinned by digest. Licences go into play/tex-NOTICE.txt.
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
TEX_BASE = {
    "tex/latex/pdfmanagement-testphase/pdfmanagement-testphase.sty": (
        "https://texlive2026.texlyre.org/26/pdfmanagement-testphase.sty",
        "bee9d9958819f78e63bb46c46bb1932230f3825d86ff5d939c25dda21ecdef6e",
    ),
}
TEX_SOURCES = ["play/texfiles/{name}", "https://texlive2026.texlyre.org/{format}/{name}"]
TEX_TIMEOUT_MS = 8000
TEX_TAGGING = ["tex/latex/pdfmanagement-testphase", "tex/latex/tagpdf", "tex/latex/latex-lab", "tex/generic/colorprofiles"]
TEX_NOT_MIRRORED = re.compile(r"\.(bin|satex-docs|lua|otf|ttf|pdf|txt|md|json|html)$|/(README|LICENSE|CHANGES)[^/]*$")
TEX_MAP = "texmf-var/fonts/map/pdftex/updmap/pdftex.map"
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


def tex_mirror(out, tables, packages, languages, core, pdftex_map, compiles):
    """The package mirror `play/texfiles/`: what Compile needs for the offered packages and examples beyond the core.
    Returns the virtual fonts TeX Live lacks."""
    have, size = {Path(p).name for p, _ in core}, 0
    keep = out / "play/texfiles"
    keep.mkdir(parents=True, exist_ok=True)
    def write(name, data):
        nonlocal size
        if name not in have and "/" not in name:
            have.add(name)
            size += len(data)
            (keep / name).write_bytes(data)
    sets = [files for (kernel, _, _), files in zip(KERNELS, tables) if kernel == "pdftex"] + [files for kernel, _, files, _ in packages if kernel == "pdftex"] + languages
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
    for name, path in sorted({n: p for found, _ in compiles.values() for n, p in found.items()}.items()):
        write(name, Path(path).read_bytes())
    dist = Path(run("kpsewhich", "-var-value", "TEXMFDIST").strip())
    for folder in TEX_TAGGING:
        for path in sorted(p for p in (dist / folder).rglob("*") if p.is_file()):
            write(path.name, path.read_bytes())
    print(f"playground: site mirror of TeX files: {sum(1 for _ in keep.iterdir())} files, {size / 2**20:.0f} MiB", file=sys.stderr)
    return sorted(set(virtual) - found)


def seeds(satex, work, project, packages):
    """Bundles each example needs that no package it names would bring, fetched before the first run to avoid a
    second."""
    tree, kernel = work / "texmf.bundle", KERNELS[0]
    config = (SITE / "playground.yaml").read_text().replace("/texmf.bundle", str(tree)).encode()
    env = dict(os.environ, SATEX_CACHE=str(work / "cache-install"))
    holders, size = {}, {}
    for k, name, files, _ in packages:
        if k == kernel[0]:
            size[f"{k}/{name}"] = sum(map(len, files.values()))
            for path in files:
                holders.setdefault(path, []).append(f"{k}/{name}")
    out = {}
    for doc in [d for d in sources() if d.suffix == ".tex" and (project / d.name).is_file()]:
        read = files_read(satex, kernel[2], project / doc.name, project, env, config=config)
        each = [holders[key] for p in read if Path(p).is_relative_to(tree) and (key := f"/texmf.bundle/{Path(p).relative_to(tree).as_posix()}") in holders]
        ids = {h[0] for h in each if len(h) == 1}
        for h in each:
            if not ids.intersection(h):
                ids.add(min(h, key=size.get))
        if ids:
            out[doc.name] = sorted(ids)
    return out


KPSE_SEARCH = re.compile(r"^kdebug:returning from (?:generic )?search\(\[?([^\])]*)\]?\) =>(.*)$", re.M)


def is_context(doc):
    return bool(re.search(r"^%\s*!T[eE]X\s+program\s*=\s*context", doc.read_text(errors="replace"), re.M))


def context_runs(doc):
    """ConTeXt's MkII on pdfTeX, as tex-worker.ts runs it: its format, then the document."""
    tex = ["pdftex", "-kpathsea-debug=32", "-no-shell-escape", "-interaction=nonstopmode"]
    return [[*tex, "-ini", "-etex", "-jobname=cont-en", "cont-en.mkii"],
            [*tex, "-fmt=cont-en", f"-jobname={doc.stem}", f"\\setupoutput[pdftex]\\input {doc.name} "]]


def compile_reads(work, project):
    """What pdfLaTeX looks up building each offered document (kpathsea trace): the files it read and the names TeX Live
    lacks, so the browser does not ask a server for those."""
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
        if not absent and len(read) < 2:
            left_out(f"the files {doc.name}'s build reads, the browser's TeX asks a server for them: the trace of {latex[0]} names none")
        paths = {(build / r).resolve() for r in read if r}
        own = {p.name for p in build.iterdir()}
        shutil.rmtree(build, ignore_errors=True)
        found = {p.name: str(p) for p in sorted(paths) if p.is_file() and any(p.is_relative_to(t) for t in trees) and (p.suffix not in (".fmt", ".map", ".cnf") or is_context(doc) and p.suffix == ".map" and p.name != "pdftex.map") and p.name != "ls-R"}
        # The document's own files and what its runs write are not TeX Live's.
        return missing, found, sorted(n for n in absent - set(found) if n not in own and Path(n).stem.split(".")[0] != doc.stem and "/" not in n and n != "aliases")
    docs = [d for d in sources() if d.suffix == ".tex"]
    done = parallel("[4/4] files each example's build reads", docs, one)
    for d, (missing, _, _) in zip(docs, done):
        if missing:
            print(f"::warning::playground: {d.name}'s build looks for files TeX Live lacks, the browser's TeX asks the package server: {', '.join(missing)}", file=sys.stderr)
    return {d.name: (found, absent) for d, (_, found, absent) in zip(docs, done)}


LM_FACES = {"regular": ("normal", "normal"), "bold": ("bold", "normal"), "italic": ("normal", "italic"), "bolditalic": ("bold", "italic")}


def lm_faces(out):
    """LM Roman 10's and LM Sans 10's text faces as the site serves them, each with its CSS weight and style (GUST Font License)."""
    dist = Path(run("kpsewhich", "-var-value", "TEXMFDIST").strip()).resolve()
    faces = [(dist / "fonts/opentype/public/lm" / f"lm{fam}10-{n if fam == 'roman' else n.replace('italic', 'oblique')}.otf", fam, w, st) for fam in ("roman", "sans") for n, (w, st) in LM_FACES.items()]
    if lost := [f.name for f, *_ in faces if not f.exists()]:
        left_out(f"the playground's text fonts: no {', '.join(lost)}")
    return [{"url": emit(out, f"play/fonts/{f.name}", f.read_bytes()), "sans": fam == "sans", "weight": w, "style": st} for f, fam, w, st in faces if f.exists()]


def first_answer(satex, out, work, project):
    """The start document's build by this machine's TeX, shown until TeX runs in the browser (tex.ts `shipped`)."""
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
        return wrote if done.returncode == 0 and f"{Path(SAMPLE).stem}.pdf" in wrote else None
    wrote = memo(work, "first-answer", [files, installation_stamp(), inspect.getsource(first_answer)], built)
    if not wrote:
        left_out(f"the playground's first PDF: {SAMPLE} does not build here")
        return None
    return {"main": SAMPLE, "files": files, "job": Path(SAMPLE).stem, "command": f"satex compile {SAMPLE}",
            "outputs": [[n, len(d)] for n, d in wrote.items()], "at": emit(out, "play/first.bin.gz", gz(b"".join(wrote.values())))}


def visits(out, work, manifest):
    """Runs each example in the page's engine once and stores the result as a bundle, so a visitor's first run is as
    fast as a second one. Valid only for the unchanged text, settings and build."""
    listing = work / "visit-manifest.json"
    listing.write_text(json.dumps({k: manifest[k] for k in ("js", "wasm", "wasmSize", "kernels", "packages", "seeds", "projects", "texts")}))
    first = manifest["kernels"][0]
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


def browser_tex(satex, out, work, tables, packages, languages, project):
    """The manifest's `tex`, or None when a download fails: Compile on a static host then says it has none."""
    obtain = lambda name: pinned(work / "browser-tex", name, *TEX_FILES[name])
    try:
        engine, wasm, tar, map_, licence, pdfjs = map(obtain, TEX_FILES)
        base = {path: pinned(work / "browser-tex", Path(path).name, *at) for path, at in TEX_BASE.items()}
    except (OSError, ValueError, subprocess.CalledProcessError) as e:
        left_out(f"the browser's TeX, Compile on this site says so: {e}")
        return None
    # Without the installation's font map lines pdfTeX looks for a bitmap font of that name at a package server.
    have = {l.split(" ", 1)[0] for l in map_.decode("latin-1").splitlines()}
    local = Path(run("kpsewhich", "pdftex.map").strip()).read_text("latin-1").splitlines()
    map_ += "".join(f"{l}\n" for l in local if l and l[0] not in "%#" and l.split(" ", 1)[0] not in have).encode("latin-1")
    files, blob = tex_core(tar, {**base, TEX_MAP: map_})
    packed = gz(blob)
    texts = [(d.name, d.read_bytes()) for d in sources()] + [(c, (d.parent / c).read_bytes()) for d in sources() for c in projects()[d.name]]
    compiles = memo(work, "compile-reads", [texts, installation_stamp(), inspect.getsource(compile_reads)], lambda: compile_reads(work, project))
    novf = tex_mirror(out, tables, packages, [found for found, _ in languages.values()], files, map_, compiles)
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
            "reads": {doc: sorted(set(found) - {Path(p).name for p, _ in files}) for doc, (found, _) in compiles.items()},
            "shipped": first_answer(satex, out, work, project),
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


def tlpdb_folder(work):
    return Path(os.environ.get("SATEX_TLPDB") or work / "tlpdb")


def texlive_lists(work, repo):
    """The folder of one tlpdb per release the TeX Live page is made from: `SATEX_TLPDB`, else WORK/tlpdb,
    filled by [`fetch_lists`]."""
    lists = tlpdb_folder(work)
    if os.environ.get("SATEX_TLPDB"):
        return lists
    lists.mkdir(exist_ok=True)
    for year in [] if FAST else fetch_lists(lists, repo, SITE / "texdb"):
        left_out(f"TeX Live {year} on the TeX Live page: no package list")
    return lists


def bulk_list(work, name, url, unpack, valid):
    """One published list of packages, `(path, date)`: fetched when a build runs, else the last one. None without either."""
    path = work / name
    if not FAST:
        try:
            data = unpack(web.read(url)[0])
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
    site = os.environ.get("SITE_URL", "https://eagleoutice.github.io/satex-analyzer").rstrip("/")
    search = fill((SITE / "opensearch.xml").read_text(), {"site": site, "icon": values["favicon"]})
    (out / "opensearch.xml").write_text(search)
    values = values | {
        "first": str(FIRST_RELEASE),
        "data": data,
        "texlivejs": emit(out, "texlive.js", script("texlive.js")),
        "relationsjs": emit(out, "texlive-relations.js", script("texlive-relations.js")),
        "queryjs": emit(out, "texlive-query.js", script("texlive-query.js")),
        "modeljs": emit(out, "texlive-model.js", script("texlive-model.js")),
        "optionsjs": emit(out, "texlive-options.js", script("texlive-options.js")),
    }
    (out / "db/index.html").write_text(minify_html(fill((SITE / "texlive.html").read_text(), values)))
    now = {"data": data, "scripts": [values["relationsjs"], values["queryjs"], values["modeljs"], values["optionsjs"], values["texlivejs"]]}
    (out / "db/now.json").write_text(json.dumps(now))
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
        left_out("what satex found in each package: no facts, scripts/texdb.py collect makes them")
    if not topics:
        left_out("CTAN's words for its topics: no list")
    tagged = tagging.statuses(satex, work)
    if not tagged:
        left_out("the LaTeX Project's list of tagged PDF: this TeX has none")
    files = tlpdb_site.write(
        satex, lists, packed, kernels, json.loads(ctan[0].read_bytes()) if ctan else None, ctan[1] if ctan else "", known,
        manifests(miktex[0].read_text(errors="replace")) if miktex else None, miktex[1] if miktex else "",
        json.loads(topics[0].read_bytes()) if topics else None, tagged=tagged)
    data = f"data/{shards.written(files, out / 'db/data')}"
    sizes = {n: len(gzip.compress(files[n], 9, mtime=0)) for n in ("index.json", "text.json")}
    print(f"texlive: {len(releases_in(lists))} releases, first download {sizes['index.json'] // 1024} KiB gz, "
          f"descriptions {sizes['text.json'] // 1024} KiB gz, {sum(map(len, files.values())) // 1024} KiB in all", file=sys.stderr)
    return data


def tlver_data(satex, work, tables, packages):
    """The TeX Live version database for `texlive-compat`, cut to the files this playground has, as `(bytes, releases)`,
    or None."""
    held = {p.rsplit("/", 1)[-1] for files in [*tables, *(f for _, _, f, _ in packages)] for p in files if p.startswith("/texmf.bundle/")}
    names, out = work / "tlver-files.txt", work / "tlver.tlv"
    names.write_text("".join(f"{n}\n" for n in sorted(held)))
    env, problem = tlver_cache(satex, work)
    if problem:
        left_out(f"the playground's TeX Live compatibility check, no version database: {problem}")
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
    side = concurrent.futures.ThreadPoolExecutor(1)
    mining = side.submit(mine, satex, work, offered)
    sources_ = [(d.name, d.read_bytes()) for d in sources()] + [(c, (d.parent / c).read_bytes()) for d in sources() for c in projects()[d.name]]
    tables, packages, samples, project = memo(
        work, "bundle", [STAMP, offered, sources_, tree_digest(ROOT / "samples"), (SITE / "playground.yaml").read_text(),
                         (SITE / "bundle-extra.txt").read_text(), inspect.getsource(bundle)],
        lambda: bundle(satex, work), key=VIEW, stale=True)
    # A `--fast` build may hold a kernel cache of another key, which does not load. Replace each with this key's archive.
    for (kernel, _, flags), files in zip(KERNELS, tables):
        files[f"/kernels/{kernel}/satex-cache.bin"] = kernel_caches(satex, work, project, kernel, flags).read_bytes()
    tables, packages = [in_place(files) for files in tables], [(k, n, in_place(files), needs) for k, n, files, needs in packages]
    caches = [{p: files.pop(p) for p in [*files] if p.startswith("/cache/package-")} for files in tables]
    held = {p for _, _, files, _ in packages for p in files}
    caches = [{p: d for p, d in cached.items() if p not in held} for cached in caches]
    PREVIEWS.update(json.loads(tables[0].get("/cache/previews.json") or b"{}"))
    documented = manuals(satex, work, tables, packages, offered, mining.result())
    side.shutdown()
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
        oldest = "".join(f"  {k}: {{texlive: {{min: {years[0]}}}}}\n" for k in ("package", "class"))
        tables[0]["/work/satex.yaml"] += f"profiles:\n{oldest}".encode()
        packed = gz(data)
        compat = {"years": years, "bundle": emit(out, "play/tlver.tlv.gz", packed), "label": "TeX Live releases", "size": len(packed),
                  "id": "compat", "files": [["/cache/tlver/db.tlv", len(data)]]}
    # The `.satex-docs` files and the drawn previews move to the later archives. What each package defines stays in the first download, as completion needs it before the first run.
    for files, later in zip(tables, caches):
        later.update({p: files.pop(p) for p in [*files] if p.endswith(".satex-docs") or p == "/cache/previews.json"})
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
    # languages come on demand (escape.ts `satexLanguageFiles`): a list of their own, so the first download stays as it is
    held = {p for files in [*tables, *(f for k, n, f, _ in packages if (k, n) == ("pdftex", "babel"))] for p in files}
    languages = memo(work, "languages", [STAMP, sorted(held), inspect.getsource(language_sets), inspect.getsource(fonts_named)],
                     lambda: language_sets(satex, work, held), key=VIEW, stale=True)
    spoken = []
    for name, (files, needs) in languages.items():
        packed = gz(b"".join(files.values()))
        spoken.append({"id": f"lang/{name}", "label": "babel's shared files" if name == "more" else f"the language {name.removeprefix('locale-')}",
                       "needs": [f"lang/{n}" for n in needs], "unlisted": True, "size": len(packed),
                       "bundle": emit_local(out, f"play/lang/{name}.bin.gz", packed), "files": [[path, len(data)] for path, data in files.items()]})
    sizes = [e["size"] for e in spoken]
    print(f"playground: {len(sizes)} language sets, {sum(sizes) / 2**20:.1f} MiB gz in all, {max(sizes, default=0) // 1024} KiB the largest", file=sys.stderr)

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
            # a query without a `file` column refuses the filter
            return done.returncode == 0 and answer(done, f"whether `{query}` names its file", False, lambda said: len(said) > 0)
        rules = {r["code"]: {**r, **json.loads(run(str(satex), "lint", "--explain", r["code"], "--format", "json"))}
                 for r in json.loads(run(str(satex), "lint", "--rules", "--format", "json"))}
        plugged = {ex: json.loads(run(str(satex), "query", "type-plugins", "--format", "json", "-f", ex, cwd=project, env=env)) for ex in roots(EXAMPLES)}
        return queries, [q for q in queries if per_file(q)], rules, json.loads(run(str(satex), "completions", "json")), about, plugged
    queries, filtered, rules, completion, query_about, plugged = memo(work, "facts", [tree_digest(project), inspect.getsource(facts)], facts, key=BINARY, stale=True)
    dist = Path(run("kpsewhich", "-var-value", "TEXMFDIST").strip()).resolve()
    # the list's digest: another edition of it is read anew, not taken from the memo
    listed = comprehensive_reads(dist) and digest((dist / SYMBOL_LIST).read_bytes())
    if not listed:
        left_out("most of the drawing pad's symbols, LaTeX's own names among them: the Comprehensive LaTeX Symbol List needs its documentation, pdftohtml and pdftoppm")
    table, files = memo(work, "symbols", [listed, ICON_PACKAGES, inspect.getsource(icons), inspect.getsource(emoji), inspect.getsource(symbols), inspect.getsource(comprehensive), inspect.getsource(symbol_tables), inspect.getsource(table_captions), inspect.getsource(page_chapters), inspect.getsource(unread_tables), inspect.getsource(between_words), inspect.getsource(categories), GLYPH],
                        lambda: symbols(satex, project, dict(os.environ, SATEX_CACHE=str(work / f"cache-{KERNELS[0][0]}"))), key=VIEW, stale=True)
    table["weight"] = {**established(work, sorted({row[5] for row in table["rows"]})), "kernel": 1, "unicode-math": 1}
    (out / "rules.json").write_text(json.dumps(rules))
    tiles = plugin_tiles(plugged)
    (out / "type-plugins.json").write_text(json.dumps(tiles))
    manifest = {
        "js": emit_local(out, "play/satex.js", (wasm / "satex.js").read_bytes()),
        "wasm": emit_local(out, "play/satex.wasm", wasm_bytes), "wasmSize": len(wasm_bytes),
        "kernels": kernels, "packages": extra, "seeds": seeds(satex, work, project, packages), "unavailable": UNAVAILABLE, "queries": queries, "queryAbout": query_about, "filtered": filtered, "rules": rules,
        "programs": {program: e["kernel"] for e in json.loads((ROOT / "doc/site/engines.json").read_text()) for program in e["programs"]},
        "compat": compat, "firstRelease": FIRST_RELEASE, "languages": emit_local(out, "play/lang/index.json", json.dumps(spoken).encode()),
        "tex": browser_tex(satex, out, work, tables, packages, languages, project), "tips": [t[0] for t in json.loads((SITE / "tips.json").read_text())],
        "completion": completion, "samples": [s for s in samples if s not in carried()], "sample": SAMPLE, "texts": sample_texts(project, samples), "root": "../",
        "commands": {name: command for name, command in commands().items() if command != "lint"}, "projects": {n: p for n, p in projects().items() if n not in carried()}, "plugins": plugins(), "typePlugins": tiles,
        "symbols": emit(out, "play/symbols.json", json.dumps({**table, "glyphs": emit(out, "play/glyphs.bin.gz", gz(table["glyphs"])),
                                                                "fonts": [emit(out, f"play/fonts/{f.name}", f.read_bytes()) for f in files]}).encode()),
        "xmas": emit(out, "play/penguin.svg", (SITE / "season/penguin-problems.svg").read_bytes()),
        "schema": emit(out, "play/satex.schema.json", (ROOT / "satex.schema.json").read_bytes()),
        "lm": lm_faces(out),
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


ICON_PACKAGES = ["fontawesome", "fontawesome5", "fontawesome6", "fontawesome7", "academicons"]


def icons(dist, package):
    r"""[command, codepoint, font file, icon name] of each icon `package` defines, read from its files."""
    sty = subprocess.run(["kpsewhich", f"{package}.sty"], capture_output=True, text=True).stdout.strip()
    if not sty:
        left_out(f"the drawing pad's icons of {package}: no {package}.sty")
        return []
    texts = "\n".join(p.read_text(errors="replace") for p in Path(sty).parent.iterdir() if p.suffix in (".sty", ".def", ".tex"))
    fonts = sorted(p for d in ("opentype", "truetype") for p in (dist / "fonts" / d / "public" / package).glob("*.[ot]tf"))
    if not fonts:
        left_out(f"the drawing pad's icons of {package}: no font of it")
        return []
    def font(part):
        brands = part.startswith("brands")
        return next((f for f in fonts if ("Brands" in f.name) == brands and (brands or "Solid" in f.name)), fonts[0])
    out = [[cmd, int(code, 16), font(part), name] for cmd, name, part, code in
           re.findall(r'\\__fontawesome_def_icon:nnnnn\{(\\\w+)\}\{([\w-]+)\}\{(\w+)\}\{\d+\}\{"([0-9A-Fa-f]+)\}', texts)]
    codes = dict(re.findall(r'\\csname \w+@([\w-]+)\\endcsname\{+(?:\\\w+)?\\symbol\{"([0-9A-Fa-f]+)\}', texts))
    out += [[cmd, int(codes[name], 16), fonts[0], name] for cmd, name in re.findall(r'\\def(\\\w+)\{+\\\w+icon\{([\w-]+)\}\}', texts) if name in codes]
    if not out:
        left_out(f"the drawing pad's icons of {package}: none read from its files")
    return out


def emoji(dist):
    r"""[codepoint, name, description] of each emoji of the `emoji` package that is one character (a variation selector aside):
    `\emoji{name}` sets it, drawn here in the monochrome Noto Emoji font. Empty without the package or the font."""
    table = subprocess.run(["kpsewhich", "emoji-table.def"], capture_output=True, text=True).stdout.strip()
    font = dist / "fonts/truetype/google/noto-emoji/NotoEmoji-Regular.ttf"
    if not table or not font.is_file():
        left_out(f"the drawing pad's emoji: no {'emoji-table.def' if not table else font.name}")
        return []
    found = re.findall(r"\\__emoji_def:nnnnn \{([^}]*)\} \{([^}]*)\} \{([^}]*)\} \{([^}]*)\}", Path(table).read_text(errors="replace"))
    out = []
    for chars, name, aliases, about in found:
        codes = [int(c, 16) for c in re.findall(r"\^+([0-9a-fA-F]+)", chars) if int(c, 16) != 0xFE0F]
        if len(codes) == 1:
            out.append([codes[0], name, " ".join([about.replace("~", " ").lower(), *re.split(r",\s*", aliases)]).strip()])
    if not out:
        left_out(f"the drawing pad's emoji: none read from {table}")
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


def between_words(y0, y1, cell, x0, its, cells):
    """The glyph box `y0`..`y1` of `cell`, cut off before the words over and under it: a caption, a column head or the
    text after a table (a line without commands) is no part of the symbol."""
    words = [d for d in its if re.search(r"[A-Za-z]{3}", d["txt"]) and d["left"] < cell["left"] and d["left"] + d["w"] > x0]
    # over the cell, a word beside a symbol is that row's; a caption reaches as low as the rest of its line
    over = [d for d in words if not any(abs(d["top"] - e["top"]) < 8 for e in cells)]
    bottoms = [e["top"] + e["h"] for d in over for e in its if abs(e["top"] - d["top"]) <= 3]
    return (max([y0, *(y for y in bottoms if y <= cell["top"])]),
            min([y1, *(d["top"] for d in words if d["top"] >= cell["top"] + cell["h"])]))


def symbol_piece(cols, gap):
    r"""The first and last inked column of the leftmost piece of ink (pieces are over `gap` apart): a symbol, not the
    second column of `\Big` versions or a description, nor the hairline the text before the cell leaves at its edge."""
    starts = [0, *(i for i in range(1, len(cols)) if cols[i] - cols[i - 1] > gap), len(cols)]
    pieces = [cols[a:b] for a, b in zip(starts, starts[1:])]
    piece = next((p for p in pieces if len(p) > 2), pieces[0])
    return piece[0], piece[-1]


SYMBOL_LIST = "doc/latex/comprehensive/symbols-a4.pdf"

def comprehensive_reads(dist):
    """Whether the symbol list can be read here: a TeX tree without documentation lacks its PDF."""
    return (dist / SYMBOL_LIST).is_file() and all(shutil.which(p) for p in ("pdftohtml", "pdftoppm"))


def symbol_tables(pages, ams):
    """The symbol list's tables of contents: `{number: (packages, title)}`. A title is set in its number's font and the
    packages in another one; which fonts these are differs between the editions."""
    face = lambda x: x["font"].rstrip("0123456789")  # one face in every size, as the small A of LaTeX has
    toc = {}
    for its in pages:
        for it in its:
            m = re.match(r"Table (\d+):", it["txt"])
            if m and it["left"] < 140:
                line = [x for x in its if abs(x["top"] - it["top"]) <= 3 and 150 < x["left"] < 770]
                pkgs = [x["txt"].strip() for x in line if face(x) != face(it) and re.fullmatch(r"[\w-]+", x["txt"].strip())]
                title = " ".join([it["txt"][len(m[0]):]] + [x["txt"] for x in line if face(x) == face(it) and x is not it])
                title = re.sub(r"(\s*\.)+\s*\d*\s*$", "", re.sub(r"L A TEX 2\S*", "LaTeX2e", title)).strip()
                toc.setdefault(int(m[1]), ([ams if p == "AMS" and ams else p for p in pkgs], title))
    return toc


def table_captions(its):
    """`(top, number)` of each table that starts on the page: "Table" and its number are two runs of small capitals."""
    return sorted((it["top"], int(its[i + 1]["txt"].split(":")[0])) for i, it in enumerate(its[:-1])
                  if it["txt"] == "Table" and re.match(r"\d+:", its[i + 1]["txt"]))


def page_chapters(pages):
    """The chapter each page is in, by its running head, or on a chapter's first page by its heading."""
    out, chapter = [], 0
    for its in pages:
        for i, it in enumerate(its):
            head = it["top"] < 130 and re.fullmatch(r"Chapter (\d+)\.", it["txt"])
            opening = i == 0 and it["txt"] == "Chapter" and len(its) > 1 and re.fullmatch(r"(\d+)\.", its[1]["txt"])
            if m := head or opening:
                chapter = int(m[1])
        out.append(chapter)
    return out


def unread_tables(toc, captions, read):
    """What of the symbol list was not read, by its list of tables and its captions, which must agree: each listed table
    has its caption and gives a symbol, and no captioned table of the listed chapters is missing from the list. Numbers
    may skip, an edition counts tables it does not set.
    `captions` is `{number: (page, chapter)}`, `read` the numbers of the tables that gave a row."""
    if not toc:
        return ["no list of tables found"]
    faults = []
    last = max((captions[n][1] for n in toc if n in captions), default=0)
    faults += [f"table {n} on page {page} is not in the list of tables" for n, (page, chapter) in sorted(captions.items())
               if n not in toc and chapter <= last]
    for n, (packages, title) in sorted(toc.items()):
        if n not in captions:
            faults.append(f"table {n} ({title}) has no caption in the text")
        # the first chapter's tables are the characters, which the drawing pad takes from the font
        elif captions[n][1] >= 2 and n not in read:
            faults.append(f"table {n} ({title}) on page {captions[n][0]} gave no symbol")
    return faults


def comprehensive(dist):
    r"""The symbols of the Comprehensive LaTeX Symbol List, read from its PDF since that shows them in any font:
    [command, package, kind, table title, glyph bitmap] per table row."""
    pdf = dist / SYMBOL_LIST
    source = dist / "doc/latex/comprehensive/source/symbols.tex"
    if not comprehensive_reads(dist):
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
    toc = symbol_tables([its for _, its in pages], ams and ams[1])
    wanted = sorted({p for ps, _ in toc.values() for p in ps})
    have = {Path(p).stem for p in subprocess.run(["kpsewhich", *[f"{w}.sty" for w in wanted]], capture_output=True, text=True).stdout.split()}
    scale = 3

    def page(number, its, chapter, table):
        """The rows of one page as [table, kind, command, example, glyph], and the table its end is in."""
        caps = table_captions(its)
        cells = [it for it in its if re.search(r"TT|Mono", it["font"]) and it["top"] > 130]
        out, shot = [], None
        for c in cells:
            tab = table
            for top, n in caps:
                if c["top"] >= top - 2:
                    tab = n
            # a command, or a group that switches the font for one character (`{\pigpenfont A}`)
            group = re.fullmatch(r"\{\\[A-Za-z]+ +[^{}\\]+\}", c["txt"])
            m = re.match(r"\\(?:[A-Za-z@]+|.)((?:\{[^{}]*\}|\[[^\]]*\])*)", c["txt"])
            name = c["txt"] if group else (m[0] if m[1] not in ("", "{A}", "{}") else m[0][:len(m[0]) - len(m[1])]) if m else c["txt"] if len(c["txt"]) <= 3 and c["txt"].strip() else None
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
            # the column to the left ends where the cells of the same line do, not those of the text under the table
            row = [d["left"] + d["w"] for d in cells if d is not c and d["left"] + d["w"] <= c["left"] + 2
                   and d["top"] < c["top"] + c["h"] and d["top"] + d["h"] > c["top"]]
            x0 = max(row, default=c["left"] - 260)
            y0, y1 = between_words(y0, y1, c, x0, its, cells)
            if shot is None:
                shot = numpy.asarray(Image.open(io.BytesIO(subprocess.run(
                    ["pdftoppm", "-gray", "-f", str(number), "-l", str(number), "-scale-to-x", str(width * scale), "-scale-to-y", str(height * scale), str(pdf)],
                    capture_output=True).stdout)).convert("L"))
            cell = shot[int(max(y0, 0) * scale):int(y1 * scale), int(max(x0, 0) * scale):int((c["left"] - 3) * scale)]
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
        return out, (caps[-1][1] if caps else table)

    table, found, captions = None, [], {}
    for (number, its), chapter in zip(pages, page_chapters([its for _, its in pages])):
        captions.update((n, (number, chapter)) for _, n in table_captions(its))
        if number >= 14:
            out, table = page(number, its, chapter, table)
            found += out
    for fault in unread_tables(toc, captions, {row[0] for row in found}):
        left_out(f"the drawing pad's symbols, {pdf.name}: {fault}")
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


def packed_results(work):
    """What satex's runs of the packages found (`database_facts`), or None."""
    known = database_facts(work)
    return results(known, releases_of(SATEX, work / "tlpdb")) if known else None


def established(work, styles):
    """How much each of `styles` is relied on, 0 to 1: the log of how many packages load it, as the database counts
    them ([`loads_of`]), against the most loaded one. 0 for all where no run is there."""
    pages = packed["pages"] if (packed := packed_results(work)) else {}
    found = loads_of(pages)
    loads = {name: len(found.get(f"{name}.sty", ())) for name in styles}
    top = math.log1p(max(loads.values(), default=0)) or 1
    return {name: round(math.log1p(count) / top, 2) for name, count in loads.items()}


def symbols(satex, project, env):
    """The symbols the drawing pad matches against: unicode-math's table in its default font, icon packages in theirs,
    then the symbol list. A row is `[codepoint, name, class, description, font, package]`, plus an index into `glyphs`
    (bitmaps) when no font sets it (font -1)."""
    dist = Path(run("kpsewhich", "-var-value", "TEXMFDIST").strip()).resolve()
    fonts, rows = [], []
    find = lambda name: subprocess.run(["kpsewhich", name], capture_output=True, text=True).stdout.strip()
    def font(path):
        if path not in fonts:
            fonts.append(path)
        return fonts.index(path)
    table = find("unicode-math-table.tex")
    xetex = find("unicode-math-xetex.sty")
    default = re.search(r"\\setmathfont\{([^}]+\.otf)\}", Path(xetex).read_text()) if xetex else None
    math_font = default and find(default[1])
    if not (table and math_font):
        left_out("the drawing pad's math symbols and characters: no unicode-math table or font")
    else:
        found = re.findall(r'\\UnicodeMathSymbol\{"([0-9A-Fa-f]+)\}\{(\\[A-Za-z]+)\s*\}\{\\math(\w+)\}\{([^}]*)\}', Path(table).read_text())
        math = [[int(c, 16), name, cls, about] for c, name, cls, about in found]
        names = {n for _, n, *_ in math}
        italic = {n[4:]: c for c, n, cls, _ in math if n.startswith("\\mit") and cls == "alpha"}
        math += [[italic.get(n[4:], c) if "small" in about else c, "\\" + n[4:], cls, about] for c, n, cls, about in list(math)
                 if n.startswith("\\mup") and cls == "alpha" and "\\" + n[4:] not in names]
        request = json.dumps({"file": SAMPLE, "queries": [{"type": "providers", "names": sorted({n for _, n, *_ in math})}]})
        done = proc([str(satex), "query", "--request", "-", "-f", SAMPLE], input=request, cwd=project, env=env, capture_output=True, text=True)
        provider = answer(done, "which package gives each math symbol", {}, lambda said: {r["name"]: r["package"] for r in said[0]["records"]})
        f = font(Path(math_font))
        rows += [[c, name, cls, about, f, provider.get(name, "unicode-math")] for c, name, cls, about in math]
        spelled = {"#": r"\#", "$": r"\$", "%": r"\%", "&": r"\&", "_": r"\_", "{": r"\{", "}": r"\}", "~": r"\textasciitilde", "^": r"\textasciicircum", "\\": r"\textbackslash"}
        rows += [[ord(c), spelled.get(c, c), "text", unicodedata.name(c).lower(), f, "kernel"] for c in map(chr, range(33, 127))]
    for package in ICON_PACKAGES:
        rows += [[code, cmd, "icon", name.replace("-", " "), font(path), package] for cmd, code, path, name in icons(dist, package)]
    noto = dist / "fonts/truetype/google/noto-emoji/NotoEmoji-Regular.ttf"
    rows += [[code, f"\\emoji{{{name}}}", "icon", about, font(noto), "emoji"] for code, name, about in emoji(dist)]
    known, taken, glyphs = {}, {(r[1], r[5]) for r in rows}, {}
    for r in rows:
        known.setdefault(r[1], r)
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
    """The landing page only links the benchmark page: compile speed ratios close to latexmk say little at a glance."""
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
                    help="leave the slow steps (package caches, hover cards, the examples' results, showcase captures) "
                         "to the next build: take their last results, else none")
    ap.add_argument("--strict", action="store_true", help="fail where a part is left out: what publishes uses it")
    ap.add_argument("--database", type=Path, metavar="PACK", help="only the Database page, of this pack of scripts/texdb.py")
    ap.add_argument("--listings-only", action="store_true",
                    help="only run satex over every example and package in every kernel, and fail if one crashes or lists a name no file has")
    ap.add_argument("--share", metavar="I/N", type=lambda s: tuple(map(int, s.split("/"))),
                    help="with --listings-only: only the I-th of N parts of the packages, for jobs that run at the same time")
    ap.add_argument("--fresh", action="store_true", help="redo every satex run instead of reusing WORK/listings.json and WORK/memo")
    ap.add_argument("--keep-listings", action="store_true",
                    help="reuse the files each package was listed to read across satex builds (a development loop: "
                         "a file a changed interpreter reads besides is missing from the bundle until --fresh)")
    args = ap.parse_args()
    # No satex run of the build may start a background cache builder, which would outlive the build.
    os.environ["SATEX_NO_SETUP"] = "1"
    # `os._exit` on Ctrl+C: unwinding only the main thread would let worker threads start more satex runs.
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
    # Build from a copy of the sources, so an edit made meanwhile never mixes two states into one page.
    snapshot = work / "site-src"
    shutil.rmtree(snapshot, ignore_errors=True)
    shutil.copytree(SITE, snapshot, ignore=shutil.ignore_patterns("__pycache__", "*.pyc"))
    SITE, EXAMPLES = snapshot, snapshot / "examples"
    if not (args.listings_only or args.database):
        sem.load_primitives(SATEX, work / "primitives.json")
    listings = LISTINGS_FILE = work / "listings.json"
    STAMP = installation_stamp() + ("" if args.keep_listings else ";" + KEY)
    print(f"playground: listings hold for {digest(STAMP.encode())}", file=sys.stderr)
    if listings.exists() and not args.fresh:
        # a listing with a name no file has is an older satex's fault: listed again
        LISTINGS.update((k, v) for k, v in json.loads(listings.read_text()).items() if isinstance(v, dict) and all(map(str.isprintable, v["paths"])))
    if args.listings_only:
        bundle(SATEX, work, listings_only=True, share=args.share)
        print(f"playground: {len(LISTED_ANEW)} files listed anew", file=sys.stderr)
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
        "pdfeditjs": emit(out, "pdfedit.js", script("pdfedit.js")),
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
    release_title = f"{release_title}; built {when:%Y-%m-%d %H:%M} UTC"

    def shell(root):
        """What the template's header and footer fill, for a page `root` up from the site's root."""
        return {"root": root, "settings": html.escape(json.dumps(default_settings())), "season": " ".join(root + x for x in penguins), "version": release, "versiontitle": release_title, "repository": repo, "description": html.escape(cargo["description"]),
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
        assets["docsearch"] = emit(out, "docs.json", b"[]")
        return database_page(out, lists_data, {**shell("../"), **chrome("../")})
    charts = mermaid(out, work)
    lean_src = ROOT / "semantics/lean"
    lean_files = sorted(lean_src.rglob("*.lean"), key=str) + [SITE / "export.lean"]
    lean_files = [p for p in lean_files if ".lake" not in p.parts]
    decls = memo(work, "lean-decls", [digest(b"".join(p.read_bytes() for p in lean_files))], lambda: sem.export(lean_src, SITE / "export.lean"))
    commit = run("git", "-C", str(ROOT), "rev-parse", "HEAD").strip()
    sem_ids = {m[1]: m[1] + "-" + re.sub(r"\s", "-", re.sub(r"[^\w\s-]", "", m[2].replace("`", "").lower())) for m in re.finditer(r"^## (\d+)\. (.+)$", (ROOT / "SEMANTICS.md").read_text(), flags=re.M)}
    lean_env, refs, lean, lean_pages, _ = sem.build(ROOT, repo, commit, decls, sem_ids)
    lean_table = {f"semantics/lean/Satex/{s}.lean": f"lean/{s.lower()}.html" for s in sem.LEAN}

    def page(dst, title, body, side=True, kind=None, root=None):
        root = "../" * dst.count("/") if root is None else root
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
                body = re.sub(r'(<span class="badge b-\w+">\w+</span>)\s*<code>(TL [^<]+)</code>', r'\1<span class="badge b-tl">\2</span>', body)
                body = bind_commit_links(commit_ranges(body))
            if dst == "wiki/formal-semantics.html":
                body = formal(body)
            body = films_beside(code_blocks(tex_blocks(body, None if args.docs_only else args.satex.resolve(), work)))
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
    with concurrent.futures.ThreadPoolExecutor(2) as side:
        pages_done = side.submit(docs)
        scoped = side.submit(cards_scope, pages_done, dict(parts))
        manifest, shown, live = ({"symbols": ""}, "", {}) if args.docs_only else playground(args.satex.resolve(), args.wasm.resolve(), work, out)
        written = pages_done.result()
    save_listings()
    manifest["worker"] = minify_script(script("worker.js").decode())
    parts |= {"examples": shown, "manifest": json.dumps(manifest).replace("</", "<\\/"), "root": "../"}
    names, pending = set(), []
    for dst, title, body in written:
        body, found = marked(body, PREVIEW_NAMES())
        names |= found
        pending.append((dst, title, body))
    for key in ("intro", "install"):
        parts[key], found = marked(parts[key], PREVIEW_NAMES())
        names |= found
    card_data = sem.cards(names, formal.rows, lean, refs, *scoped.result(), {k.split(":", 1)[1]: v for k, v in PREVIEWS.items()}, sem.example_defs(pending))
    card_data.update((k, v) for k, v in sem.directive_cards(ROOT).items() if k in names)
    assets["cards"] = emit(out, "cs-cards.json", json.dumps(card_data, ensure_ascii=False, separators=(",", ":")).encode())
    sections = [s for d in written for s in search_sections(*d)]
    if TEXLIVE:
        sections.append(["db/index.html#", "Database", "CTAN package database", "TeX Live releases, commands, signatures, effects, findings, packages added removed updated, versions, documentation, license, CTAN, texdoc"])
    assets["docsearch"] = emit(out, "docs.json", json.dumps(sections, ensure_ascii=False, separators=(",", ":")).encode())
    assets["cli"] = emit(out, "cli.json", run(str(args.satex.resolve()), "completions", "json").encode())
    print(f"cards: {len(card_data)} of {len(names)} control sequences named in code spans", file=sys.stderr)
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
        parts["plugincount"] = str(sum(len(category["plugins"]) for category in manifest["typePlugins"]))
        page("index.html", "Static Analysis for (La)TeX and Friends", fill((SITE / "home.html").read_text(), {
            **assets, **parts, "texlivelink": f'<a class="button ghost" href="{db}">Database</a>' if db else "", "version": release, "versiontitle": release_title, "repository": repo, "description": html.escape(cargo["description"])}), side=False)
    home()
    lost_page = not_found(os.environ.get("SITE_URL", "https://eagleoutice.github.io/satex-analyzer"))
    page(*lost_page)
    compat = '<a href="../db/index.html" target="_blank" title="TeX Live releases and packages">releases</a>' if TEXLIVE else ""
    page("play/index.html", "Playground", fill((SITE / "play.html").read_text(), {**assets, **parts, "texlivecompat": compat}), side=False, kind="play")
    if TEXLIVE:
        database_page(out, lists_data, {**shell("../"), **chrome("../")})
    (out / "draw").mkdir(exist_ok=True)
    (out / "draw/index.html").write_text(minify_html(fill((SITE / "draw.html").read_text(), {**shell("../"), **chrome("../"), "symbols": manifest["symbols"]})))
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
        check_chrome(out, TEXLIVE, {lost_page[0]: lost_page[-1]})
        check_published(out)
    print(f"playground: {len(LISTED_ANEW)} files listed anew; computed anew: {', '.join(sorted(set(MADE))) or 'nothing'}", file=sys.stderr)
    if SKIPPED:
        print(f"fast build: left to the next build: {', '.join(sorted(set(SKIPPED)))}", file=sys.stderr)
    else:
        prune_memo()
    with stage("offline bundle list"):
        offline(out)
    if not FAST and recapture(out):
        home()
    with stage("names of what it ships"):
        listed = site_names.sources(Path(run("kpsewhich", "-var-value", "TEXMFDIST").strip()), SYMBOL_LIST)
        packed = packed_results(work) if TEXLIVE else None
        site_names.write(out, listed, packed and commands_of(packed))
    if args.precompress:
        with stage("gzip of the site"):
            precompress(out)
    for fault in sorted(FAULTS):
        left_out(f"files of a package: {fault}")
    if not FAST:
        (work / "left-out.txt").write_text("".join(f"{w}\n" for w in dict.fromkeys(LEFT_OUT)))
        if LEFT_OUT:
            print("\nsite: THIS SITE LACKS\n" + "".join(f"  - {w}\n" for w in dict.fromkeys(LEFT_OUT)), file=sys.stderr)
            if args.strict:
                sys.exit("site: not for publishing, see what it lacks above")


def database_window(data, db):
    """The showcase's window on the Database page: per command of DB_COMMANDS the packages that define it, the
    first one with its facts, all read as the page reads them, by its manifest `data`. Empty without satex's facts."""
    read = shards.reader(data)
    index, short = read("index.json"), read("short.json")
    rows, esc = index["packages"], html.escape
    link = lambda pkg, cmd="": f'{db}#p={urllib.parse.quote(pkg)}' + (f"&amp;c={urllib.parse.quote(cmd)}" if cmd else "")
    facts = lambda name: read(f"p/{name}.json") or {}
    tabs, panels = [], []
    for cmd in DB_COMMANDS:
        owners = letters.found("n", cmd, read) or []
        page = facts(rows[owners[0]][Column.NAME]) if owners else {}
        own = next((c for c in page.get("cmds", []) if c["n"] == cmd and c.get("use")), None)
        if not own:
            continue
        first, used = rows[owners[0]][Column.NAME], rows[owners[0]][Column.NEEDED_BY]
        release = next((v for v in reversed(read(f"d-{shard_of(first)}.json")[first].get("d", [])) if v), "")
        works = [y for y, how in page.get("works", {}).items() if how == "ok"]
        about = [release and f"version {release}", works and f"SaTeX loads it in TeX Live {', '.join(works)}", used and f"loaded by {used} packages"]
        hits = []
        for at in owners[:DB_HITS]:
            name = rows[at][Column.NAME]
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
        left_out(f"the landing page's window on the Database: none of {', '.join(DB_COMMANDS)} has a signature in it")
        return ""
    return (f'<figure class="shot shot-big shot-db" id="shot-database"><div class="shot-stage"><div class="shot-win db-win">'
            f'<form class="db-search" role="search" action="{db}"><input name="q" type="search" value="{esc(DB_COMMANDS[0])}" aria-label="search the database" autocomplete="off" spellcheck="false"><button>Search</button></form>'
            f'<div class="contrast" role="tablist" aria-label="example commands">{"".join(tabs)}</div>{"".join(panels)}</div></div>'
            f'<figcaption><h3><a class="shot-anchor" href="#shot-database">Database</a></h3><p>{len(rows):,} packages of TeX Live and CTAN. Search a command or a package.</p>'
            f'<a class="shot-try" href="{db}">Open the database →</a></figcaption></figure>')


def showcase(out, live, database=None, db=""):
    """The landing page's showcase: each entry of showcase/shots.json with its light and dark captures, sized so the
    page does not shift."""
    spec, src = json.loads((SITE / "showcase/shots.json").read_text()), SITE / "showcase/img"
    (out / "showcase").mkdir(exist_ok=True)
    size = lambda f: tuple(int.from_bytes(f.read_bytes()[o:o + 4], "big") for o in (16, 20))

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
                left_out(f"the showcase's {ext} pictures: {cmd[0]} made none of {source.name}")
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
            if (src / f"{stem}-{scheme}.webm").exists():
                again = f' loop poster="showcase/{still.name}?v={digest(still.read_bytes())[:8]}"' if loop else ""
                pics.append(f'<video class="shot-video shot-{scheme}" width="{width}" height="{height}"{again} muted playsinline preload="none" aria-hidden="true" '
                            f'data-src="showcase/{vstem}"></video>')
        return "".join(pics)

    def window(stem, alt):
        return f'<div class="shot-win">{pictures(stem, alt)}</div>'

    tikz = lambda text: text.replace("TikZ", "Ti<i class=\"tk\">k</i>Z")
    title = lambda s: f'<h3><a class="shot-anchor" href="#shot-{s["name"]}">{tikz(html.escape(s["title"]))}</a></h3>'
    figures, cards = [], []
    has = lambda name: all((src / f"{name}-{scheme}.png").exists() for scheme in ("light", "dark"))
    demos = {s["demo"] for s in spec["shots"] if s.get("live") and s.get("demo") and has(s["demo"])}
    for s in spec["shots"]:
        name, alt = s["name"], html.escape(f'{s["title"]}: {s.get("caption") or s["alt"]}')
        note = f'<p>{tikz(html.escape(s["caption"]))}</p>' if "caption" in s else ""
        if name in demos:
            continue
        if s.get("live"):
            lines, data = live[name]
            demo = f'<div class="live-demo">{pictures(s["demo"], "", loop=True)}</div>' if s.get("demo") in demos else ""
            go = '<button type="button" class="live-demo-hint">Click to type yourself</button>' if demo else ""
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
        w = s.get("open")
        hash = s["file"]
        if "on" in s:
            deflate = zlib.compressobj(9, wbits=-zlib.MAX_WBITS)
            packed = deflate.compress(json.dumps({"f": s["file"], "t": s["text"]}).encode()) + deflate.flush()
            hash = "s=" + base64.urlsafe_b64encode(packed).decode().rstrip("=")
        hash += "".join(f"&{k}={urllib.parse.quote(str(v), safe='')}" for k, v in zip(("widget", "at", "k"), w or []))
        try_it = f"play/index.html#{hash}"
        tags = s.get("tags", ["Before", "After"])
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
    if database and (window_ := database_window(database, db)):
        after = next((i + 1 for i, f in enumerate(figures) if 'id="shot-tikz"' in f), len(figures))
        figures.insert(after, window_)
    return "\n".join(figures + [f'<div class="cards" role="region" aria-label="More of what SaTeX shows, {len(cards)} cards">{"".join(cards)}</div>'])


SHOT_SOURCES = ("escape.js", "tex.js", "playground.js", "lengths.js", "snapshot.js", "sketch.js", "strokes.js", "views.js", "bib.js", "dialogs.js", "layers.js", "pdfedit.js", "mathlayout.js", "actions.js", "refactor.js", "draw.js", "site.js", "style.css", "play.html", "quiet.mjs", "showcase/capture.mjs")


def recapture(out):
    """Retakes the showcase captures whose inputs changed (showcase/img/keys.json) from the built site. Without Chromium
    or the encoders the old ones stay. SATEX_SHOTS=off skips."""
    if os.environ.get("SATEX_SHOTS") == "off":
        return False
    spec, img = json.loads((SITE / "showcase/shots.json").read_text()), ROOT / "doc/site/showcase/img"
    keys_file = img / "keys.json"
    keys = json.loads(keys_file.read_text()) if keys_file.exists() else {}
    ui = b"".join(script(f) if f.endswith(".js") else (SITE / f).read_bytes() for f in SHOT_SOURCES)
    source = lambda s: next((d / s.get("on", s["file"]) for d in (EXAMPLES, ROOT / "samples") if (d / s.get("on", s["file"])).exists()), None)
    key = lambda s: digest(ui + json.dumps(s, sort_keys=True).encode() + source(s).read_bytes())
    due = {s["name"]: key(s) for s in spec["shots"] if not s.get("live") and source(s)}
    play = SATEX.parent / "satex-playground" if SATEX else None
    served = {s["name"] for s in spec["shots"] if s.get("server")}
    needs_server = [] if play and play.is_file() else [n for n, k in due.items() if keys.get(n) != k and n in served]
    due = {n: k for n, k in due.items() if n not in needs_server}
    due = {n: k for n, k in due.items() if keys.get(n) not in (k, f"failed {k}") or keys[n] == k and not all((img / f"{n}-{c}.png").exists() for c in ("light", "dark"))}
    # `--dev` reuses an old build: a shot of an example changed since would wait for what never comes.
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
    # A busy machine records timings several times too slow, so the last captures are kept. `SATEX_SHOTS=force` overrides.
    cores = os.cpu_count() or 2
    if os.getloadavg()[0] > cores / 4 and os.environ.get("SATEX_SHOTS") != "force":
        server.shutdown()
        print(f"showcase: {len(due)} captures out of date, kept: the machine is busy (load {os.getloadavg()[0]:.1f} of {cores} cores); "
              "build again when it is idle, or SATEX_SHOTS=force", file=sys.stderr)
        return False
    # Each browser with the engine needs about 3 GB and two idle cores. Shots that compile run one at a time.
    idle = cores - os.getloadavg()[0]
    slots = max(1, min(2, available_memory() // (3 * 2**30), int(idle) // 2))
    if any(n in served for n in due):
        slots = 1
    names, url = list(due), f"http://127.0.0.1:{server.server_address[1]}/"
    urls, playground = {}, None
    if any(n in served for n in names):
        import socket
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        playground = subprocess.Popen([str(play), "--dev", "--as-is", "--port", str(port), "--out", str(out.resolve())], cwd=ROOT, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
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
    more = [[e["bundle"], e["size"]] for e in [*(k["caches"] for k in kernels[:1] if "caches" in k), *kernels[1:], *(k["caches"] for k in kernels[1:] if "caches" in k), *packages, *json.loads((out / manifest["languages"]).read_text()), *(v for n, v in manifest["visits"].items() if n != manifest["sample"])]]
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
        # A file that another build removed meanwhile is skipped, never a failed build.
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
    took = sum(t for t, _ in RUNS)
    print(f"playground: {len(RUNS)} satex runs, {took:.0f} s of {JOBS} slots' time in {time.monotonic() - began:.0f} s; slowest: "
          + "; ".join(f"{t:.0f} s {c[:90]}" for t, c in sorted(RUNS, reverse=True)[:5]), file=sys.stderr)
