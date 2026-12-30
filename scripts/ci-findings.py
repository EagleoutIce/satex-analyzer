#!/usr/bin/env python3
"""Every fault of a workflow run in one list: read from the logs of all its ended jobs, those too that a
`continue-on-error` shows as green.

    scripts/ci-findings.py [RUN]            RUN: an id, default $GITHUB_RUN_ID, else the newest failed run of main
    scripts/ci-findings.py --log FILE...    the same of logs on disk

On GitHub it writes the list as the run's summary, and the first ones as annotations. It never fails itself: the jobs do.
Needs `actions: read` ($GH_TOKEN, else the one of `gh`).
"""

import argparse
import concurrent.futures
import json
import os
import re
import subprocess
import time
import urllib.error
import urllib.request
from pathlib import Path

API = os.environ.get("GITHUB_API_URL", "https://api.github.com")
ANNOTATED = 40  # GitHub shows few more
STAMP = re.compile(r"^\ufeff?\d{4}-\d\d-\d\dT[\d:.]+Z ?")
COLOR = re.compile(r"\x1b\[[0-9;]*[A-Za-z]")


def after(lines, i, stop, most):
    """The lines that follow `i` up to one `stop` matches: what a fault says about itself."""
    out = []
    for line in lines[i + 1 : i + 1 + 60]:
        if re.search(stop, line) or len(out) == most:
            break
        if line.strip():
            out.append(line.strip())
    return out


def rust(lines):
    """Tests that failed, with their panic; a binary that died."""
    said = {}
    for i, line in enumerate(lines):
        if m := re.match(r"---- (\S+) stdout ----", line):
            text = after(lines, i, r"^---- |^failures:|^test result|^note: ", 7)
            said[m[1]] = [t for t in text if not re.match(r"thread '.*panicked at", t)] or text
            at = next((re.search(r"panicked at (\S+?:\d+)", t) for t in text if "panicked at" in t), None)
            said[m[1]] = ([at[1]] if at else []) + said[m[1]]
    known = {n for line in lines if line.startswith("known red: ") for n in line[11:].split()}
    for line in lines:
        if (m := re.match(r"test (\S+)(?: - should panic)? \.\.\. FAILED", line)) and m[1] not in known:
            yield f"test {m[1]}", said.get(m[1], [])
        elif re.search(r"has overflowed its stack|\(signal: \d+|memory allocation of \d+ bytes failed|test binary did not finish", line):
            yield "the test binary died", [line.strip()]


def compiler(lines):
    """rustc, clippy, rustdoc."""
    for i, line in enumerate(lines):
        if re.match(r"error(\[E\d+\])?: ", line) and not re.search(r"aborting due|could not (compile|document)|test failed, to rerun|\d+ targets? failed|\$HOME|home directory", line):
            at = next((t for t in after(lines, i, r"^error", 6) if t.startswith("--> ")), "")
            yield line.strip(), [at[4:]] if at else []


def browser(lines):
    """The scenarios (doc/site/e2e) and the site's own tests: `FAIL name`, then indented why."""
    for i, line in enumerate(lines):
        if m := re.match(r"FAIL\s+(.+?)(?: [\d.]+ s)?$", line):
            why = []
            for t in lines[i + 1 : i + 12]:
                if not t.startswith("  "):
                    break
                if t.strip() and not t.strip().startswith("(perf:"):
                    why.append(t.strip())
            yield m[1].strip(), why


def python(lines):
    """unittest."""
    for i, line in enumerate(lines):
        if m := re.match(r"(?:FAIL|ERROR): (test\w+ \(.+\))", line):
            text = after(lines, i, r"^={20,}|^Ran \d+ tests?", 60)
            last = [t for t in text if re.match(r"\w*(Error|Exception|Exit)\b", t)]
            at = [t for t in text if t.startswith('File "')]
            yield m[1], last[:1] + at[-1:]


def scripts(lines):
    """What satex's own checks print, a fault a line."""
    said = [
        r"no test in the gate: .+",
        r"covered or gone, drop it from .+",
        r"known red passes now, drop it from .+",
        r".*: nothing of \d{4}.*",
        r".* (?:is|are) (?:out of date|not up to date).*",
        r"compiled twice.+",
        r"\S+\.(?:rs|py|mjs|js|yml|sh|md)(?::\d+)+: .+",
    ]
    for line in lines:
        if any(re.fullmatch(p, line.strip()) for p in said):
            yield line.strip(), []


def annotations(lines):
    for line in lines:
        if (m := re.match(r"##\[error\](.+)", line)) and not re.match(r"Process completed with exit code|The operation was canceled", m[1]):
            yield m[1].strip(), []


READERS = [rust, compiler, browser, python, scripts, annotations]


def faults(log, failed):
    """(what, why) of each fault in a job's log. One a `failed` job says nothing known about shows the end of the step that failed."""
    lines = [COLOR.sub("", STAMP.sub("", line)).rstrip() for line in log.splitlines()]
    # the commands a step runs are printed in its group: no output
    shown, group = [], False
    for line in lines:
        group = line.startswith("##[group]") or group and not line.startswith("##[endgroup]")
        if not group:
            shown.append(line)
    found, seen = [], set()
    for read in READERS:
        for what, why in read(shown):
            if what not in seen:
                seen.add(what)
                found.append((what, why))
    if failed and not found:
        end = next((i for i, line in enumerate(shown) if line.startswith("##[error]")), len(shown))
        found.append(("failed, and no known form of a fault is in its log", [t for t in shown[max(0, end - 15) : end] if t.strip()]))
    return found


class Keep(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *args):  # the signed address of a log refuses the token
        return None


def get(path, token):
    """An answer of GitHub's API, tried three times."""
    for wait in (2, 5, None):
        try:
            ask = urllib.request.Request(f"{API}/{path}", headers={"Authorization": f"Bearer {token}", "Accept": "application/vnd.github+json"})
            return urllib.request.build_opener(Keep).open(ask, timeout=60).read()
        except urllib.error.HTTPError as e:
            if e.code == 302:
                return urllib.request.urlopen(e.headers["Location"], timeout=300).read()
            fault = e
        except OSError as e:
            fault = e
        if wait:
            time.sleep(wait)
    raise fault


def jobs_of(run, repo, token):
    """(name, conclusion, log) of each ended job. A log that cannot be read is a fault of its own."""
    jobs, page = [], 1
    while listed := json.loads(get(f"repos/{repo}/actions/runs/{run}/jobs?per_page=100&page={page}", token))["jobs"]:
        jobs += listed
        page += 1
    ended = [j for j in jobs if j["status"] == "completed" and j["conclusion"] not in ("skipped", "cancelled")]

    def log(job):
        try:
            return get(f"repos/{repo}/actions/jobs/{job['id']}/logs", token).decode(errors="replace")
        except OSError as e:
            return f"##[error]its log cannot be read: {e}"

    with concurrent.futures.ThreadPoolExecutor(8) as pool:
        return [(j["name"], j["conclusion"], text) for j, text in zip(ended, pool.map(log, ended))]


def gh(*args):
    return subprocess.run(["gh", *args], capture_output=True, text=True, check=True).stdout.strip()


def report(found):
    """Markdown: a table of the jobs, then each fault."""
    many = sum(len(f) for _, _, f in found)
    if not many:
        return "No fault in any job.\n"
    out = [f"## {many} fault{'s' * (many > 1)} in {len(found)} job{'s' * (len(found) > 1)}", "", "| job | ended | faults |", "|---|---|---|"]
    out += [f"| {name} | {'green, yet' if end == 'success' else end} | {len(f)} |" for name, end, f in found]
    for name, _, listed in found:
        out += ["", f"### {name}", ""]
        for what, why in listed:
            out.append(f"- **{what[:300].replace('*', chr(92) + '*')}**")
            out += [f"  `{t[:400].replace('`', chr(39))}`  " for t in why[:15]]
    return "\n".join(out) + "\n"


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("run", nargs="?", default=os.environ.get("GITHUB_RUN_ID"))
    ap.add_argument("--log", nargs="+", type=Path, help="logs on disk instead of a run")
    ap.add_argument("--repo", default=os.environ.get("GITHUB_REPOSITORY"))
    args = ap.parse_args()
    if args.log:
        jobs = [(p.stem, "failure", p.read_text(errors="replace")) for p in args.log]
    else:
        repo = args.repo or gh("repo", "view", "--json", "nameWithOwner", "--jq", ".nameWithOwner")
        run = args.run or gh("run", "list", "-R", repo, "-b", "main", "-s", "failure", "-L", "1", "--json", "databaseId", "--jq", ".[0].databaseId")
        jobs = jobs_of(run, repo, os.environ.get("GH_TOKEN") or gh("auth", "token"))
    found = [(name, end, f) for name, end, log in jobs if (f := faults(log, end not in ("success", None)))]
    found.sort(key=lambda j: j[1] == "success")
    text = report(found)
    print(text)
    if summary := os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(summary, "a") as f:
            f.write(text[: 1000 * 1000])  # a summary holds 1 MiB
        clean = lambda s: s.replace("%", "%25").replace("\r", "").replace("\n", "%0A")
        listed = [(name, end, what, why) for name, end, f in found for what, why in f]
        for name, end, what, why in listed[:ANNOTATED]:
            kind = "warning" if end == "success" else "error"
            print(f"::{kind} title={clean(name).replace(',', '%2C').replace(':', '%3A')}::{clean(' | '.join([what, *why])[:600])}")


if __name__ == "__main__":
    main()
