#!/usr/bin/env python3
"""Turns one `texlive.tlpdb` per TeX Live release into the data of the site's TeX Live page.

    tlpdb_site.py DIR OUT [--kernel YEAR=DATE ...]

DIR holds YEAR.gz (or YEAR.tlpdb). OUT gets index.json (the first download), text.json (long
descriptions, loaded on the first search) and d-N.json (package details, by name hash).
The same input gives the same bytes.
"""

import argparse, gzip, json, re, sys
from pathlib import Path

SHARDS = 32
# binaries of one platform are packages of their own: `a2ping.x86_64-linux`, `asymptote.windows`
ARCH = re.compile(r"\.(windows|win32|[a-z0-9_]+-[a-z0-9_]+)$")
CONTACTS = ("home", "repository", "bugs", "support", "announce", "development")
URL = re.compile(r"^https?://[^\s\"'<>\\]+$")
CTAN = re.compile(r"^/[\w.+\-/]*$")


def shard(name):
    """FNV-1a of the name, as texlive.ts computes it."""
    h = 2166136261
    for b in name.encode():
        h = ((h ^ b) * 16777619) & 0xFFFFFFFF
    return h % SHARDS


def parse(text):
    """name -> fields, for the `category Package` entries of a tlpdb."""
    out = {}
    for block in text.split("\n\n"):
        p = {"short": "", "long": [], "docs": [], "run": [], "contact": {}}
        section = None
        for line in block.split("\n"):
            if line.startswith(" "):
                path, _, rest = line.strip().partition(" ")
                if section == "docfiles":
                    m = re.search(r'details="([^"]*)"', rest)
                    p["docs"].append((path, m[1] if m else ""))
                elif section == "runfiles":
                    p["run"].append(path)
                continue
            key, _, value = line.partition(" ")
            section = key
            if key == "name":
                p["name"] = value
            elif key == "category":
                p["category"] = value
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
            elif key in ("catalogue-version", "catalogue-ctan", "catalogue-license", "catalogue-topics", "catalogue-also"):
                p[key[len("catalogue-"):]] = value
            elif key.startswith("catalogue-contact-"):
                p["contact"][key[len("catalogue-contact-"):]] = value
        name = p.get("name", "")
        if p.get("category") == "Package" and not name.startswith("00") and not ARCH.search(name):
            out[name] = p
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


def style_files(p):
    return sorted({f.rsplit("/", 1)[-1] for f in p["run"] if f.endswith((".sty", ".cls"))})


def doc_files(p):
    """The main documentation: described files and PDFs, the package's manual first, readmes last."""
    def rank(d):
        path, label = d
        base = path.rsplit("/", 1)[-1].lower()
        return ("readme" in base or "readme" in label.lower(), not label.startswith("Package documentation"),
                not base.endswith(".pdf"), not base.startswith(p["name"].lower()), path)
    docs = [(path, label) for path, label in p["docs"] if label or path.endswith(".pdf")]
    return [[path.rsplit("/", 1)[-1], label] for path, label in sorted(docs, key=rank)[:6]]


def build(releases, kernels=None):
    """(index, text, shards) of `{year: {name: fields}}`."""
    kernels = kernels or {}
    years = sorted(releases)
    names = sorted(set().union(*releases.values()), key=lambda n: (n.lower(), n))
    newest = {n: next(releases[y][n] for y in reversed(years) if n in releases[y]) for n in names}
    topics = sorted({t for p in newest.values() for t in p.get("topics", "").split()})
    licenses = sorted({t for p in newest.values() for t in p.get("license", "").split()})
    topic_at, license_at = ({v: i for i, v in enumerate(l)} for l in (topics, licenses))
    index, text, shards = [], {}, [{} for _ in range(SHARDS)]
    totals = [{"year": y, "total": 0, "added": 0, "removed": 0, "updated": 0, "kernel": kernels.get(y, "")} for y in years]
    for name in names:
        p = newest[name]
        have = [releases[y].get(name) for y in years]
        present = updated = 0
        for i, q in enumerate(have):
            if q:
                present |= 1 << i
                totals[i]["total"] += 1
            if i and q and have[i - 1] and q.get("rev") != have[i - 1].get("rev"):
                updated |= 1 << i
                totals[i]["updated"] += 1
            if i and q and not have[i - 1]:
                totals[i]["added"] += 1
            if i and not q and have[i - 1]:
                totals[i]["removed"] += 1
        files = style_files(p)
        size = p.get("size", 0) + p.get("docsize", 0)
        index.append([name, p["short"], present, updated, [topic_at[t] for t in p.get("topics", "").split()],
                      [license_at[t] for t in p.get("license", "").split()], " ".join(files), size])
        if p["long"]:
            text[name] = " ".join(p["long"])
        d = {"v": [q.get("version", "") if q else None for q in have], "r": [q.get("rev") if q else None for q in have],
             "files": files, "run": len(p["run"]), "docs": doc_files(p)}
        ctan = p.get("ctan", "")
        if CTAN.match(ctan) and ".." not in ctan:
            d["ctan"] = ctan.rstrip("/")
        for key in ("catalogue", "also"):
            if p.get(key):
                d[key] = p[key]
        contact = {k: p["contact"][k] for k in CONTACTS if URL.match(p["contact"].get(k, ""))}
        if contact:
            d["contact"] = contact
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
    return {"years": years, "releases": totals, "topics": topics, "licenses": licenses, "shards": SHARDS, "packages": index}, text, shards


def dump(value):
    return (json.dumps(value, ensure_ascii=False, separators=(",", ":"), sort_keys=True) + "\n").encode()


def write(directory, out, kernels=None):
    """The data files under `out`, `{file name: bytes}` as written."""
    found = releases_in(directory)
    if not found:
        raise FileNotFoundError(f"no YEAR.gz or YEAR.tlpdb in {directory}")
    index, text, shards = build({y: read(p) for y, p in found.items()}, kernels)
    files = {"index.json": dump(index), "text.json": dump(text), **{f"d-{i}.json": dump(s) for i, s in enumerate(shards)}}
    out = Path(out)
    out.mkdir(parents=True, exist_ok=True)
    for name, data in files.items():
        (out / name).write_bytes(data)
    return files


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("directory", type=Path)
    ap.add_argument("out", type=Path)
    ap.add_argument("--kernel", action="append", default=[], metavar="YEAR=DATE")
    args = ap.parse_args()
    files = write(args.directory, args.out, {int(y): d for y, d in (k.split("=", 1) for k in args.kernel)})
    for name in ("index.json", "text.json"):
        print(f"{name}: {len(files[name])} bytes, {len(gzip.compress(files[name], 9, mtime=0))} gzipped", file=sys.stderr)


if __name__ == "__main__":
    main()
