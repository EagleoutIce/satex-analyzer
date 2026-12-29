"""What the writer, the merger and the reader of the package pack agree on: names, stages, engines and how one field
is read."""

import enum
import re

FORMAT = 8  # of the kept runs: another number makes every run again


# the programs that read a file for a format
PROGRAMS = {
    "latex": ("pdflatex", "xelatex", "lualatex", "platex", "uplatex"),
    "plain": ("tex", "pdftex", "xetex", "luatex", "ptex", "uptex", "euptex"),
    "amstex": ("amstex",),
    "context": ("context",),
    "optex": ("optex",),
}
ANALYZED = ("latex", "plain", "amstex")  # the formats satex has
# satex's name of an engine: the LaTeX it has
LATEX_OF = {"pdftex": "pdflatex", "xetex": "xelatex", "luatex": "lualatex", "eptex": "platex", "euptex": "uplatex"}


# the engines a reader knows, each with the programs that are it
ENGINES = {
    "TeX": ("tex",),
    "pdfTeX": ("pdftex", LATEX_OF["pdftex"]),
    "XeTeX": ("xetex", LATEX_OF["xetex"]),
    "LuaTeX": ("luatex", LATEX_OF["luatex"]),
    "pTeX": ("ptex", LATEX_OF["eptex"]),
    "upTeX": ("uptex", "euptex", LATEX_OF["euptex"]),
}


class Answer(enum.StrEnum):
    """What satex says of a package's main file under a program. One that is not named was not asked."""

    LOADS = "ok"
    REFUSES = "fails"  # an error, where another program loads it
    ERROR = "error"
    OPEN = "open"  # an error that may come of what satex could not follow


DECIDED = frozenset(Answer) - {Answer.OPEN}
NOT_RUN = "not run"  # why a run has no result, beside the reasons satex or a limit gives


class Depth(enum.IntEnum):
    """How far a kept load went: what the file defines, or also what each command takes. Records of older scripts may
    hold 1, for the documented commands alone."""

    LOADED = 0
    EXPLAINED = 2


KERNEL = "latex"  # the package whose files are LaTeX itself: nothing is there before it


def public(name):
    """A name for users: one a document can type, letters or one other character. `@`, `_` and `:` mark internals by
    LaTeX's own convention, `\\\\x` holds the body of an `\\x` made with an optional argument."""
    return bool(re.fullmatch(r"\\(?:[^\W\d_]+\*?|[^\w\s@:])", name))


def usage_shape(usage):
    """`\\\\x[a][2]{3}` -> `[][]{}`: what a call takes, without the names and defaults of the arguments."""
    out, depth = [], 0
    for c in re.sub(r"^\\([A-Za-z@]+|.)", "", usage or ""):
        if c in "[{(<":
            depth += 1
            if depth == 1:
                out.append(c)
        elif c in "]})>":
            depth -= 1
            if depth == 0:
                out.append(c)
        elif depth == 0:
            out.append(c)
    return "".join(out)


KINDS = ("class", "package", "theme", "font", "bib", "lang", "tool", "doc", "other")


def day(text):
    """The first date in `text` as YYYY-MM-DD, or an empty string."""
    m = re.search(r"\b(\d{4})[/-](\d\d?)[/-](\d\d?)\b", text or "")
    return f"{m[1]}-{int(m[2]):02}-{int(m[3]):02}" if m else ""


def version_of(ident):
    """`2023/08/05 v3.6o Customizing captions (AR)` -> `3.6o`."""
    m = re.match(r"\s*\d{4}[/-]\d\d?[/-]\d\d?\s+(?:v|V|version |rev\.? ?)?\.?(\d[\w.-]*)", ident or "")
    return m[1].rstrip(".,-") if m else ""


def usage_of(name, d):
    """How a command is called, "" for one that takes nothing, None where a run did not find out."""
    if d.get("usage", name) != name:
        return d["usage"]
    return "" if (d.get("takes") or {}).get("max") == 0 and not d["takes"].get("unseen") else None


def takes(record):
    """What a run found a package to need, in a few words, "" if nothing."""
    if record.get("shell"):
        return "needs -shell-escape"
    names = {"luatex": "LuaTeX", "xetex": "XeTeX", "eptex": "pTeX", "euptex": "upTeX"}
    only = [names[engine] for engine in loading(record) if engine in names]
    return f"{' or '.join(only)} only" if only and "pdftex" not in loading(record) else ""


def loading(record):
    """The engines a load was tried in that end it without an error."""
    return [engine for engine, said in record["said"].items() if said["answer"] == Answer.LOADS]


SCHEMA = 2  # of a pack, described in doc/site/texdb/README.md. A reader of this one must not read another


PACK_PARTS = 16  # files of a pack for the pages, so that an update changes few


SHARDS = 128


CTAN_ONLY, GIT = 3, 4  # kinds of a row after TeX Live's own categories
IN_TL, PART, WAS, ONLY = range(4)  # where a row's package is today


class Column(enum.IntEnum):
    """The fields of a row of index.json, which names them in `columns`. A row ends where nothing more is known."""

    NAME = 0
    PRESENT = 1  # a bit for each release that has it
    UPDATED = 2  # a bit for each release that changed it
    TOPICS = 3
    LICENSES = 4
    SIZE = 5
    CATEGORY = 6
    WHERE = 7
    NEEDED_BY = 8
    NUMBERS = 9  # commands, findings, commands gone or changed, hundredths of the usual lint time, its milliseconds
    SOURCE = 10
    MIKTEX = 11
    YEAR = 12  # of the last version
    KIND = 13  # an index into `kinds`, -1: not known
    FORMATS = 14  # a bit for each of `formats`, 0: not known
    LOADABLE = 15  # a bit for each format of `engines` that has a file of it to load
    ANALYZED = 16  # the day of its last analysis, in days since 1970, 0: not known
    CHANGED = 17  # the day of the last version, in days since 1970, 0: at most YEAR is known


def fill(row, column, value):
    """Sets a field of a row, those before it that nothing set are 0."""
    row += [0] * (column + 1 - len(row))
    row[column] = value


def field(row, column):
    return row[column] if len(row) > column else 0


def shard_of(name, shards=SHARDS):
    """FNV-1a of the name, as texlive.ts computes it."""
    h = 2166136261
    for b in name.encode():
        h = ((h ^ b) * 16777619) & 0xFFFFFFFF
    return h % shards
