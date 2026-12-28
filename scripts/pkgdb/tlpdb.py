"""The package list of a TeX Live release, `texlive.tlpdb`."""

import collections
import datetime
import gzip
import lzma
import re
import sys
import urllib.request
import zlib
from pathlib import Path

from .schema import IN_TL, ONLY, PART, WAS

# binaries of one platform are packages of their own: `a2ping.x86_64-linux`, `asymptote.windows`
ARCH = re.compile(r"\.(windows|win32|[a-z0-9_]+-[a-z0-9_]+)$")


URL = re.compile(r"^https?://[^\s\"'<>\\]+$")


CATEGORIES = ("Package", "TLCore", "ConTeXt")


PART_ENDINGS = {
    "sty",
    "cls",
    "tex",
    "def",
    "bst",
    "bbx",
    "mf",
    "pfb",
    "otf",
}  # a CTAN entry named like such a file is part of the package holding it


BLOCKS = {"runfiles": "code", "docfiles": "documentation", "srcfiles": "source"}  # their line holds `size=N`


RELOCATED = "RELOC/"  # how a list of the network archive names the tree a package goes into, an installed one its name


def parse(text):
    """name -> fields, for the packages of a tlpdb: its collections, schemes, settings and the programs of one
    platform are none. A file has the path it is installed at, whichever list names it."""
    out, collections_ = {}, {}
    for block in text.split("\n\n"):
        p = {"short": "", "long": [], "docs": [], "run": [], "src": [], "contact": {}, "deps": [], "blocks": {}}
        section = None
        for line in block.split("\n"):
            if line.startswith(" "):
                path, _, rest = line.strip().partition(" ")
                if path.startswith(RELOCATED):
                    path = f"texmf-dist/{path.removeprefix(RELOCATED)}"
                if section == "docfiles":
                    m = re.search(r'details="([^"]*)"', rest)
                    p["docs"].append((path, m[1] if m else ""))
                elif section == "srcfiles":
                    p["src"].append(path)
                elif section == "runfiles":
                    p["run"].append(path)
                continue
            key, _, value = line.partition(" ")
            section = key
            if key in BLOCKS:
                p["blocks"][key] = value
            if key == "name":
                p["name"] = value
            elif key == "category":
                p["category"] = value
            elif key == "depend":
                if "ARCH" in value:  # its programs, in a package of each system
                    p["programs"] = True
                else:
                    p["deps"].append(value)
            elif key == "revision":
                p["rev"] = int(value)
            elif key == "shortdesc":
                p["short"] = value
            elif key == "longdesc":
                p["long"].append(value)
            elif key in ("containersize", "doccontainersize"):
                p["size" if key == "containersize" else "docsize"] = int(value)
            elif key == "containerchecksum":
                p["sum"] = value
            elif key == "catalogue":
                p["catalogue"] = value
            elif key in (
                "catalogue-version",
                "catalogue-ctan",
                "catalogue-license",
                "catalogue-topics",
                "catalogue-also",
                "catalogue-alias",
            ):
                # the catalogue names a topic twice now and then
                p[key[len("catalogue-") :]] = (
                    " ".join(dict.fromkeys(value.split())) if key == "catalogue-topics" else value
                )
            elif key.startswith("catalogue-contact-"):
                p["contact"][key[len("catalogue-contact-") :]] = value
        name = p.get("name", "")
        if p.get("category") in CATEGORIES and not name.startswith("00") and not ARCH.search(name):
            out[name] = p
        elif p.get("category") == "Collection":
            collections_[name] = p["deps"]
    for collection, held in sorted(collections_.items()):
        for name in held:
            if name in out:
                out[name].setdefault("collection", collection)
    listed = any("docfiles" in p["blocks"] for p in out.values())
    for p in out.values():
        p["listed"] = listed
    return out


def read(path):
    data = path.read_bytes()
    return parse((gzip.decompress(data) if path.suffix == ".gz" else data).decode("utf-8", "replace"))


# The oldest TeX Live release the site and its database cover.
FIRST_RELEASE = 2019


def list_sources(repo, year, this_year):
    """Where a year's package list is, best first: the repository's own copy, then TeX Live's archive (its mirrors for
    this year)."""
    yield f"{repo}/releases/download/tlpdb/tlpdb-{year}.gz", gzip.decompress
    yield (
        f"https://ftp.math.utah.edu/pub/tex/historic/systems/texlive/{year}/tlnet-final/tlpkg/texlive.tlpdb.xz"
        if year < this_year
        else "https://mirror.ctan.org/systems/texlive/tlnet/tlpkg/texlive.tlpdb.xz"
    ), lzma.decompress


def whole_list(data):
    """Whether a tlpdb says what its packages are: TeX Live's network archive serves one without the catalogue at times,
    which lacks topics, licences and most descriptions."""
    return data.startswith(b"name ") and data.count(b"\ncatalogue-license ") > 1000


def fetch_lists(lists, repo, kept, years=None):
    """Puts `YEAR.gz` of each of `years`, all since [`FIRST_RELEASE`] unless given, into the folder `lists`, from
    [`list_sources`], else from `kept/tlpdb-YEAR.xz`, the last whole list beside the packed facts. Gives the years
    there is no list of: each stands alone."""
    this_year = datetime.date.today().year
    years = list(years or range(FIRST_RELEASE, this_year + 1))
    lists.mkdir(parents=True, exist_ok=True)
    for year in years:
        path = lists / f"{year}.gz"
        if path.exists() and year < this_year:  # a past release is frozen
            continue
        for url, unpack in list_sources(repo, year, this_year):
            try:
                with urllib.request.urlopen(url, timeout=60) as r:
                    data = unpack(r.read())
                if not whole_list(data):
                    raise ValueError("no package list with the catalogue")
                path.write_bytes(gzip.compress(data, 9, mtime=0))
                break
            except (OSError, EOFError, ValueError, zlib.error, lzma.LZMAError) as e:
                print(f"texlive: {year} not from {url}: {e}", file=sys.stderr)
        last = kept / f"tlpdb-{year}.xz"
        if last.exists() and not (path.exists() and whole_list(gzip.decompress(path.read_bytes()))):
            path.write_bytes(gzip.compress(lzma.decompress(last.read_bytes()), 9, mtime=0))
    return [year for year in years if not (lists / f"{year}.gz").exists()]


def releases_in(directory):
    found = {}
    for path in Path(directory).glob("*"):
        m = re.fullmatch(r"(\d{4})\.(gz|tlpdb)", path.name)
        if m:
            found[int(m[1])] = path
    return dict(sorted(found.items()))


def style_files(p, dev=True):
    """The styles and classes of a package, without `dev` those LaTeX is tested with left out: their home is
    elsewhere."""
    return sorted(
        {f.rsplit("/", 1)[-1] for f in p["run"] if f.endswith((".sty", ".cls")) and (dev or "/latex-dev/" not in f)}
    )


def doc_files(p):
    """The main documentation: described files and PDFs, the package's manual first, readmes last."""

    def rank(d):
        path, label = d
        base = path.rsplit("/", 1)[-1].lower()
        return (
            "readme" in base or "readme" in label.lower(),
            not label.startswith("Package documentation"),
            not base.endswith(".pdf"),
            not label,  # the catalogue describes a manual, no figure beside it
            not base.startswith(p["name"].lower()),
            path,
        )

    docs = [(path, label) for path, label in p["docs"] if label or path.endswith(".pdf")]
    return [[path.rsplit("/", 1)[-1], label] for path, label in sorted(docs, key=rank)[:6]]


def owners(packages):
    """lower-cased name of a style, class, input or font file, or of a package's own folder -> {package: weight}."""
    out = collections.defaultdict(collections.Counter)
    for name, p in packages.items():
        for path in p["run"]:
            parts = path.lower().split("/")
            stem, _, ending = parts[-1].rpartition(".")
            dev = len(parts) > 2 and parts[2].endswith("-dev")  # the copy LaTeX is tested with, not the package's home
            if ending in PART_ENDINGS:
                out[stem][name] += (100 if ending in ("sty", "cls") else 1) / (1000 if dev else 1)
            # tex/FORMAT/NAME/, fonts/KIND/SUPPLIER/NAME/
            at = {"tex": 3, "fonts": 4}.get(parts[1] if len(parts) > 1 else "")
            if at and len(parts) > at + 1:
                out[parts[at]][name] += 0.001
    return out


def place(ctan, releases, entries=None):
    """{CTAN key: (where, package or year)}, each entry in exactly one place. `entries` are CTAN's own records: one
    names the TeX Live package that has it where neither a name nor a file does."""
    years = sorted(releases)
    known = {}
    for y in years:
        ids = {}
        for name, p in releases[y].items():
            for i in (*p.get("alias", "").split(), p.get("catalogue", ""), name):
                ids[i.lower()] = name
        known[y] = ids
    held, out = owners(releases[years[-1]]), {}
    for key in ctan:
        k = key.lower()
        if k in known[years[-1]]:
            out[key] = (IN_TL, known[years[-1]][k])
        elif k in held:
            out[key] = (PART, min(held[k], key=lambda n: (-held[k][n], n)))
        else:
            at = ((entries or {}).get(key) or {}).get("texlive")
            if at in releases[years[-1]]:
                out[key] = (PART, at)
                continue
            was = next((y for y in reversed(years) if k in known[y]), None)
            out[key] = (WAS, was) if was else (ONLY, None)
    return out


def manifests(text):
    """MiKTeX's packages from its `package-manifests.ini`: name -> {ctan, time, files}. `NAME__doc` and `NAME__source`
    are parts of NAME, and an entry without files only names others."""
    out, p = {}, None
    for line in text.splitlines():
        if line.startswith("["):
            p = out.setdefault(
                re.sub(r"__(doc|source)$", "", line[1:-1]), {"ctan": "", "time": 0, "files": set(), "any": False}
            )
        elif p is not None:
            key, _, value = line.partition("=")
            if key == "ctanPath" and not p["ctan"]:
                p["ctan"] = value.rstrip("/").lower()
            elif key == "timePackaged" and value.isdigit():
                p["time"] = max(p["time"], int(value))
            elif key in ("run[]", "doc[]", "source[]"):
                p["any"] |= "/tpm/packages/" not in value
                if key == "run[]" and value.endswith((".sty", ".cls")):
                    p["files"].add(value.rsplit("/", 1)[-1])
    return {n: p for n, p in out.items() if p["any"]}


def differing(was, now):
    """What two revisions of a package differ in as far as a list shows it. Empty: packed anew."""
    out = ["version"] if was.get("version") != now.get("version") else []
    lists_ = {"runfiles": lambda p: sorted(p["run"]), "docfiles": lambda p: sorted(d for d, _ in p["docs"])}
    # the lists before 2025 leave out documentation and sources
    known = [k for k in BLOCKS if k == "runfiles" or was["listed"] and now["listed"]]
    out += [
        BLOCKS[k]
        for k in known
        if was["blocks"].get(k) != now["blocks"].get(k) or k in lists_ and lists_[k](was) != lists_[k](now)
    ]
    described = ("short", "long", "topics", "license", "also", "contact", "ctan")
    return out + (["description"] if any(was.get(k) != now.get(k) for k in described) else [])


def ranked(counter, n=20):
    return [[k, v] for k, v in sorted(counter.items(), key=lambda x: (-x[1], x[0]))[:n] if v]


def plain_list(text):
    """A release's package list without what tells of one installation: its options, and the programs of its system."""
    name = lambda block: (re.search(r"^name (.*)$", block, re.M) or [None, ""])[1]
    return (
        "\n\n".join(
            b.strip("\n")
            for b in text.replace("\r", "").split("\n\n")
            if b.strip() and name(b) != "00texlive.installation" and not ARCH.search(name(b))
        )
        + "\n"
    )
