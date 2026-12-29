"""How well each file works with tagged PDF, as the LaTeX Project's list in the installed TeX says it, read by satex."""

import json
import re
import subprocess

LIST = "latex-tagging-status.ltx"
KNOWN = "\\t@status@"
# the list's numbers that say something, as CTAN's topics: 0 is unchecked
TOPIC = {4: "tagged-pdf", 3: "tagged-pdf-partially", 2: "tagged-pdf-incompatible", 1: "tagged-pdf-incompatible"}


def statuses(satex, work):
    """`{file: number}`, empty where this TeX has no list."""

    def ask(body, query):
        at = work / "tagging-status.tex"
        text = f"\\documentclass{{article}}\n\\input{{{LIST}}}\n\\begin{{document}}\n{body}\\end{{document}}\n"
        at.write_text(text, encoding="utf-8")
        got = subprocess.run(
            [str(satex), "--format", "json", "query", query, "-f", str(at)],
            capture_output=True,
            text=True,
            cwd=work,
            check=False,
        )
        return json.loads(got.stdout) if got.returncode == 0 else []

    names = sorted({r["name"][len(KNOWN) :] for r in ask("x\n", "definitions") if r["name"].startswith(KNOWN)})
    # by their places: a name may hold an underscore
    lines = (f"[{i}=\\number\\csname t@status@{n}\\endcsname]\n\n" for i, n in enumerate(names))
    said = " ".join(str(r) for r in ask("".join(lines), "typeset")) if names else ""
    return {names[int(i)]: int(number) for i, number in re.findall(r"\[(\d+)=(\d)\]", said)}


def topic(name, files, known):
    """The topic of a package: what the list says of the file it is named for, else of all it lists."""
    own = next((known[f] for f in (f"{name}.sty", f"{name}.cls") if TOPIC.get(known.get(f))), None)
    of = {TOPIC[n] for f in files if (n := known.get(f)) in TOPIC}
    return TOPIC[own] if own else of.pop() if len(of) == 1 else "tagged-pdf-partially" if of else None


def told(releases, entries, known, files_of):
    """Adds the topic to the packages about which CTAN says nothing. Gives how many."""
    count, silent = 0, lambda topics: not any(t.startswith("tagged-pdf") for t in topics)
    for name in set().union(*releases.values()):
        package = next(releases[y][name] for y in sorted(releases, reverse=True) if name in releases[y])
        topics = package.get("topics", "").split()
        if silent(topics) and (new := topic(name, files_of(package), known)):
            package["topics"] = " ".join((*topics, new))
            count += 1
    for name, entry in (entries or {}).items():
        topics = entry.get("topics") or []
        topics = topics if isinstance(topics, list) else [topics]
        if silent(topics) and (new := topic(name, (), known)):
            entry["topics"] = [*topics, new]
            count += 1
    return count
