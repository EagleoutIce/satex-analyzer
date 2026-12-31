"""An installed TeX tree and the files of a package in it."""

import difflib
import functools
import hashlib
import re
import sys
from pathlib import Path


def digest(path):
    """What names the state of a file. Nothing else here opens a file of a release: what one says is satex's to tell."""
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def under(root, *patterns):
    """The files below `root`, in one order wherever they lie."""
    return sorted(
        {p for one in patterns or ("*",) for p in Path(root).rglob(one) if p.is_file()},
        key=lambda p: p.relative_to(root).as_posix(),
    )


class Tree:
    def __init__(self, year, root):
        self.year, self.root = year, Path(root).expanduser()
        self.dist = self.root / "texmf-dist"
        found = sorted(self.root.glob("bin/*/kpsewhich"))
        if not found or not self.dist.is_dir():
            sys.exit(f"{self.root}: no TeX Live installation")
        self.bin = found[0].parent
        self.listed = self.root / "tlpkg/texlive.tlpdb"

    @functools.cached_property
    def state(self):
        """Which packages it has in which revisions: a digest of its list."""
        return digest(self.listed)[:12]

    @property
    def clock(self):
        """The date its runs take for today, the same on every day: the last of its year, after all of its files."""
        return f"{self.year}-12-31"


def sums(dist, files):
    """{file: the start of its SHA-256}: which text the facts are of, whatever release or installation has it."""
    return {f: digest(Path(dist) / f)[:16] for f in files if (Path(dist) / f).is_file()}


def own_files(p):
    """The package's styles and classes a LaTeX run can find, `texmf-dist` cut off."""
    return [
        f.removeprefix("texmf-dist/")
        for f in p["run"]
        if f.startswith("texmf-dist/tex/") and f.endswith((".sty", ".cls")) and FORMAT_OF.get(f.split("/")[2]) in READ
    ]


STYLE = (".sty", ".cls")


GENERIC = "generic"
# The folder below tex/ is the format a file is for (TeX Directory Structure 1.1, 3.1). An engine's folder is for all
# formats that run in it.
FORMAT_OF = {
    **dict.fromkeys(("latex", "lualatex", "xelatex", "platex", "uplatex", "cslatex"), "latex"),
    **dict.fromkeys(("plain", "eplain", "csplain"), "plain"),
    **dict.fromkeys((GENERIC, "luatex", "xetex", "ptex", "uptex"), GENERIC),
    **{f: f for f in ("latex209", "latex-dev", "context", "optex", "amstex", "texinfo", "xmltex", "jadetex")},
    **{f: f for f in ("texsis", "lollipop", "psizzl", "startex", "lambda", "fontinst")},
}
READ = {"latex", "latex209", "plain", "amstex", GENERIC}  # those whose files satex reads

# How the users of a file that extends a package load it, by its place and name. [`loaders.hosted`] asks satex which
# command reads which files. These rows stay for what that does not find: babel and biblatex take the name in an
# option, not an argument, and the TikZ and pgfplots libraries are looked for in ways satex records only in part.
EXTENDS = (
    (r".*/tikzlibrarypgfplots\.([\w.+-]+)\.code\.tex", r"\\usepackage{pgfplots}\n\\usepgfplotslibrary{\1}"),
    (r".*/tikzlibrary([\w.+-]+)\.code\.tex", r"\\usepackage{tikz}\n\\usetikzlibrary{\1}"),
    (r"tex/generic/babel.*/([\w.+-]+)\.ldf", r"\\usepackage[\1]{babel}"),
    (r".*/([\w.+-]+)\.bbx", r"\\usepackage[bibstyle=\1]{biblatex}"),
    (r".*/([\w.+-]+)\.cbx", r"\\usepackage[citestyle=\1]{biblatex}"),
)


def format_of(path):
    """The format of a file below tex/, None for a folder that is none's."""
    return FORMAT_OF.get((path.split("/") + [""])[1])


def latex_reads(preamble):
    return "latex2e", f"\\documentclass{{article}}\n{preamble}\n\\begin{{document}}\nx\n\\end{{document}}\n"


def extension(path):
    """How a document loads a file that extends a package, `(preamble, name of the extension)`, None for any other."""
    found = ((re.fullmatch(place, path), preamble) for place, preamble in EXTENDS)
    return next(((m.expand(preamble), m[1]) for m, preamble in found if m), None)


def opening(path):
    """How a run reads a file: `(format, document)`, the document None for a style or class, which satex loads by
    itself. None for a file that is no start of its own: what only its package reads."""
    form, name, ending = format_of(path), Path(path).name, Path(path).suffix
    if form not in READ or not re.fullmatch(r"[\w.+@-]+", name):
        return None
    if ending in STYLE:
        return "latex2e", None
    if extended := extension(path):
        return latex_reads(extended[0])
    if ending in (".def", ".ldf", ".fd"):  # what only styles read: there @ is a letter
        return latex_reads(f"\\makeatletter\n\\input{{{name}}}\n\\makeatother")
    if ending != ".tex":
        return None
    if form in ("plain", "amstex"):
        return form, f"\\input {Path(path).stem}\nx\n\\bye\n"
    return latex_reads(f"\\input{{{name}}}")


def starts(p):
    """The files a package's runs begin with: its styles and classes and what extends a package, without any those an
    [`opening`] reads. A font description (`.fd`) comes last: LaTeX reads it once its encoding is declared."""
    own = sorted(own_tex(p))
    alone = [f for f in own if opening(f)]
    # a plain file does not stand for LaTeX's font description
    latex = any(format_of(f) != "plain" and not f.endswith(".fd") for f in alone)
    return [*own_files(p), *filter(extension, own)] or [f for f in alone if not (latex and f.endswith(".fd"))]


def own_tex(p):
    """Every file of the package a TeX run can read, `texmf-dist` cut off."""
    return {f.removeprefix("texmf-dist/") for f in p["run"] if f.startswith("texmf-dist/tex/")}


def places(root, tree, runner):
    """The folders of this machine a record may name, the longest first."""
    return sorted(
        {
            str(p)
            for at in (root, tree.dist, tree.root, runner.cache, runner.satex, Path.home())
            for p in (at, Path(at).resolve())
        },
        key=lambda p: (-len(p), p),
    )


def main_file(package, files, users={}):
    """The file a package is known by: the one of its name, else a class, else the one most of its other files load
    (`users`, `{file: how many}`), else the one with the most like name."""
    stem = lambda f: Path(f).stem.lower()
    like = lambda f: difflib.SequenceMatcher(None, package.lower(), stem(f)).ratio()
    key = lambda f: (stem(f) != package.lower(), not f.endswith(".cls"), -users.get(f, 0), -like(f), f)
    return min(files, key=key) if files else None
