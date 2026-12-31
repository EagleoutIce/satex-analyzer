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

MIRRORS = "https://mirror.ctan.org/systems/texlive/tlnet"  # sends each request to a mirror: one that fails is left by the next try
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


def fetch(path):
    # a stalled mirror is left after 20 s, not waited for
    limits = ["--connect-timeout", "15", "--speed-limit", "10000", "--speed-time", "20", "--max-time", "300"]
    return subprocess.run(["curl", "-fsSL", "--proto", "=https", *limits, f"{MIRRORS}/{path}"], capture_output=True, check=True).stdout


def checked(name, want, get=fetch):
    """The container `name`, None if no mirror has the one of the checksum `want`."""
    for _ in range(TRIES):
        try:
            data = get(f"archive/{name}")
        except subprocess.CalledProcessError:
            continue
        if hashlib.sha512(data).hexdigest() == want:
            return data
    return None


def main():
    import build

    run = lambda *a: subprocess.run(a, capture_output=True, text=True, check=True).stdout.strip()
    dist = Path(run("kpsewhich", "-var-value", "TEXMFDIST")).resolve()
    listed = packages((dist.parent / "tlpkg/texlive.tlpdb").read_text(errors="replace"))
    names = needed(listed, {build.file_of(n) for n in build.package_names()})
    for left in reversed(range(TRIES)):
        try:
            newest = packages(lzma.decompress(fetch("tlpkg/texlive.tlpdb.xz")).decode(errors="replace"))
            break
        except (subprocess.CalledProcessError, lzma.LZMAError):
            if not left:
                raise
    wanted, lost, count = containers(newest, names), [], 0
    with concurrent.futures.ThreadPoolExecutor(8) as pool:
        for (name, _), data in zip(wanted, pool.map(lambda c: checked(*c), wanted)):
            if data is None:
                lost.append(name)
                continue
            for path, text in texts(data).items():
                (dist / path).parent.mkdir(parents=True, exist_ok=True)
                (dist / path).write_bytes(text)
                count += 1
    print(f"{count} manual files of {len(names)} packages in {dist}")
    if fault := incomplete(listed, newest, names, lost, count):
        sys.exit(f"texlive-docs: {fault}")


if __name__ == "__main__":
    main()
