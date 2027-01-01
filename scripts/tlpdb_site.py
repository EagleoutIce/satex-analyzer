#!/usr/bin/env python3
"""Turns one `texlive.tlpdb` per TeX Live release into the data of the site's TeX Live page.

    tlpdb_site.py DIR OUT [--kernel YEAR=DATE ...] [--ctan packages.json]

DIR holds YEAR.gz (or YEAR.tlpdb). OUT gets index.json and files.json (the first download), short.json (one line per
package), text.json (long descriptions, loaded for a search by a phrase) and d-N.json (package details, by
name hash). `--ctan` is the list https://ctan.org/json/2.0/packages: each entry gets a row too.
The same input gives the same bytes.
"""

import contextlib
import argparse
import collections
import datetime
import gzip
import html
import html.parser
import json
import re
import sys
from pathlib import Path

import texmap
import texwords
from pkgdb import superseded, tagging
from pkgdb.begin import satex_of, satex_option
from pkgdb.export import export
from pkgdb.kinds import kinds, reads
from pkgdb.pack import results
from pkgdb.package_pages import users_of
from pkgdb.schema import (
    ANALYZED,
    Answer,
    CTAN_ONLY,
    Column,
    DECIDED,
    field,
    fill,
    IN_TL,
    KINDS,
    ONLY,
    PART,
    ENGINES,
    PROGRAMS,
    SHARDS,
    WAS,
    shard_of,
)
from pkgdb.tree import own_tex
from pkgdb.tlpdb import CATEGORIES, URL, differing, doc_files, manifests, place, ranked, releases_of, style_files

TREE = 300  # files listed of a package


CONTACTS = ("home", "repository", "bugs", "support", "announce", "development")


CTAN = re.compile(r"^/[\w.+\-/]*$")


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
    return (
        html.unescape(re.sub(r"</?q>", '"', text or "")).strip()
        if "<" in (text or "") or "&" in (text or "")
        else (text or "").strip()
    )


class Described(html.parser.HTMLParser):
    """A description of the catalogue as text: an empty line between paragraphs, `- ` before the items of a list."""

    def __init__(self, markup):
        super().__init__()
        self.pieces = [""]
        self.feed(markup)
        self.close()

    def handle_starttag(self, tag, attrs):
        if tag in ("p", "ul", "ol", "li", "dt", "dd", "br", "pre"):
            self.pieces.append("- " if tag == "li" else "")
        elif tag == "q":
            self.pieces[-1] += '"'

    def handle_endtag(self, tag):
        if tag == "q":
            self.pieces[-1] = self.pieces[-1].rstrip() + '"'
        elif tag in ("p", "ul", "ol", "li"):
            self.pieces.append("")

    def handle_data(self, data):
        self.pieces[-1] += data

    def text(self):
        lines = [re.sub(r"\s+", " ", piece).strip() for piece in self.pieces]
        kept = [line for line in lines if line not in ("", "-")]
        return "".join(("\n" if line.startswith("- ") else "\n\n") + line for line in kept).strip()


def many(v):
    return v if isinstance(v, list) else [v] if v else []


def description(entry):
    """The English descriptions of a record of the catalogue."""
    given = [t if isinstance(t, dict) else {"text": str(t)} for t in many(entry.get("descriptions"))]
    return "\n\n".join(Described(t.get("text") or "").text() for t in given if t.get("language") in (None, "en"))


def topic_stats(releases):
    """The packages that joined after the first release and each topic's size per release, both by the topics
    a package has in the newest list: the catalogue tags old packages anew, which is no new package."""
    years = sorted(releases)
    now = {n: p.get("topics", "").split() for n, p in releases[years[-1]].items()}
    new = collections.Counter(t for n, ts in now.items() if n not in releases[years[0]] for t in ts)
    top = sorted(new.items(), key=lambda x: (-x[1], x[0]))
    per_year = {t: [sum(t in now.get(n, ()) for n in releases[y]) for y in years] for t, _ in top[:10]}
    return {
        "topics": {
            "new": [list(x) for x in top[:30]],
            "note": (
                f"Packages of TeX Live {years[-1]} that {years[0]} did not have, by the topics the catalogue gives "
                f"them today. A package counts once for each of its topics."
            ),
        },
        "topicYears": per_year,
    }


def latex_release(version):
    """The kernel's (date, patch level) in the version of TeX Live's `latex` package: `2020-10-01-PL4`."""
    m = re.fullmatch(r"(\d{4}-\d\d-\d\d)(?:[ -]PL(\d+))?", version or "")
    return (m[1], int(m[2] or 0)) if m else ""


def readme_of(paths, folder):
    """The README of the first of `paths` that is one, below the package's own `folder` name, else None."""
    found = [f for f in paths if re.fullmatch(r"readme(\.(md|txt|en))?", f.rsplit("/", 1)[-1].lower())]
    own = [f for f in found if f.split("/")[-2:-1] == [folder]]
    return min((f.rsplit("/", 1)[-1] for f in own), key=lambda f: (len(f), f), default=None)


def installed(p, root):
    """`[[path, bytes or 0]…]` of all a package installs."""
    paths = sorted(
        f.removeprefix("texmf-dist/") for f in [*p["run"], *(d for d, _ in p["docs"]), *p["src"]]
    )
    size = lambda f: (
        (Path(root, "texmf-dist", f).stat().st_size if Path(root, "texmf-dist", f).is_file() else 0) if root else 0
    )
    return [[f, size(f)] for f in paths]


def from_ctan(e, topic_at, license_at):
    """(topics, licences, page data) of a package by CTAN's own record."""
    d, folder = {}, (e.get("ctan") or {}).get("path", "")
    if re.fullmatch(r"/[\w./+@~-]+", folder) and ".." not in folder:
        d["ctan"] = folder.rstrip("/")
    version = e.get("version") or {}
    d["at"] = {
        k: v for k, v in (("version", str(version.get("number") or "")), ("date", str(version.get("date") or ""))) if v
    }
    contact = {k: e[k] for k in ("home", "repository") if isinstance(e.get(k), str) and URL.match(e[k])}
    if contact:
        d["contact"] = contact
    docs = [(x.get("href", ""), plain(x.get("details"))) for x in many(e.get("documentation")) if isinstance(x, dict)]
    docs = [(h[len("ctan:") :], label) for h, label in docs if h.startswith("ctan:/") and ".." not in h]
    d["docs"] = [[h.rsplit("/", 1)[-1], label] for h, label in docs if h.startswith(folder + "/")][:6]
    if readme := next(
        (h for h, _ in docs if h.rsplit("/", 1)[-1].lower().startswith("readme") and h.startswith(folder + "/")), None
    ):
        d["readme"] = readme[len(folder) + 1 :]
    if long := description(e):
        d["long"] = long
    return (
        [topic_at[t] for t in many(e.get("topics"))],
        [license_at[l] for l in many(e.get("license"))],
        {k: v for k, v in d.items() if v},
    )


def build(
    releases,
    kernels=None,
    ctan=None,
    ctan_date="",
    miktex=None,
    miktex_date="",
    users=None,
    names_of=None,
    entries=None,
    root=None,
):
    """(index, short, text, shards) of `{year: {name: fields}}`. `kernels` is {year: (date, patch)} or {year: date},
    `ctan` the entries of the CTAN list, `miktex` MiKTeX's [`manifests`],
    `users` {package: `[`users_of`]`}, `names_of` CTAN's list of topics,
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
    listed = lambda key: {
        t
        for e in (entries or {}).values()
        for t in (e.get(key) if isinstance(e.get(key), list) else [e[key]] if e.get(key) else [])
    }
    topics = sorted({t for p in newest.values() for t in p.get("topics", "").split()} | listed("topics"))
    licenses = sorted({t for p in newest.values() for t in p.get("license", "").split()} | listed("license"))
    topic_at, license_at = ({v: i for i, v in enumerate(l)} for l in (topics, licenses))
    needed, uses = collections.defaultdict(list), collections.defaultdict(set)
    for n, p in last.items():
        for d in p["deps"]:
            if d in last:
                needed[d].append(n)
        for user in (users or {}).get(n, {}):
            needed[n].append(user)
            uses[user].add(n)
    needed.update({n: sorted(set(v)) for n, v in needed.items()})
    rows, text, shards = [], {}, [{} for _ in range(SHARDS)]
    totals = [
        {
            "year": y,
            "total": 0,
            "added": 0,
            "removed": 0,
            "updated": 0,
            "size": 0,
            "kinds": [0] * len(CATEGORIES),
            "kernel": "",
        }
        for y in years
    ]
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
        rows.append(
            (
                [
                    name,
                    present,
                    updated,
                    [topic_at[t] for t in p.get("topics", "").split()],
                    [license_at[t] for t in p.get("license", "").split()],
                    size,
                    CATEGORIES.index(p["category"]),
                    IN_TL if have[-1] else WAS,
                    len(needed[name]),
                ],
                [p["short"], " ".join(files)],
            )
        )
        d = {
            "v": [q.get("version", "") if q else None for q in have],
            "r": [q.get("rev") if q else None for q in have],
            "s": weight,
            "files": files,
            "run": len(p["run"]),
            "docs": doc_files(p),
            "kind": p["category"],
        }
        if p["long"]:
            text[name] = " ".join(p["long"])
            d["long"] = text[name]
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
            d["tree"] = installed(p, root)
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
        shards[shard_of(name)][name] = d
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
        if where == PART:
            d["ship"] = {"texlive": {"name": at, "in": at}}
        if where != ONLY:
            d["in" if where == PART else "until"] = at
        shards[shard_of(c["key"])].setdefault(c["key"], d)
    dists = [{"name": "TeX Live", "key": "texlive", "version": str(years[-1]), "packages": len(last)}]
    if miktex:
        found = matched(miktex, newest, [r[0] for r, _ in rows if r[Column.CATEGORY] == CTAN_ONLY])
        for key, e in (entries or {}).items():
            if (m := e.get("miktex")) in miktex and shard_has(shards, key):
                found.setdefault(m, key)
        row_of = {r[0]: r for r, _ in rows}
        for name, to in sorted(found.items(), key=lambda x: (x[0].lower() != x[1].lower(), x)):  # its own name first
            time = miktex[name]["time"]
            entry = {
                "name": name,
                **(
                    {"date": f"{datetime.datetime.fromtimestamp(time, datetime.timezone.utc):%Y-%m-%d}"} if time else {}
                ),
            }
            shards[shard_of(to)][to].setdefault("ship", {}).setdefault("miktex", entry)
            fill(row_of[to], Column.MIKTEX, 1)
        dists.append(
            {
                "name": "MiKTeX",
                "key": "miktex",
                "version": miktex_date,
                "packages": len(miktex),
                "matched": len(found),
                "rows": len(set(found.values())),
            }
        )
    rows.sort(key=lambda r: (r[0][0].lower(), r[0][0]))
    folders = collections.Counter(
        f for p in last.values() for f in {x.split("/")[2] for x in p["run"] if re.match(r"texmf-dist/tex/[^/]+/", x)}
    )
    rank = {n: i for i, n in enumerate(r[0] for r, _ in rows)}
    lists_ = {
        "folders": {
            f: sorted(rank[n] for n, p in last.items() if any(x.startswith(f"texmf-dist/tex/{f}/") for x in p["run"]))
            for f, _ in ranked(folders, 12)
        }
    }
    stats = {
        **topic_stats(releases),
        "folders": dict(ranked(folders, 12)),
        "licenses": ranked(collections.Counter(l for p in last.values() for l in p.get("license", "").split())),
        "needed": ranked({n: len(v) for n, v in needed.items()}),
        "changed": ranked(changes),
        "largest": ranked(sizes),
    }
    stats["map"] = texmap.place({n: len(v) for n, v in needed.items() if n in last}, uses)
    still = lambda n: releases[years[0]].get(n, {}).get("version") and all(
        releases[y].get(n, {}).get("version") == last[n].get("version") for y in years
    )
    stats["old"] = [
        [n, len(needed[n]), releases[years[0]][n]["version"]]
        for n in sorted(last, key=lambda n: (-len(needed[n]), n))
        if needed[n] and still(n)
    ][:30]
    index = {
        "schema": 2,
        "years": years,
        "releases": totals,
        "topics": topics,
        "licenses": licenses,
        "shards": SHARDS,
        "sources": ["texlive", "ctan"],
        "dists": dists,
        "packages": [trimmed(r) for r, _ in rows],
        "stats": stats,
        "lists": lists_,
    }
    if names_of:
        details = {t["key"]: re.sub(r"\s+", " ", plain(t.get("details"))) for t in names_of}
        index["topicNames"] = [(d := details.get(t, ""))[:1].upper() + d[1:] for t in topics]
    if ctan:
        where = collections.Counter(w for w, _ in placed.values())
        index["ctan"] = {
            "date": ctan_date,
            "total": len(placed),
            "tl": where[IN_TL],
            "part": where[PART],
            "was": where[WAS],
            "only": where[ONLY],
        }
    return index, [s for _, s in rows], text, shards


def optional(shards, users):
    """Fills `when` {package it loads: the option that does} beside `uses`, for those no load without one names."""
    for name, of in users.items():
        for user, option in of.items():
            if option:
                shards[shard_of(user)][user].setdefault("when", {})[name] = option


def replaced(index, shards, lists_, text):
    """`stats.instead`: `[old, the end of its chain of successors, how many packages need the old one, since which
    year or ""]`, `insteadTorn` those whose sources contradict one another. Each page gets `instead` with
    `insteadSince` and `insteadBy`, who says so, and a successor `replaces`. `superseded` in lists.json: the rows that load
    one of the old ones."""
    names = {n.lower(): n for shard_ in shards for n in shard_}
    edges = []
    for row, said in zip(index["packages"], text):
        edges += superseded.described(row[0], said, names)
    of, torn = superseded.settled(edges)
    needs = {r[0]: field(r, Column.NEEDED_BY) for r in index["packages"]}
    rows = [[old, new, needs[old], since] for old, (new, since, _) in of.items()]
    index["stats"]["instead"] = sorted(rows, key=lambda r: (-r[2], r[0]))
    if torn:
        index["stats"]["insteadTorn"] = torn
    rank = {row[0]: i for i, row in enumerate(index["packages"])}
    users = {user for old in of for user in shards[shard_of(old)].get(old, {}).get("needed", ())}
    lists_["superseded"] = sorted(rank[user] for user in users - set(of) if user in rank)
    for old, (new, since, by) in of.items():
        if old in shards[shard_of(old)]:
            shards[shard_of(old)][old] |= {
                "instead": new,
                "insteadBy": by,
                **({"insteadSince": since} if since else {}),
            }
        if new in shards[shard_of(new)]:
            shards[shard_of(new)][new].setdefault("replaces", []).append(old)


def shortened(shards):
    """The files of the packages that install more than [`TREE`], `{package: all of them}`: their details keep the
    first ones, and as `treeAll` how many there are."""
    long = {name: d for shard in shards for name, d in shard.items() if len(d.get("tree", ())) > TREE}
    whole = {name: d["tree"] for name, d in long.items()}
    for d in long.values():
        d["tree"], d["treeAll"] = d["tree"][:TREE], len(d["tree"])
    return whole


def catalogued(index, shards, lists_, text, kept, last):
    """What CTAN's catalogue says of a package, on its page: `authors` `[[name, 1 while he maintains it]]`,
    `copyright`, `contact`, the titles of its documentation; and `people` `{name: [rows]}` in lists.json."""
    people = collections.defaultdict(list)
    for i, row in enumerate(index["packages"]):
        d = shards[shard_of(row[0])].get(row[0], {})
        e = kept["packages"].get(d.get("key") or last.get(row[0], {}).get("catalogue") or row[0])
        if not e:
            continue
        authors = [
            [name, int(bool(a.get("active")))]
            for a in e.get("authors", ())
            if (name := kept["people"].get(a.get("id")))
        ]
        if said := description(e):
            text[row[0]] = d["long"] = said
        if authors:
            d["authors"] = authors
            for name, _ in authors:
                people[name].append(i)
        if held := [
            " ".join(x for x in (c.get("year"), c.get("owner")) if x)
            for c in e.get("copyright") or []
            if isinstance(c, dict)
        ]:
            d["copyright"] = held[:6]
        links = {
            k: e[k]
            for k in ("home", "bugs", "support", "announcements", "repository", "development")
            if isinstance(e.get(k), str) and URL.match(e[k])
        }
        if links:
            d["contact"] = links | d.get("contact", {})
        if number := (e.get("version") or {}).get("number"):
            d["onCtan"] = number
        if date := (e.get("version") or {}).get("date"):
            d.setdefault("at", {}).setdefault("date", date)
    if people:
        lists_["people"] = dict(sorted(people.items()))


def by_kind(index, shards, lists_, runs, releases):
    """Each row's kind, an index into `kinds` (-1: not known), the formats it is for, a mask over `formats` (0: not
    known), and those with an engine that can load a file of it, a mask over `engines`, which has `[format, programs,
    whether satex reads it]`. `programs` has `[engine, its programs, how many packages it loads]`, and `answered` in
    `stats` is how many packages an engine has answered for. `runs` {package CTAN alone has: the files its runs began with}. All
    kinds of one are in its page's `kinds`."""
    known, release = {}, releases[max(releases)]
    for year in sorted(releases):
        known |= {name: kinds(package) for name, package in releases[year].items()}
    for name, files in runs.items():
        endings = {Path(f).suffix for f in files}
        its = [k for k, ending in (("class", ".cls"), ("package", ".sty")) if ending in endings]
        if its and name not in known:
            known[name] = [its, ["latex"]]
    index["columns"] = [column.name.lower() for column in Column]
    asked = lists_["engines"]
    loads = lambda programs: {row for p in programs for row in asked.get(p, {}).get(Answer.LOADS, ())}
    index["engines"] = [[form, programs, int(form in ANALYZED)] for form, programs in PROGRAMS.items()]
    index["programs"] = [[engine, programs, len(loads(programs))] for engine, programs in ENGINES.items()]
    answered = {row for of in asked.values() for answer in DECIDED for row in of.get(answer, ())}
    index["stats"]["answered"] = len(answered)
    index["kinds"], index["formats"] = list(KINDS), sorted({f for _, fs in known.values() for f in fs})
    for row in index["packages"]:
        name = row[Column.NAME]
        its, formats = known.get(name, ([], []))
        own = own_tex(release[name]) if name in release else []
        loadable = ["latex"] if name in runs else [form for form in PROGRAMS if any(reads(form, file) for file in own)]
        fill(row, Column.KIND, index["kinds"].index(its[0]) if its else -1)
        fill(row, Column.FORMATS, sum(1 << index["formats"].index(f) for f in formats))
        fill(row, Column.LOADABLE, sum(1 << list(PROGRAMS).index(f) for f in loadable))
        if len(its) > 1 and name in shards[shard_of(name)]:
            shards[shard_of(name)][name]["kinds"] = its


def day_of(year, dates):
    """The newest of `dates` in `year`, in days since 1970. 0: none of them names a day of that year."""
    days = [0]
    for date in dates:
        if found := re.match(r"(\d{4})[-/](\d\d)[-/](\d\d)(?!\d)", date or ""):
            y, month, day = map(int, found.groups())
            with contextlib.suppress(ValueError):
                if y == year:
                    days.append((datetime.date(y, month, day) - datetime.date(1970, 1, 1)).days)
    return max(days)


def last_versions(index, shards, entries):
    """Fills each row's year of the last version: the newest date its files give themselves, or CTAN's date of it. 0:
    unknown. Where the newest release names no version, it is CTAN's."""
    for row in index["packages"]:
        d = shards[shard_of(row[0])].get(row[0], {})
        entry = entries.get(d.get("key")) or entries.get(row[0]) or {}
        version = entry.get("version") if isinstance(entry.get("version"), dict) else {}
        given = version.get("date") or ""
        found = re.match(r"(19[89]\d|20\d\d)\b", given)
        stated = [int(date[:4]) for date in d.get("d", ()) if date]
        year = max([0, *stated, *([int(found[1])] if found and int(found[1]) <= index["years"][-1] else [])])
        # a file may keep its date while the package goes on: a new version is at least of the year before its release
        moved = lambda of: [y for y, was, now in zip(index["years"][1:], of, of[1:]) if was and now and was != now]
        versions, revisions = d.get("v") or [], d.get("r") or []
        if versions and versions[-1] == "":
            versions[-1] = version.get("number") or ""
        if year and (new := max(moved(versions), default=0)) > year + 1:
            year = new
        # without a version a revision says so too, but the newest release has a new one for most packages
        elif year and not any(versions[-1:]) and any(y > year + 1 for y in moved(revisions[:-1])):
            year = 0
        if year:
            fill(row, Column.YEAR, year)
            if changed := day_of(year, [*d.get("d", ()), given]):
                fill(row, Column.CHANGED, changed)


def shard_has(shards, name):
    return name in shards[shard_of(name)]


def dump(value):
    return (json.dumps(value, ensure_ascii=False, separators=(",", ":"), sort_keys=True) + "\n").encode()


def mentions(packages, text):
    """`{command: rows}` of the packages whose descriptions name it."""
    out = collections.defaultdict(list)
    for i, (name, *_) in enumerate(packages):
        said = text.get(name, "")
        for command in sorted(set(re.findall(r"\\[A-Za-z@]+", said if isinstance(said, str) else " ".join(said)))):
            out[command.lower()].append(i)
    return dict(out)


def word_index(manuals, index, shards, short, text, more):
    """The files of [`texwords.index`] over what is `noted` of the `manuals`, the descriptions and the commands. Each
    package's detail gets its `manual` and the commands that one tells of, `told`."""
    texts = {n: {"long": " ".join(long) if isinstance(long, list) else long} for n, long in text.items()}
    for f, page in more.items():
        if f.startswith("p/"):
            name, commands = f[2:-5].replace("~", "/"), json.loads(page).get("cmds", [])
            texts.setdefault(name, {})["commands"] = [[c["n"], c["doc"]] for c in commands if c.get("doc")]
            names = {c["n"] for c in commands}
            if told := [n for n in manuals.get(name, {}).get("told", ()) if n in names]:
                shards[shard_of(name)][name]["told"] = told[: texwords.TOLD]
    for name, of in manuals.items():
        if of["manual"] and shard_has(shards, name):
            shards[shard_of(name)][name]["manual"] = of["manual"]
    topics, spelled = index["topics"], index.get("topicNames") or [""] * len(index["topics"])
    rows = [(r[0], short[i][0] or "", [topics[t] for t in r[3]]) for i, r in enumerate(index["packages"])]
    return texwords.index(rows, manuals, texts, {t: f"{t} {d}" for t, d in zip(topics, spelled)})


def write(
    satex,
    directory,
    out,
    kernels=None,
    ctan=None,
    ctan_date="",
    sat=None,
    miktex=None,
    miktex_date="",
    names_of=None,
    root=None,
    tagged=None,
):
    """The data files under `out`, `{file name: bytes}` as written. `sat` is the folder of
    satex's results (`results`), `tagged` what [`tagging.statuses`] gave."""
    releases = releases_of(satex, directory)
    if not releases:
        raise FileNotFoundError(f"no YEAR.gz or YEAR.tlpdb in {directory}")
    got = results(sat, releases) if sat else None
    users = users_of(got["pages"], releases[max(releases)]) if got else {}
    if tagged:
        tagging.told(releases, got and got["catalogue"]["packages"], tagged, style_files)
    index, short, text, shards = build(
        releases,
        kernels,
        ctan,
        ctan_date,
        miktex,
        miktex_date,
        users,
        names_of,
        got and got["catalogue"]["packages"],
        root,
    )
    lists_ = index.pop("lists")
    if got:
        optional(shards, users)
    replaced(
        index,
        shards,
        lists_,
        [
            f"{s[0] or ''}. {of if isinstance(of := text.get(r[0], ''), str) else ' '.join(of)}"
            for r, s in zip(index["packages"], short)
        ],
    )
    more = {f"files/{name}.json": dump(tree) for name, tree in shortened(shards).items()}
    if got:
        index["short"] = short  # a package from outside adds to both
        more |= {n: dump(v) for n, v in export(got, releases, index, shards, lists_).items()}
        del index["short"]
        last_versions(index, shards, got["catalogue"]["packages"])
        more |= {n: dump(v) for n, v in word_index(got["manuals"], index, shards, short, text, more).items()}
        catalogued(index, shards, lists_, text, got["catalogue"], releases[max(releases)])
        starts = {name: page["files"] for name, page in got["ctan"].items()}
        by_kind(index, shards, lists_, starts, releases)
    for row, (said, _) in zip(index["packages"], short):
        if said and shard_has(shards, row[0]):
            shards[shard_of(row[0])][row[0]]["short"] = said
    if named := mentions(index["packages"], text):
        lists_["mentions"] = named
    files = {
        "index.json": dump(index),
        "short.json": dump([said or "" for said, _ in short]),
        "files.json": dump([names for _, names in short]),
        "text.json": dump(text),
        "lists.json": dump(lists_),
        **{f"d-{i}.json": dump(s) for i, s in enumerate(shards)},
        **more,
    }
    out = Path(out)
    for name, data in sorted(files.items(), key=lambda f: f[0] == "index.json"):  # the last: a preview reloads by it
        (out / name).parent.mkdir(parents=True, exist_ok=True)
        (out / name).write_bytes(data)
    return files


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    satex_option(ap)
    ap.add_argument("directory", type=Path)
    ap.add_argument("out", type=Path)
    ap.add_argument("--kernel", action="append", default=[], metavar="YEAR=DATE")
    ap.add_argument("--ctan", type=Path, help="the CTAN package list")
    ap.add_argument("--topics", type=Path, help="CTAN's list of topics")
    ap.add_argument("--root", type=Path, help="an installation of the newest release, for the sizes of files")
    ap.add_argument("--sat", type=Path, help="the folder scripts/texdb.py collects into")
    ap.add_argument("--miktex", type=Path, help="MiKTeX's package-manifests.ini")
    args = ap.parse_args()
    files = write(
        satex_of(args.satex),
        args.directory,
        args.out,
        {int(y): d for y, d in (k.split("=", 1) for k in args.kernel)},
        json.loads(args.ctan.read_bytes()) if args.ctan else None,
        sat=args.sat,
        miktex=manifests(args.miktex.read_text(errors="replace")) if args.miktex else None,
        names_of=json.loads(args.topics.read_bytes()) if args.topics else None,
        root=args.root,
    )
    for name in ("index.json", "files.json", "short.json", "text.json"):
        if name in files:
            print(
                f"{name}: {len(files[name])} bytes, {len(gzip.compress(files[name], 9, mtime=0))} gzipped",
                file=sys.stderr,
            )
    index = json.loads(files["index.json"])
    print(
        json.dumps({"releases": index["releases"][-1], "ctan": index.get("ctan"), "dists": index["dists"]}),
        file=sys.stderr,
    )


if __name__ == "__main__":
    main()
