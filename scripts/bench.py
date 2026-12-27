#!/usr/bin/env python3
"""Benchmarks of `satex lint`: one entry of the site's data per release, or two binaries against each other.

  python3 scripts/bench.py [--build] [--satex target/release/satex] [--version V] [--data doc/site/bench/data.json]
  python3 scripts/bench.py --ab OLD NEW [--pairs 9] [--scenario build|edit|cold] [--allow steps,runs] [DOC...]
  python3 scripts/bench.py --merge NEW.json [--data doc/site/bench/data.json]
  python3 scripts/bench.py --latency [--edits 30] [--warmup 5] [--growth 2] [DOC...]

Documents: the DOCs given, else `--docs` (benches/docs.txt, with --ab benches/ab.txt), and with --local also
benches/local.txt (git-ignored, for documents that must not be published). A line is a document, then
`-kernel` for each kernel it is not run under. `gen:bigbuild-N` is generated (benches/speed/gen.py).

Sound by construction, in both modes:
  identity  Every run yields its findings (as a set), steps, build runs, pages and whether it reached the end.
            Runs of one binary must agree, cold caches with warm ones too. With --ab the old binary is the
            reference of the new one: other findings, pages or end fail (exit 1), other steps or runs fail
            unless `--allow steps,runs` names them as meant.
  metric    Steps and allocations do not depend on the machine. Time is CPU seconds (user+sys of the process
            and its children), wall is only shown. User-space instructions are counted where Linux allows
            (perf_event_open): they repeat to about 0.01 %, so a small change shows there first.
  caches    Each binary has its own cache folder under --work, named by the binary's hash, and its own copy
            of the document. SATEX_NO_SETUP keeps the background cache build off, and a run waits while one
            holds the folder. With --ab both caches have the same past (the documents run with them, in
            order), else both start empty: what a cache serves depends on it. Before measuring, a binary runs until two runs in a row report the same cache
            use and the same steps served from caches (--prime runs at most). A measured run that is
            served other steps fails: the caches still moved.
  load      A run starts while the 1-minute load is at most --max-load. --on-load says what happens above:
            wait (--load-wait seconds, then go on with a warning), warn or refuse.
Scenarios:
  build  the whole build from nothing with warm package caches (`cache.document=false`). The default.
  edit   the rebuild after a comment line changed, from the build files the last build left.
  cold   the whole build with an empty cache folder, emptied before every run.
--latency: the wait after a keystroke in `satex lsp`, per document at three places (5 %, 50 % and 95 % of its
prose lines, in reading order). A sample is one word typed into a line (a new word each time, so no kept run
answers it) after --warmup unmeasured ones: the seconds to the first findings of the new text and to the last
before the server rests, and the steps the run took itself, which no load moves. Median, P5 and P95 per place.
A wait must not grow with the document: `growth` is the median at the end over the one at the start, and
between two sizes of one generated document (`gen:mixed-10 gen:mixed-100 gen:mixed-300`, the default) the
largest over the smallest. --growth F fails the run (exit 1) where the steps grow by more than that factor.
--ab: every pair starts both binaries together (--serial: one after the other, order swapped each pair), so
both see the same load. Per document: the median of the paired CPU ratios, its 95 % bootstrap interval and a
sign test. "no significant change" unless the interval excludes 0 and the sign test has p < 0.05. A change
that is real but under --min-effect percent is named so, and counts as none.
--max-ratio F asks one thing only: did a document get dearer than F times what OLD needs? It counts instructions, or CPU
time where Linux does not count them. Two releases may find other things, so results are not compared.

The entry is written after every document, marked `partial` until the last one. A document whose measurement
fails, and every one left when the environment's BENCH_BUDGET seconds are spent, is named in `unmeasured`.
Each run keeps the `spread` (fastest, slowest) of --reps runs, the entry the `machine` it ran on.

The release run fails (exit 1, the entry is still written) on an identity failure, or when a document and
kernel that reached the end in the newest entry of another version in `--baseline` no longer does, or takes
more than STEPS_FACTOR times its steps there (entries of the same scenario only)."""
import argparse, ctypes, fcntl, functools, hashlib, json, math, os, platform, random, re, shutil, statistics, struct, subprocess, sys, time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
KERNELS = ["tex", "pdftex", "xetex", "luatex"]
# What like-for-like runs agree on. The first three are the result, the others how it was reached.
RESULT, EFFORT = ["findings_id", "pages", "end"], ["steps", "runs"]
# The settings a scenario adds, and whether its caches are primed.
# No wall-clock limit: `limits.seconds` ends a build between two runs when the next one would not fit, so the
# machine's load would decide how many runs are measured. `--timeout` bounds a run here.
# The date is fixed: `\today` and `\time` are text a run reads, so another minute is another number of steps.
CLOCK = ["--set", "limits.seconds=0", "--set", "clock=2026-01-01T12:00:00Z"]
SCENARIOS = {"build": ([*CLOCK, "--set", "cache.document=false"], True), "edit": (CLOCK, True), "cold": ([*CLOCK, "--set", "cache.document=false"], False)}
# Steps are the same on every machine: past this factor a run got dearer, not noisier.
STEPS_FACTOR = 2
MARK = "% bench edit "


class Slot:
    """A binary with its own cache folder and its own copies of the documents."""

    def __init__(self, label, satex, work, extra=()):
        self.label, self.satex, self.extra = label, Path(satex).resolve(), list(extra)
        if not self.satex.exists():
            sys.exit(f"{satex} not found, build it or pass --build")
        self.digest = hashlib.sha256(self.satex.read_bytes()).hexdigest()[:12]
        # Same length for every slot: the environment's size shifts the stack, which alone moves times.
        self.cache, self.docs = work / "cache" / f"{label}-{self.digest}", work / "docs" / label
        # What was run with this cache, in order: what a cache holds depends on it.
        self.history = self.cache / "bench.history"

    def ran(self):
        """The cache's past, empty for no cache yet. A cache without a record has a past of its own."""
        return self.history.read_text() if self.history.exists() else f"unknown, {self.label}" if self.cache.exists() else ""

    def copy(self, doc):
        """A fresh copy of the document's folder, the document's path in it."""
        to = self.docs / hashlib.sha256(str(doc.parent).encode()).hexdigest()[:8]
        shutil.rmtree(to, ignore_errors=True)
        shutil.copytree(doc.parent, to, symlinks=True)
        return to / doc.name


def wait_background(cache):
    """Waits while a background cache build holds `cache` (it would take CPU and move the caches)."""
    lock = cache / "background.run"
    while lock.exists():
        with open(lock) as f:
            try:
                fcntl.flock(f, fcntl.LOCK_EX | fcntl.LOCK_NB)
                return
            except OSError:
                time.sleep(2)


def counter():
    """A file that counts the user-space instructions of the children this thread starts from now on,
    or None where the system gives none (perf_event_open: not Linux, a container, perf_event_paranoid > 2)."""
    number = {"x86_64": 298, "aarch64": 241}.get(platform.machine()) if sys.platform == "linux" else None
    if number is None:
        return None
    # perf_event_attr: hardware, instructions. Off here, inherited, user space only, on at the child's exec.
    attr = struct.pack("IIQQQQQIIQ", 0, 64, 1, 0, 0, 0, 1 | 2 | 32 | 64 | 4096, 0, 0, 0)
    fd = ctypes.CDLL(None, use_errno=True).syscall(number, attr, 0, -1, -1, 0)
    return fd if fd >= 0 else None


@functools.cache
def fail_never(satex):
    """The option that ends a run with findings well. A release from before it had it ends with 1, which counts as an end too."""
    known = subprocess.run([str(satex), "lint", "--help"], capture_output=True, text=True).stdout
    return ["--fail-on", "never"] if "--fail-on" in known else []


def run(slot, doc, args, timeout):
    """One `satex lint` of `doc` in its folder: time, counts and identity."""
    wait_background(slot.cache)
    cmd = [str(slot.satex), "lint", *fail_never(slot.satex), "--stats-json", "--format", "json", "--color", "never", *args, *slot.extra, "-f", doc.name]
    env = {**os.environ, "SATEX_NO_SETUP": "1", "SATEX_CACHE": str(slot.cache), "LC_ALL": "C"}
    out, err = doc.with_suffix(".bench-out"), doc.with_suffix(".bench-err")
    count, started = counter(), time.perf_counter()
    with open(out, "wb") as o, open(err, "wb") as e:
        child = subprocess.Popen(cmd, cwd=doc.parent, stdout=o, stderr=e, env=env)
    # wait4 gives this child's CPU time, also beside another child. Polled, so a kill never hits a reused pid.
    done = (0, 0, None)
    while done[0] == 0:
        if time.perf_counter() - started > timeout:
            child.kill()
            done = os.wait4(child.pid, 0)
            break
        done = os.wait4(child.pid, os.WNOHANG)
        time.sleep(0.005 if done[0] == 0 else 0)
    wall, usage = time.perf_counter() - started, done[2]
    child.returncode = code = os.waitstatus_to_exitcode(done[1])
    instructions = None
    if count is not None:
        instructions = struct.unpack("Q", os.read(count, 8))[0] or None
        os.close(count)
    text = err.read_text(errors="replace")
    stats = next((s for s in (parse(l) for l in reversed(text.splitlines()) if l.startswith("{")) if s), {})
    # the copy's folder is no part of a finding
    items = parse(out.read_text(errors="replace").replace(str(doc.parent), "."))
    items = items if isinstance(items, list) else next((v for v in (items or {}).values() if isinstance(v, list)), None)
    canonical = sorted(json.dumps(i, sort_keys=True) for i in items or [])
    return {
        "cpu": round(usage.ru_utime + usage.ru_stime, 3), "wall": round(wall, 3), "instructions": instructions,
        "peak": stats.get("peak_mib"), "steps": stats.get("steps"), "forks": stats.get("forks"),
        "runs": stats.get("runs"), "pages": stats.get("pages"), "allocations": stats.get("allocations"), "served": stats.get("served_steps"),
        # a build `limits.seconds` or `limits.memory` stopped, between two runs too, did not reach its end
        "end": "budget exhausted" not in text and code in (0, 1) and bool(stats) and not stats.get("stopped"),
        "stopped": stats.get("stopped"),
        "findings": None if items is None else len(items),
        "findings_id": None if items is None else hashlib.sha256("\n".join(canonical).encode()).hexdigest()[:12],
        "_items": canonical, "code": code, **({"timeout": True} if code == -9 and wall > timeout else {}), "stats": stats,
    }


def parse(text):
    try:
        return json.loads(text)
    except ValueError:
        return None


# What a binary from before `--stats-json` had them leaves out: never compared with a binary that has them.
LATER = ["runs", "pages"]


def differs(a, b, keys):
    """`keys` on which two runs differ, as text."""
    unknown = lambda k: k in LATER and (a.get(k) is None or b.get(k) is None)
    return [f"{k.removesuffix('_id')} {a.get(k)} -> {b.get(k)}" for k in keys if a.get(k) != b.get(k) and not unknown(k)]


def edit(doc, n):
    """Changes one comment line of the document: the text differs, what it means does not."""
    lines = [l for l in doc.read_text(errors="surrogateescape").splitlines(keepends=True) if not l.startswith(MARK)]
    at = next((i for i in range(len(lines) - 1, -1, -1) if lines[i].lstrip().startswith("\\end{document}")), len(lines))
    doc.write_text("".join(lines[:at] + [f"{MARK}{n}\n"] + lines[at:]), errors="surrogateescape")


class Guard:
    """The load guard: `quiet()` before every run, the warnings it gave in `seen`."""

    def __init__(self, a):
        self.max, self.mode, self.wait, self.seen = a.max_load, a.on_load, a.load_wait, []

    def quiet(self):
        load, until = os.getloadavg()[0], time.monotonic() + (self.wait if self.mode == "wait" else 0)
        while load > self.max and time.monotonic() < until:
            time.sleep(5)
            load = os.getloadavg()[0]
        if load > self.max:
            if self.mode == "refuse":
                sys.exit(f"load {load:.1f} is above --max-load {self.max:g}: not measuring (--on-load warn to go on)")
            if self.mode == "wait":
                print(f"warning: load {load:.1f} stayed above --max-load {self.max:g} for {self.wait:g} s, going on", file=sys.stderr)
            # waited once: a machine that stays busy is not waited for before every run
            self.mode = "warn"
            self.seen.append(round(load, 1))
        return round(load, 1)


def measure(slots, doc, kernel, a, guard, reps, timeout):
    """`reps` measured runs of `doc` per slot, the slots side by side, after their caches settled.
    Returns the runs per slot and what is wrong with them."""
    args, primed = SCENARIOS[a.scenario]
    args = [*args, "--set", f"engine={kernel}", *a.args]
    copies, problems = [s.copy(doc) for s in slots], []
    name = f"{a.names.get(doc, doc)} ({kernel})"
    for s in slots:
        s.cache.mkdir(parents=True, exist_ok=True)
        with open(s.history, "a") as f:
            f.write(f"{name} {a.scenario} {' '.join(a.args)}\n")

    def together(order, timeout):
        guard.quiet()
        jobs = [lambda i=i: run(slots[i], copies[i], args, timeout) for i in order]
        if a.scenario == "cold":
            for i in order:
                shutil.rmtree(slots[i].cache, ignore_errors=True)
        if a.serial or len(jobs) == 1:
            got = [j() for j in jobs]
        else:
            with ThreadPoolExecutor(len(jobs)) as pool:
                got = [f.result() for f in [pool.submit(j) for j in jobs]]
        return [got[order.index(i)] for i in range(len(slots))]

    both = list(range(len(slots)))
    last = [None] * len(slots)
    # A rebuild takes other steps than the build before it, never another result.
    keys = RESULT + (EFFORT if a.scenario == "build" else [])
    # What a cache gave: the same in two runs in a row means the caches have settled.
    state = lambda r: (r["stats"].get("cache"), r["served"])
    for n in range(a.prime if primed else 0):
        if a.scenario == "edit" and n:
            for c in copies:
                edit(c, -n)
        now = together(both, timeout * 8)
        for s, old, new in zip(slots, last, now):
            if old and differs(old, new, keys):
                problems.append(f"{name}: {s.label} with warmer caches: {', '.join(differs(old, new, keys))}")
        if all(old and state(old) == state(new) for old, new in zip(last, now)):
            break
        last = now
    else:
        if primed:
            problems.append(f"{name}: the caches did not settle in {a.prime} runs")
    runs = [[] for _ in slots]
    for n in range(reps):
        if a.scenario == "edit":
            for c in copies:
                edit(c, n)
        for i, r in enumerate(together(both if n % 2 == 0 else both[::-1], timeout)):
            runs[i].append({**r, "load": round(os.getloadavg()[0], 1)})
    for s, rs, primer in zip(slots, runs, last):
        for r in rs[1:]:
            if differs(rs[0], r, RESULT + EFFORT + ["served"]):
                problems.append(f"{name}: {s.label} is not the same in every run: {', '.join(differs(rs[0], r, RESULT + EFFORT + ['served']))}")
                break
        if primer and rs and differs(primer, rs[0], keys):
            problems.append(f"{name}: {s.label} measured against its priming run: {', '.join(differs(primer, rs[0], keys))}")
        if not all(r["end"] for r in rs):
            why = sorted({f"limits.{r['stopped']} stopped it" for r in rs if r.get("stopped")})
            problems.append(f"{name}: {s.label} did not reach the end{': ' + ', '.join(why) if why else ''}")
    return runs, problems


def interval(values, seed=1, draws=10000):
    """The 95 % bootstrap interval of the median."""
    rng = random.Random(seed)
    medians = sorted(statistics.median(rng.choices(values, k=len(values))) for _ in range(draws))
    return medians[int(0.025 * draws)], medians[int(0.975 * draws) - 1]


def sign_test(values):
    """Two-sided p of as many values on one side of 0 as seen."""
    n, k = sum(v != 0 for v in values), max(sum(v > 0 for v in values), sum(v < 0 for v in values))
    return min(1.0, 2 * sum(math.comb(n, i) for i in range(k, n + 1)) / 2**n) if n else 1.0


def paired(old, new, key, a):
    """The change of `key` from `old` to `new` over the pairs: median ratio in percent, interval, p, verdict."""
    ratios = [math.log(n[key] / o[key]) for o, n in zip(old, new) if o.get(key) and n.get(key)]
    if not ratios:
        return None
    percent = lambda x: round((math.exp(x) - 1) * 100, 3)
    (low, high), mid, p = interval(ratios), statistics.median(ratios), sign_test(ratios)
    verdict = "no significant change"
    if (low > 0 or high < 0) and p < 0.05:
        verdict = ("faster" if mid < 0 else "slower") if abs(percent(mid)) >= a.min_effect else "real, under --min-effect"
    return {"pairs": len(ratios), "change": percent(mid), "interval": [percent(low), percent(high)], "p": round(p, 4), "verdict": verdict}


SHOWN = ["cpu", "instructions", "wall", "steps", "served", "runs", "pages", "allocations", "peak", "findings"]


def compare(old, new, a):
    """The comparison of two slots' runs of one document: CPU time decides, instructions support it."""
    median = lambda rs, key: statistics.median([r[key] for r in rs if r.get(key) is not None] or [None]) if rs else None
    last = lambda key: [rs[-1]["stats"].get(key) if rs else None for rs in (old, new)]
    phases = lambda rs: {p: statistics.median(r["stats"].get("phases_ms", {}).get(p, 0) for r in rs) for p in (rs[0]["stats"].get("phases_ms", {}) if rs else {})}
    cpu = paired(old, new, "cpu", a)
    return {"pairs": min(len(old), len(new)), "verdict": cpu["verdict"] if cpu else "no significant change", "cpu": cpu,
            "instructions": paired(old, new, "instructions", a), "median": {k: [median(old, k), median(new, k)] for k in SHOWN},
            "phases_ms": [phases(old), phases(new)], "cache": last("cache"), "call_memo": last("call_memo")}


def show(name, kernel, c, a):
    number = lambda v: "-" if v is None else f"{v:,.0f}" if float(v).is_integer() or v >= 1000 else f"{v:,.3f}"
    tidy = lambda v: round(v, 1) if isinstance(v, float) else v
    print(f"\n{name} ({kernel}, {a.scenario}, {c['pairs']} pairs)")
    print(f"  {'':14}{'old':>16}{'new':>16}  new against old")
    for key, (o, n) in c["median"].items():
        note = "same" if o == n else f"{(n / o - 1) * 100:+.2f} %" if o and n is not None else ""
        if c.get(key):
            t = c[key]
            note = f"{t['change']:+.2f} % [{t['interval'][0]:+.2f}, {t['interval'][1]:+.2f}], sign test p {t['p']:.3f}: {t['verdict']}"
        print(f"  {key + (' s' if key in ('cpu', 'wall') else ' MiB' if key == 'peak' else ''):14}{number(o):>16}{number(n):>16}  {note}")
    for label, (o, n) in (("phase ms", c["phases_ms"]), ("cache", c["cache"]), ("call memo", c["call_memo"])):
        if o or n:
            print(f"  {label:14}" + "  ".join(f"{k} {tidy((o or {}).get(k))} | {tidy((n or {}).get(k))}" for k in (o or n)))


def ab(a, docs, guard):
    work = Path(a.work)
    slots = [Slot("a", a.ab[0], work), Slot("b", a.ab[1], work, a.args_new)]
    # A package cache serves a document differently after other documents used it (0.5 % of the
    # instructions, measured). Only caches with the same past are compared.
    if a.fresh or slots[0].ran() != slots[1].ran():
        print("both caches start empty" + ("" if a.fresh else ": they had another past"), file=sys.stderr)
        for s in slots:
            shutil.rmtree(s.cache, ignore_errors=True)
    if a.pairs < 6:
        print(f"note: {a.pairs} pairs cannot show a significant change (the sign test needs 6)", file=sys.stderr)
    print(f"old {slots[0].satex} (cache {slots[0].cache})\nnew {slots[1].satex} (cache {slots[1].cache})"
          f"{' with ' + ' '.join(a.args_new) if a.args_new else ''}\nload {os.getloadavg()[0]:.1f}, at most {guard.max:g}", flush=True)
    results, failed, dearer = [], [], []
    docs = list(docs)
    if not docs:
        sys.exit("no document to compare: is the list of --docs there?")
    for doc, skipped in docs:
        for kernel in (k for k in a.kernels if k not in skipped):
            (old, new), problems = measure(slots, doc, kernel, a, guard, a.pairs, a.timeout)
            name = str(a.names.get(doc, doc))
            c = compare(old, new, a)
            if a.max_ratio:
                # a run that stopped early did other work: no ratio
                whole = all(r["end"] for r in old + new)
                what = "instructions" if c["instructions"] else "cpu"
                ratio = statistics.median(n[what] / o[what] for o, n in zip(old, new))
                if whole:
                    print(f"{name} ({kernel}): {ratio:.2f} times the {what} of the old one", flush=True)
                if whole and ratio > a.max_ratio:
                    dearer.append(f"{name} ({kernel}): {ratio:.2f}")
                failed += problems
                for x in old + new:
                    del x["_items"]
                results.append({"doc": name, "kernel": kernel, **c, "problems": problems, "old": old, "new": new})
                continue
            diff = differs(old[0], new[0], RESULT) + [d for d in differs(old[0], new[0], EFFORT) if d.split()[0] not in a.allow]
            problems += [f"{name} ({kernel}): new against old: {d}" for d in diff]
            # which findings: the first few only in one of the two
            for sign, mine, other in (("-", old[0], new[0]), ("+", new[0], old[0])):
                for item in [json.loads(i) for i in sorted(set(mine["_items"]) - set(other["_items"]))][:5]:
                    problems.append(f"  {sign} {item.get('code')} {item.get('file')}:{item.get('line')} {str(item.get('message'))[:100]}")
            for r in old + new:
                del r["_items"]
            if problems:
                c["verdict"] = "NOT COMPARABLE"
                for t in (c["cpu"], c["instructions"]):
                    if t:
                        t["verdict"] = "NOT COMPARABLE"
            show(name, kernel, c, a)
            blind = [k for k in LATER if old[0].get(k) is None or new[0].get(k) is None]
            if blind:
                print(f"  not compared, a binary does not report it: {', '.join(blind)}")
            for p in problems:
                print(f"  FAILED {p}")
            sys.stdout.flush()
            failed += problems
            results.append({"doc": name, "kernel": kernel, **c, "problems": problems, "old": old, "new": new})
    report = {"old": str(slots[0].satex), "new": str(slots[1].satex), "scenario": a.scenario, "date": time.strftime("%Y-%m-%dT%H:%M:%S"),
              "max_load": guard.max, "loads_above": guard.seen, "results": results}
    out = Path(a.json) if a.json else work / f"ab-{time.strftime('%Y%m%d-%H%M%S')}.json"
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(report, indent=1) + "\n")
    print(f"\n{' '.join(f'{v}: {sum(r['verdict'] == v for r in results)}' for v in dict.fromkeys(r['verdict'] for r in results))}; runs in {out}")
    if guard.seen:
        print(f"warning: {len(guard.seen)} starts above load {guard.max:g} (up to {max(guard.seen)}): the pairs share the load, the times are not absolute")
    if dearer:
        sys.exit(f"DEARER than {a.max_ratio:g} times the old binary:\n  " + "\n  ".join(dearer))
    if failed:
        sys.exit("NOT COMPARABLE: a time is only compared between runs that do the same\n  " + "\n  ".join(failed))


def regressions(baseline, version, runs, scenario):
    """What `runs` lost against the newest entry of another version in `baseline`."""
    entries = [e for e in (json.loads(baseline.read_text()) if baseline.exists() else []) if e["version"] not in (version, "unreleased")]
    if not entries:
        return []
    last = max(entries, key=lambda e: e["date"])
    before = {(r["doc"], r["kernel"]): r for r in last["runs"] if r.get("end")}
    lost = []
    for r in runs:
        old = before.get((r["doc"], r["kernel"]))
        if old is None:
            continue
        where = f"{r['doc']} ({r['kernel']})"
        if not r.get("end"):
            lost.append(f"{where}: reached the end in {last['version']}, not now")
        # An entry of another scenario (before `scenario` was recorded: a rebuild) counts other steps.
        elif last.get("scenario") == scenario and old.get("steps") and (r.get("steps") or 0) > STEPS_FACTOR * old["steps"]:
            lost.append(f"{where}: {r['steps']} steps, {old['steps']} in {last['version']}")
    return lost


def merge(data, new):
    """Folds `new` entries into `data`. A release replaces its entry, an unreleased commit only that commit's."""
    old = json.loads(data.read_text()) if data.exists() else []
    key = lambda e: (e["version"], e["commit"] if e["version"] == "unreleased" else None)
    keep = {key(e) for e in new}
    data.parent.mkdir(parents=True, exist_ok=True)
    part = data.with_name(data.name + ".part")
    part.write_text(json.dumps([e for e in old if key(e) not in keep] + new, indent=1) + "\n")
    part.replace(data)


def machine():
    """What the figures were measured on."""
    read = lambda f, pattern: next(iter(re.findall(pattern, Path(f).read_text(), re.M)), None) if Path(f).exists() else None
    mem = read("/proc/meminfo", r"^MemTotal:\s+(\d+)")
    return {"cpu": read("/proc/cpuinfo", r"^model name\s*:\s*(.+)$"), "cores": os.cpu_count(),
            "ram_gib": mem and int(mem) // 1048576, "os": f"{platform.system()} {platform.release().split('-')[0]}"}


def spread(rs):
    """The fastest and slowest (smallest and largest) of repeated runs; nothing for a single one."""
    seen = {k: [r[k] for r in rs if r.get(k) is not None] for k in ("cpu", "wall", "peak")}
    return {k: [min(v), max(v)] for k, v in seen.items() if len(v) > 1}


def release(a, docs, guard):
    data, slot = Path(a.data), Slot("r", a.satex, Path(a.work))
    if a.version is None:
        a.version = re.search(r'^version\s*=\s*"([^"]+)"', (ROOT / "Cargo.toml").read_text(), re.M).group(1)
    if a.commit is None:
        a.commit = subprocess.run(["git", "rev-parse", "--short", "HEAD"], capture_output=True, text=True).stdout.strip()
    runs, lost, left = [], [], []
    # "plain": timed as a user's run. Entries without it (up to 0.2.10) ran with satex's token counters on.
    entry = {"version": a.version, "date": a.date, "commit": a.commit, "scenario": a.scenario, "timing": "plain", "machine": machine(), "runs": runs}
    until = time.monotonic() + float(os.environ.get("BENCH_BUDGET") or "inf")

    def write(**more):
        merge(data, [{**entry, **({"unmeasured": left} if left else {}), **more}])

    for doc, skipped in docs:
        for kernel in (k for k in a.kernels if k not in skipped):
            name = f"{a.names.get(doc, doc)} ({kernel})"
            if time.monotonic() > until:
                left.append(name)
                continue
            try:
                (rs,), problems = measure([slot], doc, kernel, a, guard, a.reps, a.timeout)
            except Exception as error:  # one broken document never costs the release its entry
                left.append(name)
                lost.append(f"{name}: not measured: {error!r}")
                continue
            best = min(rs, key=lambda r: r["cpu"])
            del best["_items"]
            r = {"doc": str(a.names.get(doc, doc)), "kernel": kernel, **best, **({"spread": s} if (s := spread(rs)) else {})}
            print(json.dumps(r), file=sys.stderr, flush=True)
            runs.append(r)
            lost += problems
            write(partial=True)
    if left:
        lost.append(f"{len(left)} runs are not in this entry")
    # the baseline skips this version, so the partial entry in it changes nothing
    lost += regressions(Path(a.baseline), a.version, runs, a.scenario)
    write()
    print(f"wrote {data}", file=sys.stderr)
    if lost and os.environ.get("GITHUB_ACTIONS"):
        # the release is out: a red run would only send mail
        print("::warning title=Slower than the last release::" + "%0A".join(lost))
    elif lost:
        sys.exit("REGRESSION against the last benchmarked version:\n  " + "\n  ".join(lost))


class Server:
    """`satex lsp` on pipes in a document's folder: framed JSON-RPC out, each message in with its arrival time."""

    def __init__(self, slot, doc, args):
        import queue, threading
        env = {**os.environ, "SATEX_NO_SETUP": "1", "SATEX_CACHE": str(slot.cache), "LC_ALL": "C"}
        self.root, self.got, self.versions, self.texts = doc.parent, queue.Queue(), {}, {}
        self.child = subprocess.Popen([str(slot.satex), *args, *slot.extra, "lsp"], cwd=doc.parent, env=env,
                                      stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
        threading.Thread(target=self.read, daemon=True).start()
        self.send("initialize", {"processId": os.getpid(), "rootUri": doc.parent.as_uri(), "capabilities": {}}, 0)
        self.send("initialized", {})

    def read(self):
        out = self.child.stdout
        while True:
            length = None
            while (line := out.readline()) not in (b"\r\n", b""):
                if line.lower().startswith(b"content-length:"):
                    length = int(line.split(b":")[1])
            if length is None:
                return self.got.put(None)
            self.got.put((time.perf_counter(), json.loads(out.read(length))))

    def send(self, method, params, request=None):
        body = json.dumps({"jsonrpc": "2.0", "method": method, "params": params, **({} if request is None else {"id": request})}).encode()
        self.child.stdin.write(b"Content-Length: %d\r\n\r\n" % len(body) + body)
        self.child.stdin.flush()
        return time.perf_counter()

    def open(self, file):
        self.texts[file], self.versions[file] = (self.root / file).read_text(errors="replace"), 1
        doc = {"uri": (self.root / file).as_uri(), "languageId": "latex", "version": 1, "text": self.texts[file]}
        return self.send("textDocument/didOpen", {"textDocument": doc})

    def insert(self, file, line, column, text):
        self.versions[file] += 1
        at = {"line": line, "character": column}
        return self.send("textDocument/didChange", {"textDocument": {"uri": (self.root / file).as_uri(), "version": self.versions[file]},
                                                    "contentChanges": [{"range": {"start": at, "end": at}, "text": text}]})

    def rest(self, since, timeout, quiet=1.0):
        """Waits until the server rests (its status empty, or hovers computed ahead) and `quiet` seconds pass.
        Returns the seconds from `since` to the first and the last findings, and the steps its runs took."""
        import queue
        first = last = None
        idle, heard, steps = False, time.perf_counter(), 0
        while time.perf_counter() - since < timeout:
            try:
                message = self.got.get(timeout=0.05)
            except queue.Empty:
                if idle and first is not None and time.perf_counter() - heard >= quiet:
                    return first, last, steps
                continue
            if message is None:
                break
            at, m = message
            method, params = m.get("method"), m.get("params") or {}
            if "id" in m and method:
                self.send_answer(m["id"])
            elif method == "satex/status":
                ahead = params.get("phase") == "probe"
                if ahead and idle:
                    continue
                idle = ahead or not params.get("text")
            elif method == "textDocument/publishDiagnostics":
                first, last = first if first is not None else at - since, at - since
            elif method == "satex/runInfo":
                steps += params.get("ranSteps") or 0
            heard = time.perf_counter()
        return first, last, steps

    def send_answer(self, request):
        body = json.dumps({"jsonrpc": "2.0", "id": request, "result": None}).encode()
        self.child.stdin.write(b"Content-Length: %d\r\n\r\n" % len(body) + body)
        self.child.stdin.flush()

    def end(self):
        self.child.kill()
        self.child.wait()


def prose(doc):
    """The prose lines of the document in reading order, as (file, line from 0, column of a space between words):
    lines of 200 characters and more that begin with a letter, in the main file and the files it names."""
    found, seen = [], set()

    def walk(file):
        path = doc.parent / file
        if file in seen or not path.exists():
            return
        seen.add(file)
        for n, line in enumerate(path.read_text(errors="replace").split("\n")):
            for name in re.findall(r"\\(?:include|input)\{([^}]+)\}", line):
                walk(name if name.endswith(".tex") else name + ".tex")
            if len(line) >= 200 and line[:1].isalpha() and " " in line and line.isascii():
                found.append((file, n, line.index(", ") + 1 if ", " in line else line.index(" ")))

    walk(doc.name)
    return found


def percentile(values, q):
    values = sorted(values)
    k = (len(values) - 1) * q
    return values[int(k)] + (values[min(int(k) + 1, len(values) - 1)] - values[int(k)]) * (k - int(k))


def latency(a, docs, guard):
    """The --latency table: per document and place the waits after a typed word, and whether they grow."""
    slot = Slot("latency", a.satex, Path(a.work))
    slot.cache.mkdir(parents=True, exist_ok=True)
    rows, failed = [], []
    for doc, _ in docs:
        name, lines = a.names.get(doc, str(doc)), prose(doc)
        if not lines:
            print(f"skipped, no prose line: {name}", file=sys.stderr)
            continue
        guard.quiet()
        server = Server(slot, slot.copy(doc), [*CLOCK, *a.args])
        opened = server.rest(server.open(doc.name), a.timeout * 8)
        entry = {"doc": name, "open": opened[1], "places": {}}
        for place, share in (("start", 0.05), ("middle", 0.5), ("end", 0.95)):
            file, line, column = lines[int(len(lines) * share)]
            if file not in server.texts:
                server.rest(server.open(file), a.timeout * 8)
            samples = []
            for n in range(a.warmup + a.edits):
                word = f" w{place[0]}{n}"
                first, last, steps = server.rest(server.insert(file, line, column, word), a.timeout)
                if first is None:
                    failed.append(f"{name}: no findings {a.timeout} s after an edit at the {place}")
                    break
                if n >= a.warmup:
                    samples.append((first, last, steps))
            if samples:
                of = lambda i: [s[i] for s in samples]
                entry["places"][place] = {key: {"median": round(statistics.median(of(i)), 4), "p5": round(percentile(of(i), 0.05), 4), "p95": round(percentile(of(i), 0.95), 4)}
                                          for i, key in enumerate(("first", "final", "steps"))}
        server.end()
        places = entry["places"]
        if "start" in places and "end" in places:
            entry["growth"] = {key: round(places["end"][key]["median"] / max(places["start"][key]["median"], 1e-9), 2) for key in ("final", "steps")}
        rows.append(entry)
        for place, p in places.items():
            shown = "  ".join(f"{key} {p[key]['median']:.3f} ({p[key]['p5']:.3f}..{p[key]['p95']:.3f}) s" for key in ("first", "final"))
            print(f"{name:28} {place:6}  {shown}  steps {p['steps']['median']:.0f}")
        if "growth" in entry:
            print(f"{name:28} end/start  final x{entry['growth']['final']}  steps x{entry['growth']['steps']}")
    # the same generated document in several sizes: the middle of the largest against the middle of the smallest
    sized = sorted((int(r["doc"].rpartition("-")[2]), r) for r in rows if r["doc"].startswith("gen:") and "middle" in r["places"])
    if len(sized) > 1:
        (small, least), (big, most) = sized[0], sized[-1]
        by = {key: round(most["places"]["middle"][key]["median"] / max(least["places"]["middle"][key]["median"], 1e-9), 2) for key in ("final", "steps")}
        print(f"{big} pages against {small}: final x{by['final']}  steps x{by['steps']}")
        rows.append({"doc": f"sizes {small}..{big}", "growth": by})
    out = Path(a.json or Path(a.work) / f"latency-{time.strftime('%Y%m%d-%H%M%S')}.json")
    out.write_text(json.dumps({"date": a.date, "satex": slot.digest, "load": guard.seen, "edits": a.edits, "rows": rows}, indent=1))
    print(f"written: {out}")
    if a.growth:
        failed += [f"{r['doc']}: steps grow x{r['growth']['steps']}, over --growth {a.growth:g}" for r in rows if r.get("growth", {}).get("steps", 0) > a.growth]
    if failed:
        sys.exit("LATENCY:\n  " + "\n  ".join(failed))


def documents(a):
    """The documents with the kernels each skips; a generated one is written under --work first."""
    lists = [a.docs or ("benches/ab.txt" if a.ab else "benches/docs.txt")] + (["benches/local.txt"] if a.local else [])
    if a.latency and not a.doc and not a.docs:
        a.doc = ["gen:mixed-10", "gen:mixed-100", "gen:mixed-300"]
    lines = [[d] for d in a.doc] or [l.split() for f in lists if Path(f).exists() for l in Path(f).read_text().splitlines() if l.strip() and not l.startswith("#")]
    docs, a.names = [], {}
    for name, *flags in lines:
        doc = Path(name)
        if name.startswith("gen:"):
            sys.path.insert(0, str(ROOT / "benches" / "speed"))
            import gen
            kind, _, size = name[4:].partition("-")
            doc = Path(a.work) / "gen" / name[4:] / "main.tex"
            doc.parent.mkdir(parents=True, exist_ok=True)
            made = getattr(gen, kind)(int(size), "report") if kind == "mixed" else getattr(gen, kind)(int(size))
            for file, text in (made if isinstance(made, dict) else {"main.tex": made}).items():
                (doc.parent / file).write_text(text)
        if doc.exists():
            a.names[doc.resolve()] = name
            docs.append((doc.resolve(), {k[1:] for k in flags if k.startswith("-")}))
        else:
            print(f"skipped, not found: {name}", file=sys.stderr)
    return docs


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("doc", nargs="*", help="documents instead of the --docs list")
    ap.add_argument("--satex", default="target/release/satex")
    ap.add_argument("--build", action="store_true", help="cargo build --release --bin satex first")
    ap.add_argument("--merge", help="fold the entries of this file into --data and stop")
    ap.add_argument("--ab", nargs=2, metavar=("OLD", "NEW"), help="compare two binaries")
    ap.add_argument("--latency", action="store_true", help="the wait after a keystroke in satex lsp")
    ap.add_argument("--edits", type=int, default=30, help="--latency: measured edits per place")
    ap.add_argument("--warmup", type=int, default=5, help="--latency: unmeasured edits per place first")
    ap.add_argument("--growth", type=float, default=0, help="--latency: fail where the steps of an edit grow by more than this factor. 0: only shown")
    ap.add_argument("--pairs", type=int, default=9, help="--ab: measured pairs per document")
    ap.add_argument("--reps", type=int, default=1, help="release: measured runs per document, the least CPU time counts")
    ap.add_argument("--scenario", choices=list(SCENARIOS), default="build")
    ap.add_argument("--allow", default="", help="--ab: steps,runs when the change means to change them")
    ap.add_argument("--min-effect", type=float, default=1.0, help="--ab: percent a change needs to count")
    ap.add_argument("--max-ratio", type=float, default=0, help="--ab: fail where NEW needs more than this many times OLD's work, whatever either finds")
    ap.add_argument("--serial", action="store_true", help="--ab: a pair's runs one after the other")
    ap.add_argument("--args", default="", help="more satex arguments for every run, in one string")
    ap.add_argument("--args-new", default="", help="--ab: more satex arguments for NEW only")
    ap.add_argument("--fresh", action="store_true", help="--ab: empty both cache folders first")
    ap.add_argument("--prime", type=int, default=8, help="the most unmeasured runs that warm the caches")
    ap.add_argument("--max-load", type=float, default=0.75 * os.cpu_count(), help="default: 3/4 of the cores")
    ap.add_argument("--on-load", choices=["wait", "warn", "refuse"], default="wait")
    ap.add_argument("--load-wait", type=float, default=120, help="seconds --on-load wait waits")
    ap.add_argument("--work", default="target/bench", help="caches, document copies, --ab results")
    ap.add_argument("--json", help="--ab: where the runs go (default: --work/ab-TIME.json)")
    ap.add_argument("--local", action="store_true", help="also the documents of benches/local.txt")
    ap.add_argument("--version", default=None)
    ap.add_argument("--date", default=time.strftime("%Y-%m-%d"))
    ap.add_argument("--commit", default=None)
    ap.add_argument("--docs", default=None)
    ap.add_argument("--data", default="doc/site/bench/data.json")
    ap.add_argument("--baseline", default="doc/site/bench/data.json", help="the entries to compare with")
    ap.add_argument("--kernels", nargs="*", default=None, help="default: all, with --ab pdftex")
    ap.add_argument("--timeout", type=int, default=120, help="seconds a measured run may take (a priming run: 8 times)")
    a = ap.parse_args()
    if a.merge:
        return merge(Path(a.data), json.loads(Path(a.merge).read_text()))
    if a.build:
        subprocess.run(["cargo", "build", "--locked", "--release", "--bin", "satex"], check=True)
    a.args, a.args_new, a.allow = a.args.split(), a.args_new.split(), set(a.allow.replace(",", " ").split())
    a.kernels = a.kernels or (["pdftex"] if a.ab else KERNELS)
    a.work = str(Path(a.work).resolve())
    guard = Guard(a)
    guard.quiet()
    (latency if a.latency else ab if a.ab else release)(a, documents(a), guard)


if __name__ == "__main__":
    main()
