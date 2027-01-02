#!/usr/bin/env python3
"""The names a reader can look up on a built site, and which names of the site online a new one lacks without reason.

A name is what one of the site's searches finds (the field that search reads, of the data it reads; `searched`), a page,
a bundled file, or an entry of a manual. Findings, effects, counts and texts are none. An entry is `name`, or
`name\tcontext` where the context only serves to find the source that explains a loss. build.py writes `names.json.gz`
(`write`), under `sources` what the sources name; scripts/ci-gate.py compares it with the live site's."""

import collections, gzip, json, re, subprocess, sys
from pathlib import Path

from pkgdb.schema import Column

NAME = "names.json.gz"
HASH = re.compile(r"-[0-9a-f]{12}(?=\.)")
# a hash within a name (a cache's) says which build made it, not what it is
DIGEST = re.compile(r"[0-9a-f]{12,}")
SOURCES = "sources"
# What the database's pack decides: it must be on the site (`unshown`), and what a new pack lost is asked where it is
# packed (pkgdb/gone.py). A corrected fact there takes names off the site.
PACKED = "database commands", "database package commands"
# data embedded in a page: the tag's attributes and its text
SCRIPT = re.compile(r'<script\b([^>]*\btype="?application/json\b[^>]*)>(.*?)</script>', re.S)


def heading(text):
    """A heading as the sources are asked for it: its letters and digits."""
    return "#" + re.sub(r"\W|_", "", text.lower())


def database(manifest):
    """`(name, value)` of the files of the database below the manifest at the path `manifest` that hold names."""
    found = json.loads(manifest.read_bytes())
    load = lambda hashed: json.loads(gzip.decompress((manifest.parent / f"{hashed}.bin").read_bytes()))
    for name, hashed in found["one"].items():
        if name == "index.json" or name.startswith(("n/", "e/", "p/")):
            yield name, load(hashed)
    for hashed in filter(None, found["many"].get("p", ())):
        yield from ((f"p/{of}", value) for of, value in load(hashed).items())


def searched(rel, value, found):
    """Adds to `found` the names in the data `value` of the file `rel` that a search reads: the one place that says what
    a search's entry is called. A new entry is in with its data; a new search needs its line here."""
    if rel == "docs.json":  # the header search (site.ts): `[address, page, heading, text]`, by heading (a row without one is its page)
        found["header search"].update(f"{h}\t{heading(h)}" for _, _, h, _ in value if h)
    elif rel == "library.json":  # the names index (search.ts)
        found["names index"].update(f"{r['name']}\t{' '.join(r['files'])}" for r in value)
    elif rel == "play/symbols.json":  # the draw page and the playground's symbols: `[code, name, _, _, _, package]`
        found["draw symbols"].update(f"{row[5]} {row[1]}" for row in value["rows"])


def played(manifest, found):
    """The names the playground's insert and completion offer (playground.js)."""
    found["playground packages"].update(p["id"] for p in manifest.get("packages", ()))
    if not (tree := manifest.get("completion")):
        return
    for part, key in (("settings", "config_keys"), ("rules", "rules"), ("queries", "queries"), ("types", "types")):
        found[f"playground {part}"].update(e if isinstance(e, str) else e["name"] for e in tree.get(key, ()))

    def command(node, path):
        found["playground commands"].add(path)
        found["playground commands"].update(f"{path} --{a['long']}" for a in node.get("args", ()) if a.get("long"))
        for sub in node.get("subcommands", ()):
            command(sub, f"{path} {sub['name']}")

    command(tree["command"], tree["command"]["name"])


def stored(manifest, found):
    """The names the database's search finds (texlive-query.ts): packages, and commands by the names' index (`n/`), its
    past (`e/`) and each package's page (`p/`)."""
    tables = dict(database(manifest))
    packages = [row[Column.NAME] for row in tables.pop("index.json")["packages"]]
    found["database packages"].update(packages)
    commands = collections.defaultdict(set)
    for name, value in tables.items():
        kind, _, of = name.partition("/")
        if kind == "p":
            gone = [n for change in value.get("tls", {}).values() for n in change.get("gone", ())]
            of = of[:-5].replace("~", "/")  # a repository's
            found["database package commands"].update(f"{of} {n}" for n in [*(c["n"] for c in value.get("cmds", ())), *gone])
        else:
            for command, at in value.items():
                commands[command].update(packages[a[0] if isinstance(a, list) else a] for a in at)
    found["database commands"].update(f"{n}\t{' '.join(sorted(of))}" for n, of in commands.items())


class Bundles:
    """The files of each bundle some data describes, `{"bundle": path, "files": [[path, length], …]}`, and the entries of
    the manuals among them."""

    def __init__(self, out, found):
        self.out, self.found, self.read = out, found, set()

    def follow(self, value):
        if isinstance(value, list):
            for v in value:
                self.follow(v)
        if not isinstance(value, dict):
            return
        path, files = value.get("bundle"), value.get("files")
        if isinstance(path, str) and isinstance(files, list) and path not in self.read \
                and all(isinstance(f, list) and len(f) == 2 and isinstance(f[1], int) for f in files):
            self.read.add(path)
            data, at = gzip.decompress((self.out / path).read_bytes()), 0
            for name, length in files:
                held, at = data[at:at + length], at + length
                self.found["bundled files"].add(name)
                if name.endswith(".satex-docs"):
                    self.found["manual entries"].update(f"{name}: {e['name']}" for e in json.loads(held))
        for v in value.values():
            self.follow(v)


def names(out):
    """`{part: names}` of the built site `out`."""
    out, found = Path(out), collections.defaultdict(set)
    bundles = Bundles(out, found)
    for path in sorted(out.rglob("*")):
        rel = path.relative_to(out).as_posix()
        if not path.is_file():
            continue
        if path.suffix == ".json":
            value = json.loads(path.read_bytes())
            if isinstance(value, dict) and {"one", "many"} <= value.keys():
                stored(path, found)
            else:
                searched(HASH.sub("", rel), value, found)
                bundles.follow(value)
        elif path.suffix == ".html":
            found["pages"].add(rel)
            for attributes, text in SCRIPT.findall(path.read_text()):
                value = json.loads(text.replace("<\\/", "</"))
                if re.search(r'\bid="?satex-play\b', attributes):
                    played(value, found)
                bundles.follow(value)
    return {part: sorted({DIGEST.sub("*", str(n)) for n in found[part]}) for part in sorted(found) if found[part]}


def settings(schema):
    """The dotted names of the settings the JSON schema `schema` declares."""
    for name, of in schema.get("properties", {}).items():
        yield name
        yield from (f"{name}.{below}" for below in settings(of))


def documentation(repo):
    """The headings of the documentation's sources, as `heading` has them."""
    files = [*repo.glob("*.md"), *repo.glob("doc/*.md"), *repo.glob("doc/wiki/*.md"), *repo.glob("semantics/*.md"), *repo.glob("doc/site/*.html")]
    written = (re.findall(r"^#{1,6} +(.+)$|<h[1-6][^>]*>(.*?)</h[1-6]>", f.read_text(), re.M) for f in files)
    return sorted({heading(re.sub(r"<[^>]+>|\]\([^)]*\)", "", md or html)) for found in written for md, html in found})


def sources(tree, symbol_list, repo=Path(__file__).resolve().parent.parent):
    """What the sources name: of the TeX tree `tree` TeX Live's packages and the commands in the text of the symbol list
    (read apart from its tables, by pdftotext), of the repository `repo` the documentation's headings and the settings."""
    tlpdb, pdf = tree.parent / "tlpkg/texlive.tlpdb", tree / symbol_list
    packages = re.findall(r"^name (\S+)", tlpdb.read_text(errors="replace"), re.M) if tlpdb.is_file() else []
    text = subprocess.run(["pdftotext", str(pdf), "-"], capture_output=True, text=True, errors="replace", check=True).stdout if pdf.is_file() else ""
    return {"TeX Live": sorted(set(packages)), "symbol list": sorted(set(re.findall(r"\\[A-Za-z]+", text))),
            "documentation": documentation(repo), "settings": sorted(settings(json.loads((repo / "satex.schema.json").read_text())))}


def unshown(found, commands, indexed):
    """What the names `found` of a site lack of `commands`, `{package: its commands}` of the database: on the page of
    the package, and for the packages `indexed` in the search by command."""
    by_name, on_page = ({n.split("\t")[0] for n in found.get(part, ())} for part in PACKED)
    there = commands.keys() & set(found.get("database packages", ()))
    lacks = {f"{of} {n}" for of in there for n in commands[of]} - on_page
    return sorted(lacks | {n for of in there & indexed for n in commands[of]} - by_name)


def write(out, listed, commands=None):
    """`listed`: what `sources` gave. `commands`: those of the database the site shows ([`pkgdb.export.commands_of`]),
    all of which it must have."""
    found = names(out)
    if commands and (lacks := unshown(found, *commands)):
        sys.exit(f"{len(lacks)} names of the database are not on the site: {', '.join(lacks[:20])}")
    (Path(out) / NAME).write_bytes(gzip.compress(json.dumps({**found, SOURCES: listed}).encode(), 9, mtime=0))


def words(name):
    """What a source may call the thing `name` is: the words of an entry, a file's also without its folders and endings."""
    for word in re.split(r"[\s:]+", name):
        yield word
        yield word.rsplit("/", 1)[-1].split(".")[0]


def gone(new, old):
    """`{part: the entries of `old` whose name `new` lacks}`, less those a source of which stopped naming them: a package
    that left TeX Live's list, a heading that left the documentation. A source that names nothing any more explains
    nothing. The commands of the database have a check of their own (`PACKED`)."""
    was, now = old.get(SOURCES, {}), new.get(SOURCES, {})
    left = set().union(*(set(names) - set(now[source]) for source, names in was.items() if now.get(source)))
    named = lambda names: {n.split("\t")[0] for n in names}
    lost = {}
    for part, names in old.items():
        if part not in (SOURCES, *PACKED):
            have = named(new.get(part, ()))
            if found := sorted(n for n in names if n.split("\t")[0] not in have and left.isdisjoint(words(n))):
                lost[part] = found
    return lost
