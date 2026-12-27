#!/usr/bin/env python3
"""Turns one `texlive.tlpdb` per TeX Live release into the data of the site's TeX Live page.

    tlpdb_site.py DIR OUT [--kernel YEAR=DATE ...] [--ctan packages.json]

DIR holds YEAR.gz (or YEAR.tlpdb). OUT gets index.json (the first download), short.json (one line per
package), text.json (long descriptions, loaded on the first search) and d-N.json (package details, by
name hash). `--ctan` is the list https://ctan.org/json/2.0/packages: each entry gets a row too.
The same input gives the same bytes.
"""

import argparse, collections, datetime, gzip, html, json, re, sys
from pathlib import Path
import texmap

TREE = 300  # files listed of a package
SHARDS = 32
# binaries of one platform are packages of their own: `a2ping.x86_64-linux`, `asymptote.windows`
ARCH = re.compile(r"\.(windows|win32|[a-z0-9_]+-[a-z0-9_]+)$")
CONTACTS = ("home", "repository", "bugs", "support", "announce", "development")
URL = re.compile(r"^https?://[^\s\"'<>\\]+$")
CATEGORIES = ("Package", "TLCore", "ConTeXt")
CTAN_ONLY, GIT = 3, 4  # kinds of a row after those
IN_TL, PART, WAS, ONLY = range(4)  # where a row's package is today
PARTS = {"sty", "cls", "tex", "def", "bst", "bbx", "mf", "pfb", "otf"}  # a CTAN entry named like such a file is part of the package holding it
BLOCKS = {"runfiles": "code", "docfiles": "documentation", "srcfiles": "source"}  # their line holds `size=N`
CTAN = re.compile(r"^/[\w.+\-/]*$")


def shard(name, shards=SHARDS):
    """FNV-1a of the name, as texlive.ts computes it."""
    h = 2166136261
    for b in name.encode():
        h = ((h ^ b) * 16777619) & 0xFFFFFFFF
    return h % shards


def parse(text):
    """name -> fields, for the packages of a tlpdb: its collections, schemes, settings and the programs of one platform are none."""
    out, collections_ = {}, {}
    for block in text.split("\n\n"):
        p = {"short": "", "long": [], "docs": [], "run": [], "src": [], "contact": {}, "deps": [], "blocks": {}}
        section = None
        for line in block.split("\n"):
            if line.startswith(" "):
                path, _, rest = line.strip().partition(" ")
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
            elif key == "depend" and "ARCH" not in value:
                p["deps"].append(value)
            elif key == "revision":
                p["rev"] = int(value)
            elif key == "shortdesc":
                p["short"] = value
            elif key == "longdesc":
                p["long"].append(value)
            elif key in ("containersize", "doccontainersize"):
                p["size" if key == "containersize" else "docsize"] = int(value)
            elif key == "catalogue":
                p["catalogue"] = value
            elif key in ("catalogue-version", "catalogue-ctan", "catalogue-license", "catalogue-topics", "catalogue-also", "catalogue-alias"):
                # the catalogue names a topic twice now and then
                p[key[len("catalogue-"):]] = " ".join(dict.fromkeys(value.split())) if key == "catalogue-topics" else value
            elif key.startswith("catalogue-contact-"):
                p["contact"][key[len("catalogue-contact-"):]] = value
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


def releases_in(directory):
    found = {}
    for path in Path(directory).glob("*"):
        m = re.fullmatch(r"(\d{4})\.(gz|tlpdb)", path.name)
        if m:
            found[int(m[1])] = path
    return dict(sorted(found.items()))


def style_files(p, dev=True):
    """The styles and classes of a package, without `dev` those LaTeX is tested with left out: their home is elsewhere."""
    return sorted({f.rsplit("/", 1)[-1] for f in p["run"] if f.endswith((".sty", ".cls")) and (dev or "/latex-dev/" not in f)})


def doc_files(p):
    """The main documentation: described files and PDFs, the package's manual first, readmes last."""
    def rank(d):
        path, label = d
        base = path.rsplit("/", 1)[-1].lower()
        return ("readme" in base or "readme" in label.lower(), not label.startswith("Package documentation"),
                not base.endswith(".pdf"), not base.startswith(p["name"].lower()), path)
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
            if ending in PARTS:
                out[stem][name] += (100 if ending in ("sty", "cls") else 1) / (1000 if dev else 1)
            # tex/FORMAT/NAME/, fonts/KIND/SUPPLIER/NAME/
            at = {"tex": 3, "fonts": 4}.get(parts[1] if len(parts) > 1 else "")
            if at and len(parts) > at + 1:
                out[parts[at]][name] += 0.001
    return out


def place(ctan, releases, entries=None):
    """{CTAN key: (where, package or year)}, each entry in exactly one place. `entries` are CTAN's own records: one names
    the TeX Live package that has it where neither a name nor a file does."""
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
            p = out.setdefault(re.sub(r"__(doc|source)$", "", line[1:-1]), {"ctan": "", "time": 0, "files": set(), "any": False})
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


def matched(miktex, packages, ctan_only):
    """MiKTeX name -> the row it is, by the place on CTAN, else by its styles and classes, else by the name itself."""
    at, holds = collections.defaultdict(list), {}
    for n, p in packages.items():
        if p.get("ctan"):
            at[p["ctan"].rstrip("/").lower()].append(n)
        for f in style_files(p):
            holds.setdefault(f, n)
    lower = {n.lower(): n for n in (*ctan_only, *packages)}
    out = {}
    for name, p in miktex.items():
        there = at.get(p["ctan"], [])
        owners = collections.Counter(holds[f] for f in p["files"] if f in holds)
        same = lower.get(name.lower())
        if there:
            out[name] = same if same in there else there[0]
        elif owners and owners.most_common(1)[0][1] * 2 > len(p["files"]):
            out[name] = min(owners, key=lambda n: (-owners[n], n))
        elif same:
            out[name] = same
        elif (last := p["ctan"].rsplit("/", 1)[-1]) in lower:
            out[name] = lower[last]
    return out


def trimmed(row, least=6):
    while len(row) > least and row[-1] == 0:
        row.pop()
    return row


def plain(text):
    """A CTAN caption without its markup."""
    return html.unescape(re.sub(r"</?q>", '"', text or "")).strip() if "<" in (text or "") or "&" in (text or "") else (text or "").strip()


def topic_stats(releases):
    """The packages that joined after the first release and each topic's size per release, both by the topics
    a package has in the newest list: the catalogue tags old packages anew, which is no new package."""
    years = sorted(releases)
    now = {n: p.get("topics", "").split() for n, p in releases[years[-1]].items()}
    new = collections.Counter(t for n, ts in now.items() if n not in releases[years[0]] for t in ts)
    top = sorted(new.items(), key=lambda x: (-x[1], x[0]))
    per_year = {t: [sum(t in now.get(n, ()) for n in releases[y]) for y in years] for t, _ in top[:10]}
    return {"topics": {"new": [list(x) for x in top[:30]],
                       "note": f"Packages of TeX Live {years[-1]} that {years[0]} did not have, by the topics the catalogue gives them today. A package counts once for each of its topics."},
            "topicYears": per_year}


def differing(was, now):
    """What two revisions of a package differ in as far as a list shows it. Empty: packed anew."""
    out = ["version"] if was.get("version") != now.get("version") else []
    lists_ = {"runfiles": lambda p: sorted(p["run"]), "docfiles": lambda p: sorted(d for d, _ in p["docs"])}
    # the lists before 2025 leave out documentation and sources
    known = [k for k in BLOCKS if k == "runfiles" or was["listed"] and now["listed"]]
    out += [BLOCKS[k] for k in known if was["blocks"].get(k) != now["blocks"].get(k) or k in lists_ and lists_[k](was) != lists_[k](now)]
    described = ("short", "long", "topics", "license", "also", "contact", "ctan")
    return out + (["description"] if any(was.get(k) != now.get(k) for k in described) else [])


def ranked(counter, n=20):
    return [[k, v] for k, v in sorted(counter.items(), key=lambda x: (-x[1], x[0]))[:n] if v]


def latex_release(version):
    """The kernel's (date, patch level) in the version of TeX Live's `latex` package: `2020-10-01-PL4`."""
    m = re.fullmatch(r"(\d{4}-\d\d-\d\d)(?:[ -]PL(\d+))?", version or "")
    return (m[1], int(m[2] or 0)) if m else ""


SUCCESSOR = re.compile(r"(?i)\b(?:superseded|succeeded)(?: \w+)? by|\bobsolete\b[^.;]{0,50}\b(?:replaced|superseded) by|\bdeprecated,? in favou?r of")


def successor(name, text, names):
    """The package a description names as this one's replacement. `names` is {lower-cased name: name}."""
    for m in SUCCESSOR.finditer(text):
        for word in re.findall(r"[\w-]+", text[m.end():m.end() + 60])[:5]:
            to = names.get(word.lower())
            if to and to != name and word.lower() not in ("the", "its", "package", "successor", "new", "a", "latex", "tex"):
                return to
    return None


def readme_of(paths, folder):
    """The README of the first of `paths` that is one, below the package's own `folder` name, else None."""
    found = [f for f in paths if re.fullmatch(r"readme(\.(md|txt|en))?", f.rsplit("/", 1)[-1].lower())]
    own = [f for f in found if f.split("/")[-2:-1] == [folder]]
    return min((f.rsplit("/", 1)[-1] for f in own), key=lambda f: (len(f), f), default=None)


def installed(p, root):
    """`[[path, bytes or 0]…]` of all a package installs, at most [`TREE`], and how many there are."""
    paths = sorted(f.removeprefix("RELOC/").removeprefix("texmf-dist/") for f in [*p["run"], *(d for d, _ in p["docs"]), *p["src"]])
    size = lambda f: (Path(root, "texmf-dist", f).stat().st_size if Path(root, "texmf-dist", f).is_file() else 0) if root else 0
    return [[f, size(f)] for f in paths[:TREE]], len(paths)


def from_ctan(e, topic_at, license_at):
    """(topics, licences, page data) of a package by CTAN's own record."""
    many = lambda v: v if isinstance(v, list) else [v] if v else []
    d, folder = {}, (e.get("ctan") or {}).get("path", "")
    if re.fullmatch(r"/[\w./+@~-]+", folder) and ".." not in folder:
        d["ctan"] = folder.rstrip("/")
    version = e.get("version") or {}
    d["at"] = {k: v for k, v in (("version", str(version.get("number") or "")), ("date", str(version.get("date") or ""))) if v}
    contact = {k: e[k] for k in ("home", "repository") if isinstance(e.get(k), str) and URL.match(e[k])}
    if contact:
        d["contact"] = contact
    docs = [(x.get("href", ""), plain(x.get("details"))) for x in many(e.get("documentation")) if isinstance(x, dict)]
    docs = [(h[len("ctan:"):], label) for h, label in docs if h.startswith("ctan:/") and ".." not in h]
    d["docs"] = [[h.rsplit("/", 1)[-1], label] for h, label in docs if h.startswith(folder + "/")][:6]
    if readme := next((h for h, _ in docs if h.rsplit("/", 1)[-1].lower().startswith("readme") and h.startswith(folder + "/")), None):
        d["readme"] = readme[len(folder) + 1:]
    texts = [t.get("text") or "" if isinstance(t, dict) else str(t) for t in many(e.get("descriptions")) if not isinstance(t, dict) or t.get("language") in (None, "en")]
    long = " ".join(re.sub(r"\s+", " ", html.unescape(re.sub(r"<[^>]*>", "", t))).strip() for t in texts)
    if long:
        d["long"] = long
    return ([topic_at[t] for t in many(e.get("topics"))], [license_at[l] for l in many(e.get("license"))], {k: v for k, v in d.items() if v})


def build(releases, kernels=None, ctan=None, ctan_date="", miktex=None, miktex_date="", loaders=None, names_of=None, entries=None, root=None):
    """(index, short, text, shards) of `{year: {name: fields}}`. `kernels` is {year: (date, patch)} or {year: date},
    `ctan` the entries of the CTAN list, `miktex` MiKTeX's [`manifests`],
    `loaders` {file name: packages whose styles and classes load it} `names_of` CTAN's list of topics,
    `entries` CTAN's records of packages TeX Live has not, and `root` an installation of the newest release."""
    kernels = kernels or {}
    years = sorted(releases)
    last = releases[years[-1]]
    placed = place([c["key"] for c in ctan or []], releases, entries)
    entry_of = collections.defaultdict(list)
    for key, (where, at) in placed.items():
        if where == IN_TL:
            entry_of[at].append(key)
    titles = {c["key"]: plain(c.get("name")) for c in ctan or []}
    names = sorted(set().union(*releases.values()), key=lambda n: (n.lower(), n))
    newest = {n: next(releases[y][n] for y in reversed(years) if n in releases[y]) for n in names}
    listed = lambda key: {t for e in (entries or {}).values() for t in (e.get(key) if isinstance(e.get(key), list) else [e[key]] if e.get(key) else [])}
    topics = sorted({t for p in newest.values() for t in p.get("topics", "").split()} | listed("topics"))
    licenses = sorted({t for p in newest.values() for t in p.get("license", "").split()} | listed("license"))
    topic_at, license_at = ({v: i for i, v in enumerate(l)} for l in (topics, licenses))
    needed, uses = collections.defaultdict(list), collections.defaultdict(set)
    for n, p in last.items():
        for d in p["deps"]:
            if d in last:
                needed[d].append(n)
        for f in style_files(p, dev=False):
            users = [u for u in (loaders or {}).get(f, ()) if u != n and u in last]
            needed[n] += users
            for u in users:
                uses[u].add(n)
    every = {n.lower(): n for n in [*(c["key"] for c in ctan or []), *names]}
    needed.update({n: sorted(set(v)) for n, v in needed.items()})
    rows, text, shards = [], {}, [{} for _ in range(SHARDS)]
    totals = [{"year": y, "total": 0, "added": 0, "removed": 0, "updated": 0, "size": 0, "kinds": [0] * len(CATEGORIES), "kernel": ""} for y in years]
    for t in totals:
        k = kernels.get(t["year"]) or latex_release(releases[t["year"]].get("latex", {}).get("version", ""))
        t["kernel"], patch = (k, None) if isinstance(k, str) else k
        if patch is not None:
            t["patch"] = patch
    changes, sizes = collections.Counter(), collections.Counter()
    for name in names:
        p = newest[name]
        have = [releases[y].get(name) for y in years]
        present = updated = 0
        weight = [q.get("size", 0) + q.get("docsize", 0) if q else None for q in have]
        for i, q in enumerate(have):
            if q:
                present |= 1 << i
                totals[i]["total"] += 1
                totals[i]["size"] += weight[i]
                totals[i]["kinds"][CATEGORIES.index(q["category"])] += 1
            if i and q and have[i - 1] and q.get("rev") != have[i - 1].get("rev"):
                updated |= 1 << i
                totals[i]["updated"] += 1
            if i and q and not have[i - 1]:
                totals[i]["added"] += 1
            if i and not q and have[i - 1]:
                totals[i]["removed"] += 1
        files = style_files(p)
        size = p.get("size", 0) + p.get("docsize", 0)
        if have[-1]:
            changes[name], sizes[name] = bin(updated).count("1"), size
        rows.append(([name, present, updated, [topic_at[t] for t in p.get("topics", "").split()],
                      [license_at[t] for t in p.get("license", "").split()], size, CATEGORIES.index(p["category"]),
                      IN_TL if have[-1] else WAS, len(needed[name])], [p["short"], " ".join(files)]))
        d = {"v": [q.get("version", "") if q else None for q in have], "r": [q.get("rev") if q else None for q in have], "s": weight,
             "files": files, "run": len(p["run"]), "docs": doc_files(p), "kind": p["category"]}
        if p["long"]:
            text[name] = " ".join(p["long"])
            d["long"] = text[name]
            if to := successor(name, text[name], every):
                d["instead"] = to
        have_years = [y for y, q in zip(years, have) if q]
        d["ship"] = {"texlive": {"name": name, "since": have_years[0]}}
        if p.get("collection"):
            d["ship"]["texlive"]["collection"] = p["collection"]
        if not have[-1]:
            d["ship"]["texlive"]["until"] = have_years[-1]
            d["until"] = max(y for y, q in zip(years, have) if q)
        if entry_of[name]:
            d["key"] = min(entry_of[name], key=lambda k: (k.lower() != name.lower(), k))
        path = p.get("ctan", "")
        if CTAN.match(path) and ".." not in path:
            d["ctan"] = path.rstrip("/")
            if readme := readme_of([f for f, _ in p["docs"]], name):
                d["readme"] = readme
        deps = [x for x in p["deps"] if x in newest]
        if deps:
            d["deps"] = deps
        if needed[name]:
            d["needed"] = needed[name]
        if uses[name]:
            d["uses"] = sorted(uses[name])
        if have[-1]:
            d["tree"], d["treeAll"] = installed(p, root)
        for key in ("catalogue", "also"):
            if p.get(key):
                d[key] = p[key]
        contact = {k: p["contact"][k] for k in CONTACTS if URL.match(p["contact"].get(k, ""))}
        if contact:
            d["contact"] = contact
        d["n"] = [len(q["run"]) if q else None for q in have]  # the older lists have no other files
        if entry_of[name] and (title := titles.get(d["key"], "")).lower() != name.lower():
            d["title"] = title
        d["ch"] = {i: differing(have[i - 1], have[i]) for i in range(1, len(years)) if updated >> i & 1}
        # the .sty and .cls a release brought or dropped
        changed = {}
        for i in range(1, len(years)):
            if have[i] and have[i - 1]:
                now, was = set(style_files(have[i])), set(style_files(have[i - 1]))
                if now != was:
                    changed[i] = [sorted(now - was), sorted(was - now)]
        if changed:
            d["fc"] = changed
        shards[shard(name)][name] = d
    # a CTAN entry whose package is gone has that package's row already
    lower = {n.lower() for n in names}
    for c in ctan or []:
        where, at = placed[c["key"]]
        if where == IN_TL or c["key"].lower() in lower:
            continue
        rows.append(([c["key"], 0, 0, [], [], 0, CTAN_ONLY, where, 0, 0, 1], [plain(c.get("caption")), ""]))
        d = {"key": c["key"], "kind": "CTAN"}
        if e := (entries or {}).get(c["key"]):
            rows[-1][0][3], rows[-1][0][4], more = from_ctan(e, topic_at, license_at)
            d |= more
            if d.get("long"):
                text[c["key"]] = d["long"]
            if to := successor(c["key"], d.get("long", ""), every):
                d["instead"] = to
        if where == PART:
            d["ship"] = {"texlive": {"name": at, "in": at}}
        if where != ONLY:
            d["in" if where == PART else "until"] = at
        shards[shard(c["key"])].setdefault(c["key"], d)
    dists = [{"name": "TeX Live", "key": "texlive", "version": str(years[-1]), "packages": len(last)}]
    if miktex:
        found = matched(miktex, newest, [r[0] for r, _ in rows if r[6] == CTAN_ONLY])
        for key, e in (entries or {}).items():
            if (m := e.get("miktex")) in miktex and shard_has(shards, key):
                found.setdefault(m, key)
        row_of = {r[0]: r for r, _ in rows}
        for name, to in sorted(found.items(), key=lambda x: (x[0].lower() != x[1].lower(), x)):  # its own name first
            time = miktex[name]["time"]
            entry = {"name": name, **({"date": f"{datetime.datetime.fromtimestamp(time, datetime.timezone.utc):%Y-%m-%d}"} if time else {})}
            shards[shard(to)][to].setdefault("ship", {}).setdefault("miktex", entry)
            row_of[to] += [0] * (12 - len(row_of[to]))
            row_of[to][11] = 1
        dists.append({"name": "MiKTeX", "key": "miktex", "version": miktex_date, "packages": len(miktex), "matched": len(found),
                      "rows": len(set(found.values()))})
    rows.sort(key=lambda r: (r[0][0].lower(), r[0][0]))
    folders = collections.Counter(f for p in last.values() for f in {x.split("/")[2] for x in p["run"] if re.match(r"texmf-dist/tex/[^/]+/", x)})
    rank = {n: i for i, n in enumerate(r[0] for r, _ in rows)}
    lists_ = {"folders": {f: sorted(rank[n] for n, p in last.items() if any(x.startswith(f"texmf-dist/tex/{f}/") for x in p["run"])) for f, _ in ranked(folders, 12)}}
    stats = {**topic_stats(releases), "folders": dict(ranked(folders, 12)),
             "licenses": ranked(collections.Counter(l for p in last.values() for l in p.get("license", "").split())),
             "needed": ranked({n: len(v) for n, v in needed.items()}), "changed": ranked(changes), "largest": ranked(sizes)}
    stats["map"] = texmap.place({n: len(v) for n, v in needed.items() if n in last}, uses)
    stats["instead"] = sorted(([n, d["instead"], len(needed.get(n, ()))] for shard in shards for n, d in shard.items() if "instead" in d), key=lambda x: (-x[2], x[0]))
    still = lambda n: releases[years[0]].get(n, {}).get("version") and all(releases[y].get(n, {}).get("version") == last[n].get("version") for y in years)
    stats["old"] = [[n, len(needed[n]), releases[years[0]][n]["version"]] for n in sorted(last, key=lambda n: (-len(needed[n]), n)) if needed[n] and still(n)][:30]
    index = {"schema": 2, "years": years, "releases": totals, "topics": topics, "licenses": licenses, "shards": SHARDS,
             "sources": ["texlive", "ctan"], "dists": dists, "packages": [trimmed(r) for r, _ in rows], "stats": stats, "lists": lists_}
    if names_of:
        details = {t["key"]: re.sub(r"\s+", " ", plain(t.get("details"))) for t in names_of}
        index["topicNames"] = [(d := details.get(t, ""))[:1].upper() + d[1:] for t in topics]
    if ctan:
        where = collections.Counter(w for w, _ in placed.values())
        index["ctan"] = {"date": ctan_date, "total": len(placed), "tl": where[IN_TL], "part": where[PART], "was": where[WAS], "only": where[ONLY]}
    return index, [s for _, s in rows], text, shards


def optional(shards, sources, newest):
    """Fills `when` {package it loads: the option that does, else the test, `\\ifpdf`} beside `uses`, for those no plain
    load names in the sources."""
    holder = {f: n for n, p in newest.items() for f in style_files(p, dev=False)}
    for name, of in (sources.get("when") or {}).items():
        d = shards[shard(name)].get(name, {})
        when, plain_ = {}, {holder.get(f) for files in sources["loads"].get(name, {}).values() for f in files if f not in of}
        for f, how in of.items():
            n = holder.get(f)
            if n in d.get("uses", ()) and n not in plain_:
                when[n] = how if when.get(n, how) == how else f"{when[n]}, {how}"
        if when:
            d["when"] = when


def last_versions(index, shards, sources, entries):
    """Fills each row's year of the last version: the newest date its files give themselves, or CTAN's date of it. 0: unknown."""
    for row in index["packages"]:
        entry = entries.get(row[0]) or {}
        version = entry.get("version") if isinstance(entry.get("version"), dict) else {}
        given = sources["ctan"].get(shards[shard(row[0])].get(row[0], {}).get("key"), "") or version.get("date") or ""
        found = re.match(r"(19[89]\d|20\d\d)\b", given)
        year = max(sources["made"].get(row[0], 0), int(found[1]) if found and int(found[1]) <= index["years"][-1] else 0)
        # a file may keep its date while the package goes on: a new version is at least of the year before its release
        d = shards[shard(row[0])].get(row[0], {})
        moved = lambda of: [y for y, was, now in zip(index["years"][1:], of, of[1:]) if was and now and was != now]
        versions, revisions = d.get("v") or [], d.get("r") or []
        if year and (new := max(moved(versions), default=0)) > year + 1:
            year = new
        # without a version a revision says so too, but the newest release has a new one for most packages
        elif year and not any(versions[-1:]) and any(y > year + 1 for y in moved(revisions[:-1])):
            year = 0
        row += [0] * (13 - len(row)) if year else []
        if year:
            row[12] = year


def shard_has(shards, name):
    return name in shards[shard(name)]


def dump(value):
    return (json.dumps(value, ensure_ascii=False, separators=(",", ":"), sort_keys=True) + "\n").encode()


def word_index(kept, year, index, short, text, more):
    """The files of [`texwords.index`] over the texts `texwords.py` kept in the folder `kept`, if it ran, the descriptions and the commands."""
    import texwords
    kept = Path(kept, f"words-{year}.json.gz")
    texts = json.loads(gzip.decompress(kept.read_bytes())) if kept.exists() else {}
    for n, long in text.items():
        texts.setdefault(n, {})["long"] = " ".join(long) if isinstance(long, list) else long
    for f, page in more.items():
        if f.startswith("p/"):
            texts.setdefault(f[2:-5], {})["commands"] = [[c["n"], c["doc"]] for c in json.loads(page).get("cmds", []) if c.get("doc")]
    topics, spelled = index["topics"], index.get("topicNames") or [""] * len(index["topics"])
    rows = [(r[0], short[i][0] or "", [topics[t] for t in r[3]]) for i, r in enumerate(index["packages"])]
    return texwords.index(rows, texts, {t: f"{t} {d}" for t, d in zip(topics, spelled)})


def write(directory, out, kernels=None, ctan=None, ctan_date="", sat=None, miktex=None, miktex_date="", names_of=None, root=None, words=None):
    """The data files under `out`, `{file name: bytes}` as written. `sat` is the folder of
    satex's results (`texdb.results`), `words` that of the manuals' texts, else `sat` too."""
    found = releases_in(directory)
    if not found:
        raise FileNotFoundError(f"no YEAR.gz or YEAR.tlpdb in {directory}")
    releases = {y: read(p) for y, p in found.items()}
    import texdb
    got = texdb.results(sat, releases) if sat else None
    index, short, text, shards = build(releases, kernels, ctan, ctan_date, miktex, miktex_date,
                                       got and texdb.loaders(got["sources"]["loads"], got["static"]["loads"]), names_of, got and got["entries"], root)
    lists_ = index.pop("lists")
    if got:
        last_versions(index, shards, got["sources"], got["entries"])
        optional(shards, got["sources"], releases[max(releases)])
    more = {}
    if got:
        index["short"] = short  # a package from outside adds to both
        more = {n: dump(v) for n, v in texdb.export(got, releases, index, shards, lists_).items()}
        del index["short"]
        more |= {n: dump(v) for n, v in word_index(words or sat, max(releases), index, short, text, more).items()}
    files = {"index.json": dump(index), "short.json": dump(short), "text.json": dump(text), "lists.json": dump(lists_),
             **{f"d-{i}.json": dump(s) for i, s in enumerate(shards)}, **more}
    out = Path(out)
    for name, data in sorted(files.items(), key=lambda f: f[0] == "index.json"):  # the last: a preview reloads by it
        (out / name).parent.mkdir(parents=True, exist_ok=True)
        (out / name).write_bytes(data)
    return files


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("directory", type=Path)
    ap.add_argument("out", type=Path)
    ap.add_argument("--kernel", action="append", default=[], metavar="YEAR=DATE")
    ap.add_argument("--ctan", type=Path, help="the CTAN package list")
    ap.add_argument("--topics", type=Path, help="CTAN's list of topics")
    ap.add_argument("--root", type=Path, help="an installation of the newest release, for the sizes of files")
    ap.add_argument("--sat", type=Path, help="the folder scripts/texdb.py collects into")
    ap.add_argument("--miktex", type=Path, help="MiKTeX's package-manifests.ini")
    args = ap.parse_args()
    files = write(args.directory, args.out, {int(y): d for y, d in (k.split("=", 1) for k in args.kernel)},
                  json.loads(args.ctan.read_bytes()) if args.ctan else None, sat=args.sat,
                  miktex=manifests(args.miktex.read_text(errors="replace")) if args.miktex else None,
                  names_of=json.loads(args.topics.read_bytes()) if args.topics else None, root=args.root)
    for name in ("index.json", "short.json", "text.json", "names.json"):
        if name in files:
            print(f"{name}: {len(files[name])} bytes, {len(gzip.compress(files[name], 9, mtime=0))} gzipped", file=sys.stderr)
    index = json.loads(files["index.json"])
    print(json.dumps({"releases": index["releases"][-1], "ctan": index.get("ctan"), "dists": index["dists"]}), file=sys.stderr)


if __name__ == "__main__":
    main()
