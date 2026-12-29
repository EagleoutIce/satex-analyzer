"""How a file that no document loads by itself is loaded, and what a package asks for before it loads. Both are
asked of satex: no name of a package or a command is written here."""

import collections
import hashlib
import re
from pathlib import Path

from .running import RAISED
from .tree import STYLE, latex_reads

PROBE_NAME = re.compile(r"zzq([a-j]+)qzz")
UNDEFINED = re.compile(r"Undefined control sequence (\\[A-Za-z]+)")
# what LaTeX itself writes where a file refuses on purpose: `\PackageError`, `\ClassError`, `\NeedsTeXFormat`
REFUSAL = re.compile(r"(Fatal )?(Package|Class) \S+ Error:|LaTeX Error: This file needs ")
METADATA = "\\DocumentMetadata"
FEW = 8  # commands of one probe run


def one_argument(command):
    """Whether a command takes one mandatory argument, which may name a file."""
    return (command.get("args") or "").count("m") == 1 and not set(command["args"]) - set("msot")


def candidates(pages):
    """`{host: {(package, file)}}`: the files that load nowhere by their page, each with the packages that may read
    them: those that define the command it misses, and those its name begins with."""
    definers = collections.defaultdict(set)
    for name, page in pages.items():
        for c in page.get("cmds", ()):
            definers[c["n"]].add(name)
    out = collections.defaultdict(set)
    for name, page in pages.items():
        for file, about in (page.get("own") or {}).items():
            said = (about.get("engines") or {}).values()
            if not said or any(s == "ok" for s in said):
                continue
            stem = Path(file).stem.lower()
            hosts = {p for p in pages if len(p) > 2 and p != name and re.match(rf"{re.escape(p.lower())}[-_.]", stem)}
            hosts |= {h for s in said for m in UNDEFINED.findall(str(s)) for h in definers.get(m, ()) if h != name}
            for host in hosts:
                out[host].add((name, file))
    return out


def asked_for(records):
    """The file names a probe run looked for, with the number of the line that did."""
    for r in records.get("dependencies", ()):
        if r["status"] == "not-found":
            name = r["name"] if Path(r["name"]).suffix in (*STYLE, ".tex", ".def") else f"{r['name']}.sty"
            yield name
    for r in records.get("occurrences", ()):
        if r.get("kind") == "message":
            yield from re.findall(r"[\w.+-]*zzq[a-j]+qzz[\w.+-]*\.\w+", r["key"])


def patterns(runner, tree, host, commands, limit=60):
    """`[[command, prefix, suffix]]` of the file names `host`'s commands read for a name in their argument."""
    probe = lambda i: "zzq" + "".join("abcdefghij"[int(d)] for d in str(i)) + "qzz"
    lines = "".join(f"{{{c}{{{probe(i)}}}}}\n" for i, c in enumerate(commands))
    text = latex_reads(f"\\usepackage{{{host}}}\n{lines}")[1]
    # a runner writes a name once, so each set of commands has its own
    path = runner.written(tree, f"hosts-{host}-{hashlib.sha256(text.encode()).hexdigest()[:8]}", "latex2e", text)
    got, _, _ = runner.ask(tree, path, [{"type": "dependencies"}, {"type": "occurrences"}], limit=limit, more={})
    if got is None:  # one command of them does not end: each half by itself
        half = len(commands) // 2
        return [] if not half else [p for part in (commands[:half], commands[half:])
                                    for p in patterns(runner, tree, host, part, limit)]  # fmt: skip
    found = []
    for name in asked_for(got):
        if m := PROBE_NAME.search(name):
            number = int("".join(str("abcdefghij".index(c)) for c in m[1]))
            prefix, suffix = name[: m.start()], name[m.end() :]
            # a bare name is an ordinary load, which needs no host
            if number < len(commands) and prefix and [commands[number], prefix, suffix] not in found:
                found.append([commands[number], prefix, suffix])
    return found


def hosted(runner, tree, pages):
    """`{file name: preamble}` of the files of [`candidates`] that a command of their host asks for by name."""
    out = {}
    for host, files in sorted(candidates(pages).items()):
        commands = [c["n"] for c in pages[host].get("cmds", ()) if one_argument(c)]
        if not commands:
            continue
        # a few a run: one command can take what follows it
        read = [p for at in range(0, len(commands), FEW) for p in patterns(runner, tree, host, commands[at : at + FEW])]
        read.sort(key=lambda p: -len(p[1]))
        for _, file in sorted(files):
            for command, prefix, suffix in read:
                if file.startswith(prefix) and file.endswith(suffix) and len(file) > len(prefix + suffix):
                    out.setdefault(file, f"\\usepackage{{{host}}}\n{command}{{{file[len(prefix) : -len(suffix) or None]}}}")
                    break
    return out


def demand(errors):
    """The message of a load that refuses on purpose, "" for one that breaks."""
    message = errors[0][0] if errors else ""
    return message if REFUSAL.match(message) else ""


def document(path, options="", before=""):
    """A document that loads the style or class `path`."""
    stem, given = Path(path).stem, f"[{options}]" if options else ""
    if path.endswith(".cls"):
        head = f"{before}\\documentclass{given}{{{stem}}}"
    else:
        head = f"{before}\\documentclass{{article}}\n\\usepackage{given}{{{stem}}}"
    return f"{head}\n\\begin{{document}}\nx\n\\end{{document}}\n"


def met(runner, tree, path, message, limit):
    """A document that gives what `message` asks for, None where satex names nothing to give: `\\DocumentMetadata`,
    or one of the options satex finds the file to declare that the message names."""
    if METADATA in message:
        return document(path, before=f"{METADATA}{{}}\n")
    got, _, _ = runner.ask(tree, runner.start(tree, path), [{"type": "feature-model"}], limit=limit, probe=True)
    stem = Path(path).stem
    names = {r["feature"].split("/", 1)[-1] for r in (got or {}).get("feature-model", ()) if r.get("kind") == "option"
             and r.get("package") == stem}  # fmt: skip
    named = [w for w in re.findall(r"[\w-]+", message) if w in names]
    return document(path, options=named[0]) if named else None


def headed(preamble):
    """A `via` preamble with the class it stands in, which a library's loading does not name."""
    return preamble if "\\documentclass" in preamble else f"\\documentclass{{article}}\n{preamble}"


def preamble_of(text):
    """What stands before the body of a [`document`], as a page shows it."""
    return text.split("\n\\begin{document}")[0]
