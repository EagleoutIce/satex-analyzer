#!/usr/bin/env python3
"""The tests that most likely notice a change, by facts: git history, the changed text, recorded coverage.

  likely.py pick BASE TIMES [MAP]       BASE: a commit, or the folder of a pristine copy. TIMES: `seconds test`
        lines. MAP: a recorded map, where there is one. Reads the names of all tests, an empty line and the
        changed files. Prints the tests, the most likely one per second first, until SECONDS_OF_TESTS (2400) of tests
        are chosen, then `unknown<TAB>file` for each file that no commit and no recorded test knows.
  likely.py record BINARIES TESTS MAP   Runs each test alone and stores which functions it runs. BINARIES: built
        with -C instrument-coverage, the integration binary first, then the programs it starts. TESTS: a file
        of names. JOBS (4) at once.

How likely a test notices the change:
  * its module's share of the commits that changed the same file,
  * times the rare words of its name that the change contains,
  * with a map: times how rare it is to run the changed function (`file:name`), next to nothing for a test
    that runs none of them. Most tests run the interpreter's hot path, which says little about each.
"""
import collections
import concurrent.futures
import hashlib
import itertools
import lzma
import math
import os
import pathlib
import re
import struct
import subprocess
import sys
import tempfile


RECORD = 72  # bytes of one function's record in a raw profile


class Binary:
    """The functions of this repository in one instrumented binary, and where a raw profile counts them."""

    def __init__(self, path, root):
        self.where = {}
        with tempfile.TemporaryDirectory() as tmp:
            raw = pathlib.Path(tmp, "p.profraw")
            subprocess.run([path, "--version"], env=os.environ | {"LLVM_PROFILE_FILE": str(raw)}, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            data = raw.read_bytes()
            subprocess.run(["llvm-profdata", "merge", raw, "-o", tmp + "/p.profdata"], check=True)
            lcov = subprocess.run(["llvm-cov", "export", "--format=lcov", "-instr-profile", tmp + "/p.profdata", path], check=True, capture_output=True, text=True).stdout
        source, lines, names = "", [], {}
        for line in lcov.splitlines():
            if line.startswith("SF:"):
                source = os.path.relpath(line[3:], root)
                lines = pathlib.Path(line[3:]).read_text().splitlines() if not source.startswith("..") else []
            elif line.startswith("FN:") and lines:
                at, symbol = line[3:].split(",", 1)
                name = enclosing(lines, int(at.split(",")[0]) - 1)
                names[int.from_bytes(hashlib.md5(symbol.encode()).digest()[:8], "little")] = f"{source}:{name}"
        self.records = data[24:32]
        for at, end, ref in counters(data):
            if ref in names:
                self.where[at, end] = names[ref]

    def ran(self, data):
        return {name for (at, end), name in self.where.items() if data[at:end].strip(b"\0")}


def counters(data):
    """(start, end, name's hash) of each function's counters in a raw profile (compiler-rt's InstrProfData.inc)."""
    head = struct.unpack("<19Q", data[:152])
    if head[1] & 0xFF != 11:
        sys.exit(f"covmap: this LLVM writes raw profiles of version {head[1] & 0xFF}, 11 is known here")
    ids, records, pad, delta = head[2], head[3], head[4], head[13]
    start = 152 + ids
    first = start + records * RECORD + pad
    for i in range(records):
        ref, _, rel = struct.unpack_from("<3Q", data, start + i * RECORD)
        count = struct.unpack_from("<I", data, start + i * RECORD + 56)[0]
        at = first + ((rel - delta + i * RECORD) & 0xFFFFFFFFFFFFFFFF)
        yield at, at + 8 * count, ref


FN = re.compile(r"^(\s*)(?:pub(?:\([^)]*\))?\s+)?(?:(?:const|async|unsafe|extern(?:\s+\"[^\"]*\")?)\s+)*fn\s+(\w+)")


def enclosing(lines, at):
    """The name of the function around line `at` (0-based), "" outside of any: the nearest `fn` above with less
    indentation than what follows it (the repository is formatted by rustfmt)."""
    for i in range(min(at, len(lines) - 1), -1, -1):
        if (m := FN.match(lines[i])) and (i == at or not closed(lines, i, at, m[1])):
            return m[2]
    return ""


def closed(lines, fn, at, indent):
    return any(line.startswith(indent + "}") or (line.startswith(indent + "fn ") and i > fn) for i, line in enumerate(lines[fn + 1 : at], fn + 1))


def record(binaries, tests, out):
    """Runs each test alone and stores which functions ran, in the test's process and in those it started."""
    root = os.getcwd()
    known = [Binary(os.path.abspath(b), root) for b in binaries]
    def one(test):
        with tempfile.TemporaryDirectory(dir=os.environ.get("TMPDIR")) as tmp:
            env = os.environ | {"LLVM_PROFILE_FILE": f"{tmp}/%p-%m.profraw"}
            try:
                done = subprocess.run([binaries[0], "--exact", "--test-threads", "1", test], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=600)
            except subprocess.TimeoutExpired:
                return test, None
            ran = set()
            for raw in pathlib.Path(tmp).glob("*.profraw"):
                data = raw.read_bytes()
                # The records name the binary: two binaries differ in how many functions they hold.
                binary = next((b for b in known if data[24:32] == b.records), None)
                if binary:
                    ran |= binary.ran(data)
            return test, ran if done.returncode == 0 or ran else None

    ran = collections.defaultdict(set)
    recorded = []
    with concurrent.futures.ThreadPoolExecutor(int(os.environ.get("JOBS", 4))) as pool:
        for test, functions in pool.map(one, tests):
            if functions is None:
                print(f"covmap: nothing recorded for {test}", file=sys.stderr)
                continue
            for f in functions:
                ran[f].add(len(recorded))
            recorded.append(test)
    write(out, recorded, ran)


def write(out, tests, ran):
    """One line of tests, then a line for every set of tests: its functions and, as differences, the tests' numbers."""
    groups = collections.defaultdict(list)
    for f, numbers in ran.items():
        groups[frozenset(numbers)].append(f)
    lines = [" ".join(tests)]
    for numbers, functions in groups.items():
        inside = len(numbers) * 2 <= len(tests)
        listed = sorted(numbers if inside else set(range(len(tests))) - numbers)
        steps = [b - a for a, b in zip([0, *listed], listed)]
        lines.append(" ".join(sorted(functions)) + "\t" + ("" if inside else "!") + ",".join(map(str, steps)))
    lines[1:] = sorted(lines[1:])
    with lzma.open(out, "wt") as file:
        file.write("\n".join(lines) + "\n")
    print(f"{out}: {len(tests)} tests, {len(ran)} functions, {len(groups)} sets, {os.path.getsize(out) >> 10} KiB")


def read(path):
    """The recorded tests, and function -> the numbers of the tests that run it."""
    with lzma.open(path, "rt") as file:
        tests = file.readline().split()
        ran = {}
        for line in file:
            functions, listed = line.rstrip("\n").split("\t")
            numbers = set(itertools.accumulate(int(n) for n in listed.lstrip("!").split(",") if n))
            if listed.startswith("!"):
                numbers = set(range(len(tests))) - numbers
            for f in functions.split(" "):
                ran[f] = numbers
    return tests, ran




HUNK = re.compile(r"^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@", re.M)


WORD = re.compile(r"[a-z]{3,}")


def change(base, name):
    """The functions the change of a file touches, by both its versions ("": outside of any), and its words."""
    if os.path.isdir(base):
        there = os.path.join(base, name)
        diff = ["--no-index", *(f if os.path.isfile(f) else "/dev/null" for f in (there, name))]
        old = lines_of(there)
    else:
        diff = [base, "--", name]
        old = git("show", f"{base}:{name}").splitlines()
    new, names = lines_of(name), set()
    text = git("diff", "-U0", "--no-ext-diff", *diff)
    if not text and not old:  # not in git yet
        text = f"@@ -0,0 +1,{len(new)} @@\n+" + "\n+".join(new)
    for a, n, c, m in HUNK.findall(text):
        for lines, at, count in ((old, int(a), int(n or 1)), (new, int(c), int(m or 1))):
            for i in range(at - 1, at - 1 + count):
                if lines[i].strip() and not lines[i].lstrip().startswith(("//", "#[")):
                    names.add(enclosing(lines, i))
    return names, words("\n".join(line for line in text.splitlines() if line[:1] in "+-@"))


def words(text):
    return set(WORD.findall(re.sub(r"([a-z])([A-Z])", r"\1_\2", text).lower()))


def git(*args):
    return subprocess.run(["git", *args], capture_output=True, text=True, errors="replace").stdout


def lines_of(name):
    return pathlib.Path(name).read_text(errors="replace").splitlines() if os.path.isfile(name) else []


def place(file):
    """A file's name over the split into crates: `crates/core/src/x.rs` was `src/x.rs`."""
    return re.sub(r"^crates/\w+/", "", file)


def module_of(file):
    m = re.match(r"tests/(?:it/)?(\w+)(?:\.rs$|/.*\.rs$)", file)
    return m and m[1]


def shares(files, modules, before):
    """Each test module's share of the commits that changed one of `files`, and the files no commit changed."""
    files, seen, both, overall, commits = {place(f): f for f in files}, collections.Counter(), collections.Counter(), collections.Counter(), 1
    for commit in git("log", "--format=%x01", "--name-only", "-n", "3000", before).split("\x01"):
        names = commit.split()
        tests = {m for n in names if (m := module_of(n))}
        # A commit over everything says nothing.
        if not tests or len(names) > 60:
            continue
        commits += 1
        overall.update(tests)
        for f in files.keys() & {place(n) for n in names}:
            seen[f] += 1
            both.update((f, m) for m in tests)
    share = {m: 0.001 + 0.3 * overall[m] / commits for m in modules}
    for (f, m), n in both.items():
        if m in share:
            # Two commits' worth of the average: one common commit is no rule.
            share[m] = max(share[m], (n + 2 * overall[m] / commits) / (seen[f] + 2))
    return share, [name for f, name in files.items() if not seen[f]]


def pick(base, seconds, coverage, tests, changed, before="HEAD", most=2400):
    """The chosen tests in order, and the files nothing is known about."""
    modules = collections.defaultdict(list)
    for t in tests:
        modules[t.split("::")[0]].append(t)
    first, whole, text, touched, helpers = set(), set(), set(), {}, []
    for f in changed:
        names, said = change(base, f)
        if module_of(f):
            path = re.sub(r"^tests/(it/)?|\.rs$", "", f).replace("/", "::") + "::"
            own = {t for t in tests if t.startswith(path)}
            hit = {t for t in own if names & set(t.split("::"))}
            first |= hit
            # A changed helper: any test of the module, or of the suite.
            if names - {part for t in hit for part in t.split("::")}:
                whole.add(module_of(f)) if own else helpers.append(f)
        else:
            text |= said
            touched[f] = names
    share, unknown = shares(touched, modules, before)
    share.update((m, 1) for m in whole)
    unknown += helpers
    named = {t: words(t) for t in tests}
    common = collections.Counter(w for said in named.values() for w in said)
    alike = {t: 1 + sum(math.log(len(tests) / common[w]) for w in named[t] & text if common[w] <= len(tests) / 20) for t in tests}
    likely = {}
    for m, own in modules.items():
        total = sum(alike[t] for t in own)
        for t in own:
            likely[t] = share[m] * alike[t] * (1 / total + 1 / len(own)) / 2
    if coverage:
        recorded, ran = read(coverage)
        rare, by_file = collections.defaultdict(float), collections.defaultdict(set)
        for f, numbers in ran.items():
            by_file[f.rsplit(":", 1)[0]] |= numbers
        for f, names in touched.items():
            for name in names:
                # A new function, a type, a constant: whoever runs the file.
                numbers = ran.get(f"{f}:{name}") if name else None
                for n in numbers or by_file[f]:
                    rare[recorded[n]] = max(rare[recorded[n]], 1 + math.log(len(recorded) / len(numbers or by_file[f])))
        unknown = [f for f in unknown if not by_file[f]]
        # Only where every changed file was recorded does "runs none of it" mean anything.
        if touched and all(by_file[f] for f in touched):
            for t in {t for t in recorded if t.split("::")[0] not in whole} & likely.keys():
                likely[t] *= rare.get(t, 0.02)
    order = sorted(first) + sorted(likely.keys() - first, key=lambda t: -likely[t] / (seconds.get(t, 1) + 0.3))
    if not touched and not whole:
        return sorted(first), unknown
    total = itertools.accumulate(seconds.get(t, 1) for t in order)
    return [t for t, sum_ in zip(order, total) if t in first or sum_ <= most], unknown


if __name__ == "__main__":
    if sys.argv[1] == "record":
        record(sys.argv[2].split(), pathlib.Path(sys.argv[3]).read_text().split(), sys.argv[4])
    else:
        tests, _, files = sys.stdin.read().partition("\n\n")
        seconds = {t: float(s) for s, t in (line.split() for line in lines_of(sys.argv[3]))}
        chosen, unknown = pick(sys.argv[2], seconds, sys.argv[4] if len(sys.argv) > 4 else None, tests.split(), files.split(), most=float(os.environ.get("SECONDS_OF_TESTS", 2400)))
        print("\n".join([*chosen, *(f"unknown\t{f}" for f in unknown)]))
