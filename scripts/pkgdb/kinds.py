"""What a package is and which formats it is for, by the names and folders of its files."""

import collections
import re
from pathlib import Path

from .schema import KINDS
from .tree import FORMAT_OF, GENERIC, format_of

# the endings of the files a document of each format may load
ENDINGS = {
    "latex": (".sty", ".cls", ".tex", ".def", ".ldf", ".bbx", ".cbx", ".fd"),
    "plain": (".tex", ".sty"),
    "amstex": (".tex", ".sty"),
    "optex": (".opm", ".tex"),
    "context": (".mkxl", ".mklx", ".mkiv", ".mkvi", ".mkii", ".tex"),
}
RUN_BY = {GENERIC: ("latex", "plain"), "texinfo": ("plain",)}  # files for the programs of another format than theirs


def reads(form, path):
    """Whether a document of `form` can load the file, by its folder and ending."""
    of = format_of(path)
    return path.endswith(ENDINGS[form]) and form in RUN_BY.get(of, (of,))


def kind_of(path):
    """What one file of a package is, by its place and by who finds it by its name: beamer looks for `beamertheme….sty`,
    babel and polyglossia for `….ldf`, biblatex for `….bbx` and `….cbx`. "" for a file that says nothing alone."""
    name, parts = path.rsplit("/", 1)[-1], path.removeprefix("texmf-dist/").split("/")
    ending = name.rsplit(".", 1)[-1] if "." in name else ""
    if parts[0] == "tex":
        if ending == "cls":
            return "class"
        if ending == "sty":
            return "theme" if re.match(r"beamer(?:color|font|inner|outer)?theme", name) else "package"
        if ending in ("bbx", "cbx", "lbx"):
            return "bib"
        if ending == "ldf" or re.match(r"(?:hyph|loadhyph)-", name) or re.fullmatch(r"babel-[\w-]+\.ini", name):
            return "lang"
        if parts[1:2] == ["context"] and ending in ("mkiv", "mkii", "mkvi", "mkxl", "lmt"):
            return "package"
        return ""
    if (
        parts[0] == "fonts"
        and parts[1:2]
        and parts[1] in ("type1", "opentype", "truetype", "source", "type3", "pk", "afm", "tfm", "vf")
    ):
        return "font"
    if parts[0] in ("bibtex", "biber", "pbibtex"):
        return "bib"
    return (
        "tool"
        if parts[0] in ("scripts", "asymptote", "metapost", "makeindex", "xindy", "texdoc", "chktex", "psutils")
        or parts[0] == "bin"
        else ""
    )


def kinds(p):
    """`[what a package is, the main thing first; the formats it is for]`. An empty list of
    formats: nothing says it."""
    run = [f for f in p["run"] if f.startswith(("texmf-dist/", "bin/"))]
    of = collections.Counter(k for f in run if (k := kind_of(f)))
    if p.get("programs"):  # the programs of each system are packages of their own
        of["tool"] += 1
    out = [k for k in KINDS if of[k]]
    if not run:
        out = out or (["doc"] if p["docs"] else ["other"])
    elif not out:
        out = ["package"] if any(f.startswith("texmf-dist/tex/") for f in run) else ["other"]
    # its own name says which of several is the thing itself, else a font comes with the styles that load it
    same = {
        k
        for f in run
        if Path(f).stem.lower() == p["name"].lower() and (k := kind_of(f)) in ("class", "package", "theme")
    }
    main = (
        "class"
        if "class" in same
        else "font" if "font" in out else next((k for k in ("package", "theme") if k in same), None)
    )
    if not main:
        # with as many styles as classes it is what most of its users load, a package
        main = max(out, key=lambda k: (of[k], k != "class"))
    formats = {FORMAT_OF[d] for f in run if f.startswith("texmf-dist/tex/") and (d := f.split("/")[2]) in FORMAT_OF}
    return [[main, *(k for k in out if k != main)], sorted(formats)]
