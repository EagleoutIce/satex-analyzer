"""The package list of a TeX Live release, `texlive.tlpdb`."""

import collections
import datetime
import gzip
import json
import lzma
import re
import subprocess
import sys
import urllib.request
import zlib
from pathlib import Path

from .schema import IN_TL, ONLY, PART, WAS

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


BLOCKS = {"runfiles": "code", "docfiles": "documentation", "srcfiles": "source"}  # the lists of a package's files


def package_list(satex, data, form):
    """What `satex query package-list` says of the list `data`, plain or packed. As `text` it is the list itself, without
    what tells of one installation: its options, and the programs of its system."""
    asked = [satex, "query", "package-list", "-f", "-", "--format", form]
    return subprocess.run(asked, input=data, stdout=subprocess.PIPE, check=True).stdout


def parse(satex, data):
    """name -> what the package list `data`, plain or packed, says of a package. Its collections and schemes are none."""
    rows = json.loads(package_list(satex, data, "json"))
    out = {row["name"]: row for row in rows if row["category"] in CATEGORIES}
    listed = any("docfiles" in p["blocks"] for p in out.values())
    for p in out.values():
        p["listed"] = listed
    held = [(row["name"], name) for row in rows if row["category"] == "Collection" for name in row["deps"]]
    for collection, name in sorted(held):
        if name in out:
            out[name].setdefault("collection", collection)
    return out


def read(satex, path):
    return parse(satex, path.read_bytes())


# The oldest TeX Live release the site and its database cover.
FIRST_RELEASE = 2019


LIVE = "https://mirror.ctan.org/systems/texlive/tlnet/tlpkg/texlive.tlpdb.xz"


def list_sources(repo, year, frozen):
    """Where a year's package list is, best first: the repository's own copy, then TeX Live's archive, or its mirrors
    while packages still change."""
    yield f"{repo}/releases/download/tlpdb/tlpdb-{year}.gz", gzip.decompress
    old = f"https://ftp.math.utah.edu/pub/tex/historic/systems/texlive/{year}/tlnet-final/tlpkg/texlive.tlpdb.xz"
    yield old if frozen else LIVE, lzma.decompress


def newest_release(known):
    """The release TeX Live's mirrors serve, by what their list says: it comes in spring, not with the year. Without
    an answer it is the last `known` one, and this year's without any."""
    try:
        with urllib.request.urlopen(LIVE, timeout=60) as r:
            said = re.search(rb"^depend release/(\d{4})$", lzma.decompress(r.read()), re.M)
    except (OSError, EOFError, lzma.LZMAError) as e:
        print(f"texlive: no release from {LIVE}: {e}", file=sys.stderr)
        said = None
    return int(said[1]) if said else max(known, default=datetime.date.today().year)


def whole_list(data):
    """Whether a tlpdb says what its packages are: TeX Live's network archive serves one without the catalogue at times,
    which lacks topics, licences and most descriptions."""
    return data.startswith(b"name ") and data.count(b"\ncatalogue-license ") > 1000


def with_catalogue(data, last):
    """The list `data` with what the whole list `last` has of the catalogue and it leaves out. The version is that of
    the same revision only."""
    told = lambda line: line.startswith((b"shortdesc ", b"longdesc ", b"catalogue"))
    key = lambda line: line.split(b" ", 1)[0]
    entries = lambda of: [entry.splitlines() for entry in of.strip().split(b"\n\n") if entry]
    revision = lambda lines: next((line for line in lines if line.startswith(b"revision ")), b"")
    old = {lines[0]: lines for lines in entries(last)}
    out = []
    for lines in entries(data):
        was, have = old.get(lines[0], []), {key(line) for line in lines if told(line)}
        if revision(was) != revision(lines):
            have.add(b"catalogue-version")
        out.append(lines + [line for line in was if told(line) and key(line) not in have])
    return b"\n\n".join(b"\n".join(lines) for lines in out) + b"\n"


def fetch_lists(lists, repo, kept, years=None):
    """Puts `YEAR.gz` of each of `years`, all since [`FIRST_RELEASE`] unless given, into the folder `lists`, from
    [`list_sources`]. What a list lacks of the catalogue is from the last whole one: the folder's or
    `kept/tlpdb-YEAR.xz`, which also stands where there is no other. Gives the years there is no list of: each stands
    alone."""
    packed = [int(m[1]) for at in kept.glob("tlpdb-*.xz") if (m := re.fullmatch(r"tlpdb-(\d{4})\.xz", at.name))]
    newest = newest_release([*releases_in(lists), *packed])
    years = list(years or range(FIRST_RELEASE, newest + 1))
    lists.mkdir(parents=True, exist_ok=True)
    for year in years:
        path, pack = lists / f"{year}.gz", kept / f"tlpdb-{year}.xz"
        if path.exists() and year < newest:  # a past release is frozen
            continue
        last = gzip.decompress(path.read_bytes()) if path.exists() else b""
        if not whole_list(last) and pack.exists():
            last = lzma.decompress(pack.read_bytes())
        for url, unpack in list_sources(repo, year, year < newest):
            try:
                with urllib.request.urlopen(url, timeout=60) as r:
                    data = unpack(r.read())
                if not whole_list(data):
                    data = with_catalogue(data, last)
                if not whole_list(data):
                    raise ValueError("no package list with the catalogue")
                break
            except (OSError, EOFError, ValueError, zlib.error, lzma.LZMAError) as e:
                print(f"texlive: {year} not from {url}: {e}", file=sys.stderr)
        else:
            data = last
            if data:
                print(f"::warning::texlive: the package list of {year} is the last one kept", file=sys.stderr)
        if data:
            path.write_bytes(gzip.compress(data, 9, mtime=0))
    return [year for year in years if not (lists / f"{year}.gz").exists()]


def releases_in(directory):
    found = {}
    for path in Path(directory).glob("*"):
        m = re.fullmatch(r"(\d{4})\.(gz|tlpdb)", path.name)
        if m:
            found[int(m[1])] = path
    return dict(sorted(found.items()))


def releases_of(satex, directory):
    """`{year: its packages}` of the lists in a folder."""
    found = {}
    for year, path in releases_in(directory).items():
        if not (of := read(satex, path)):
            raise ValueError(f"{path}: a package list without a package")
        found[year] = of
    return found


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
