#!/usr/bin/env python3
"""Links each entry under `## Unreleased` in CHANGELOG.md that has no commit yet to the commit its line came with, which
scripts/release.sh asks for. A line not committed yet stays as it is. Prints how many it linked and how many are left."""

import pathlib
import re
import subprocess

REPO = "https://github.com/EagleoutIce/satex-analyzer/commit/"
ENTRY = re.compile(r"^- `(feat|fix|perf)`")


def linked(blame):
    """The lines of `git blame --line-porcelain` output, the bare entries under Unreleased with a link, and both counts."""
    out, inside, done, left, commit = [], False, 0, 0, ""
    for line in blame.split("\n"):
        if head := re.match(r"^([0-9a-f]{40}) \d+ \d+", line):
            commit = head[1]
        if not line.startswith("\t"):
            continue
        text = line[1:]
        if text.startswith("## "):
            inside = text == "## Unreleased"
        if inside and ENTRY.match(text) and "/commit/" not in text:
            if set(commit) == {"0"}:
                left += 1
            else:
                text, done = f"{text.rstrip()} [`{commit[:7]}`]({REPO}{commit[:7]})", done + 1
        out.append(text)
    return out, done, left


if __name__ == "__main__":
    file = pathlib.Path(__file__).resolve().parent.parent / "CHANGELOG.md"
    blame = subprocess.run(["git", "blame", "--line-porcelain", file.name], cwd=file.parent, capture_output=True, text=True, check=True)
    lines, done, left = linked(blame.stdout)
    file.write_text("\n".join(lines) + "\n")
    print(f"{done} linked, {left} not committed yet")
