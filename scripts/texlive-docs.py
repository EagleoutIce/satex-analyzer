#!/usr/bin/env python3
"""Puts the manuals that the playground quotes into a TeX Live installed without documentation, as the CI's image is.

    scripts/texlive-docs.py            the texts and documented sources of the site's packages and of what they need

Only files are added that satex reads (`.tex`, `.dtx`), only below `doc` and `source` of texmf-dist: no code of the
installation changes, whatever TeX Live has updated since. Each download is checked against TeX Live's package list."""

import concurrent.futures
import hashlib
import io
import lzma
import re
import subprocess
import sys
import tarfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path[:0] = [str(ROOT / "doc/site"), str(ROOT / "scripts")]

MIRRORS = "https://mirror.ctan.org/systems/texlive/tlnet"  # sends each request to some mirror
LIST = "tlpkg/texlive.tlpdb.xz"
READ = (".tex", ".dtx")
TRIES = 5


def packages(tlpdb):
    """name -> its fields, `files` those of its code, of a plain package list."""
    out = {}
    for block in tlpdb.split("\n\n"):
        fields = {"depend": [], "files": []}
        for line in block.splitlines():
            key, _, value = line.partition(" ")
            if not key:
                fields["files"].append(value)
            elif key == "depend":
                fields["depend"].append(value)
            else:
                fields.setdefault(key, value)
        if "name" in fields:
            out[fields["name"]] = fields
    return out


def needed(listed, files):
    """The packages that hold one of `files` (names without a folder), and all they depend on."""
    todo = [name for name, p in listed.items() if any(f.rsplit("/", 1)[-1] in files for f in p["files"] if "/tex/" in f)]
    found = set()
    while todo:
        name = todo.pop()
        if name not in found and listed.get(name, {}).get("category") == "Package":
            found.add(name)
            todo += listed[name]["depend"]
    return sorted(found)


def containers(listed, names):
    """`[(file name, its SHA-512)]` of the documentation and the sources of `names`."""
    return [
        (f"{name}.{kind}.tar.xz", listed[name][f"{field}containerchecksum"])
        for name in names
        for kind, field in (("doc", "doc"), ("source", "src"))
        if f"{field}containerchecksum" in listed.get(name, {})
    ]


def texts(data):
    """`{path below texmf-dist: bytes}` of the files of a container that satex reads."""
    out = {}
    with tarfile.open(fileobj=io.BytesIO(data), mode="r:xz") as t:
        for m in t:
            path = m.name.removeprefix("texmf-dist/")
            if m.isfile() and path.endswith(READ) and re.match(r"(doc|source)/", path) and ".." not in path.split("/"):
                out[path] = t.extractfile(m).read()
    return out


def incomplete(installed, newest, names, lost, count):
    """What keeps the manuals of `names` from being whole, else None. A package without documentation says so itself:
    it lists no container."""
    documented = lambda listed, name: any(f"{field}containerchecksum" in listed.get(name, {}) for field in ("doc", "src"))
    if gone := [n for n in names if documented(installed, n) and n in newest and not documented(newest, n)]:
        return f"the newest TeX Live has no documentation of {', '.join(gone)}, which the installed one lists"
    if lost:
        return f"no mirror has the listed {', '.join(lost)}"
    return None if count else f"no manual file of {len(names)} packages"


def fetch(url, *more):
    # a stalled mirror is left after 20 s, not waited for
    limits = ["--connect-timeout", "15", "--speed-limit", "10000", "--speed-time", "20", "--max-time", "300"]
    return subprocess.run(["curl", "-fsSL", "--proto", "=https", *limits, *more, url], capture_output=True, check=True).stdout


def mirror():
    """The mirror a request is sent to now."""
    at = fetch(f"{MIRRORS}/{LIST}", "--head", "--output", "/dev/null", "--write-out", "%{url_effective}")
    return at.decode().removesuffix(f"/{LIST}")


def complete(names, mirror=mirror, get=fetch):
    """The package list, the texts of `names` by container, and the containers missing. All are of one mirror, as
    mirrors are updated hours apart: where one fails or lacks a container, the next is asked for its own list."""
    newest, kept, lost = None, {}, []
    for _ in range(TRIES):
        try:
            at = mirror()
            newest = packages(lzma.decompress(get(f"{at}/{LIST}")).decode(errors="replace"))
        except (subprocess.CalledProcessError, lzma.LZMAError):
            continue

        def one(container):
            name, want = container
            if want in kept:
                return kept[want]
            try:
                data = get(f"{at}/archive/{name}")
            except subprocess.CalledProcessError:
                return None
            return texts(data) if hashlib.sha512(data).hexdigest() == want else None

        wanted = containers(newest, names)
        with concurrent.futures.ThreadPoolExecutor(8) as pool:
            got = list(zip(wanted, pool.map(one, wanted)))
        kept |= {want: found for (_, want), found in got if found is not None}
        lost = [name for (name, _), found in got if found is None]
        if not lost:
            break
    if newest is None:
        sys.exit("texlive-docs: no mirror gave its package list")
    return newest, {name: kept[want] for name, want in containers(newest, names) if want in kept}, lost


def main():
    import build

    run = lambda *a: subprocess.run(a, capture_output=True, text=True, check=True).stdout.strip()
    dist = Path(run("kpsewhich", "-var-value", "TEXMFDIST")).resolve()
    listed = packages((dist.parent / "tlpkg/texlive.tlpdb").read_text(errors="replace"))
    names = needed(listed, {build.file_of(n) for n in build.package_names()})
    newest, found, lost = complete(names)
    count = 0
    for files in found.values():
        for path, text in files.items():
            (dist / path).parent.mkdir(parents=True, exist_ok=True)
            (dist / path).write_bytes(text)
            count += 1
    print(f"{count} manual files of {len(names)} packages in {dist}")
    if fault := incomplete(listed, newest, names, lost, count):
        sys.exit(f"texlive-docs: {fault}")


if __name__ == "__main__":
    main()
