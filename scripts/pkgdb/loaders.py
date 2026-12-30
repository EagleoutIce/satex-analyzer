"""How a file that no document loads by itself is loaded, and what a package asks for before it loads. Both are
asked of satex: no name of a package or a command is written here."""

import collections
import hashlib
import re
import shutil
import subprocess
import tempfile
from pathlib import Path

from .running import RAISED
from .schema import LATEX_OF
from .tree import STYLE, latex_reads

PROBE_NAME = re.compile(r"zzq([a-j]+)qzz")
UNDEFINED = re.compile(r"Undefined control sequence (\\[A-Za-z]+)")
TEX_ERROR = re.compile(r"^(! |[^:\n]+:\d+: )", re.M)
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
        # a page lists its styles and classes, its main file may be another
        main = {page["main"]: {"engines": page.get("engines")}} if page.get("main") else {}
        for file, about in (main | (page.get("own") or {})).items():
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


def reads(runner, tree, preamble, file, limit):
    """Whether a document with this preamble reads `file` without an error. A command may only look for a file, as one
    that declares a module does."""
    text = latex_reads(preamble)[1]
    path = runner.written(tree, f"reads-{hashlib.sha256(text.encode()).hexdigest()[:12]}", "latex2e", text)
    got = runner.ask(tree, path, [{"type": "files"}, {"type": "occurrences"}], limit=limit, more={})[0]
    if got is None or any(r["kind"] == "message" and r.get("detail") in RAISED for r in got["occurrences"]):
        return False
    return any(Path(r.get("path") or r.get("name") or "").name == file for r in got["files"])


def recipes(host, read, file):
    """The preambles that may load `file` through `host`: a call of a command that reads names like it, longest first,
    and the rest of its name after the host's as the host's option."""
    for command, prefix, suffix in read:
        if file.startswith(prefix) and file.endswith(suffix) and len(file) > len(prefix + suffix):
            call = f"{command}{{{file[len(prefix) : -len(suffix) or None]}}}"
            if Path(file).suffix != ".sty":  # what only styles read: there @ is a letter
                call = f"\\makeatletter\n{call}\n\\makeatother"
            yield f"\\usepackage{{{host}}}\n{call}"
    if rest := re.fullmatch(rf"{re.escape(host)}[-_]([A-Za-z0-9-]+)", Path(file).stem):
        yield f"\\usepackage[{rest[1]}]{{{host}}}"


def hosted(runner, tree, pages):
    """`{file name: preamble}` of the files of [`candidates`] that a run of one of their [`recipes`] reads without an
    error."""
    out = {}
    for host, files in sorted(candidates(pages).items()):
        commands = [c["n"] for c in pages[host].get("cmds", ()) if one_argument(c)]
        # a few a run: one command can take what follows it
        read = [p for at in range(0, len(commands), FEW) for p in patterns(runner, tree, host, commands[at : at + FEW])]
        read.sort(key=lambda p: -len(p[1]))
        for _, file in sorted(files):
            if file not in out:
                if found := next((p for p in recipes(host, read, file) if reads(runner, tree, p, file, 60)), None):
                    out[file] = found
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


def read_by(path, before=""):
    """A document that reads `path` as its ending says, after the preamble lines `before`."""
    name, stem = Path(path).name, Path(path).stem
    if path.endswith(".cls"):
        head = f"{before.replace('usepackage', 'RequirePackage')}\\documentclass{{{stem}}}"
    else:
        read = f"\\usepackage{{{stem}}}" if path.endswith(".sty") else f"\\makeatletter\n\\input{{{name}}}\n\\makeatother"
        head = f"\\documentclass{{article}}\n{before}{read}"
    return f"{head}\n\\begin{{document}}\nx\n\\end{{document}}\n"


def preceded(runner, path, message):
    """A document that loads first what a load's `message` asks for, None where it names nothing: a package that the
    last pack shows to define the undefined command, or one that a refusal names, the most used of them."""
    named = [f for c in UNDEFINED.findall(message) for f in runner.definers.get(c, ())]
    if refusal := REFUSAL.match(message):
        named += [f"{word}.sty" for word in re.findall(r"[\w-]+", message[refusal.end() :])]
    named = [f for f in named if f in runner.users and Path(f).stem.lower() != Path(path).stem.lower()]
    if not named:
        return None
    first = max(named, key=lambda f: (runner.users[f], f))
    return read_by(path, f"\\usepackage{{{Path(first).stem}}}\n")


def format_file(runner, tree, path, settings, limit):
    """Whether only INITEX reads a file of TeX: with braces and `#` set and no format it loads, with plain TeX's format
    it does not."""
    codes = "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6 \\catcode`\\^=7\n"
    at = runner.written(tree, path.replace("/", "~") + "~ini", "plain", f"{codes}\\input{{{Path(path).name}}}\n\\end\n")

    def loads(more):
        got = runner.ask(tree, at, [{"type": "occurrences"}], limit=limit, more=settings | more)[0]
        return None if got is None else not any(r["kind"] == "message" and r.get("detail") in RAISED for r in got["occurrences"])

    return loads({"kernel": "none"}) is True and loads({"kernel": "plain"}) is False


def confined(args, *writes):
    """`args` run without a network and with the disk read-only but for `writes`, None where this machine cannot."""
    box = shutil.which("bwrap")
    if not box:
        return None
    binds = [part for at in writes for part in ("--bind", str(at), str(at))]
    return [box, "--ro-bind", "/", "/", "--dev", "/dev", "--proc", "/proc", *binds, "--unshare-all", "--die-with-parent", *args]


def tex_says(runner, tree, text, engine, form, limit):
    """`ok` or `error` as the release's own engine reads the document `text`, None where it has none or does not end.
    It runs the package's code, so only where it can be [`confined`]."""
    name = LATEX_OF.get(engine) if form == "latex2e" else engine
    program = name and shutil.which(name, path=str(tree.bin))
    if not program:
        return None
    fonts = Path(runner.cache).resolve() / "texmf-var"
    fonts.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=runner.cache) as folder:
        (Path(folder) / "v.tex").write_text(text, encoding="utf-8")
        folder = str(Path(folder).resolve())
        args = confined([program, "-no-shell-escape", "-interaction=nonstopmode", "v.tex"], folder, fonts)
        if not args:
            return None
        env = runner.env(tree) | {"HOME": folder, "TEXMFVAR": str(fonts)}
        try:
            subprocess.run(args, cwd=folder, env=env, stdin=subprocess.DEVNULL, capture_output=True, timeout=limit)
            log = (Path(folder) / "v.log").read_text(encoding="utf-8", errors="replace")
        except (subprocess.TimeoutExpired, OSError):
            return None
    return "error" if TEX_ERROR.search(log) else "ok"


def headed(preamble):
    """A `via` preamble with the class it stands in, which a library's loading does not name."""
    return preamble if "\\documentclass" in preamble else f"\\documentclass{{article}}\n{preamble}"


def preamble_of(text):
    """What stands before the body of a [`document`], as a page shows it."""
    return text.split("\n\\begin{document}")[0]
