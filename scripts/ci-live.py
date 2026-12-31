#!/usr/bin/env python3
"""The built site: its internal links lead somewhere, and the live site serves what was tested.

    scripts/ci-live.py links DIR                   every link and source of DIR's pages into DIR finds its file
    scripts/ci-live.py digests DIR                 writes DIR/files.sha256: `sha256  path` of each file served
    scripts/ci-live.py check TESTED BEFORE URL     URL has the list TESTED, and each file of it that the list BEFORE
                                                   (live until the deployment; may be missing: all) has not, by digest
"""

import concurrent.futures
import hashlib
import sys
import time
import urllib.parse
import urllib.request
from html.parser import HTMLParser
from pathlib import Path

LIST = "files.sha256"
SITE = "https://eagleoutice.github.io/satex-analyzer/"
WAITS = (15, 60, 180, 360, 0)  # the CDN serves the last deployment's files for up to 10 minutes


def digests(site):
    for p in sorted(Path(site).rglob("*")):
        rel = p.relative_to(site)
        if p.is_file() and rel.as_posix() != LIST and not any(part.startswith(".") for part in rel.parts):  # hidden files are not deployed
            yield f"{hashlib.sha256(p.read_bytes()).hexdigest()}  {rel.as_posix()}"


class Links(HTMLParser):
    def __init__(self):
        super().__init__()
        self.base, self.found = "", []

    def handle_starttag(self, tag, attrs):
        for key, value in attrs:
            if value and key in ("href", "src"):
                if tag == "base":
                    self.base = value
                else:
                    self.found.append(value)


def broken(site):
    """`page: link` of each link into the site that finds no file. Other hosts are lychee's business."""
    top = Path(site).resolve()
    for page in sorted(top.rglob("*.html")):
        name = page.relative_to(top).as_posix()
        parsed = Links()
        parsed.feed(page.read_text(errors="replace"))
        base = urllib.parse.urljoin(SITE + urllib.parse.quote(name), parsed.base)
        for link in parsed.found:
            full = urllib.parse.urljoin(base, link)
            if not full.startswith(SITE):
                if not urllib.parse.urlsplit(link).scheme:  # it leaves the site by its path
                    yield f"{name}: {link}"
                continue
            target = top / urllib.parse.unquote(urllib.parse.urlsplit(full[len(SITE):]).path)
            if not (target.is_file() or (target / "index.html").is_file()):
                yield f"{name}: {link}"


def fault(url, line):
    """(what is wrong with the file of `line`, else None; the bytes fetched)."""
    want, path = line.split("  ", 1)
    try:
        ask = f"{url.rstrip('/')}/{urllib.parse.quote(path)}?sha={want[:12]}"
        with urllib.request.urlopen(ask, timeout=60) as r:
            body = r.read()
    except OSError as e:
        return f"{path}: {e}", 0
    got = hashlib.sha256(body).hexdigest()
    return (None if got == want else f"{path}: not the tested file (sha256 {got[:12]}, tested {want[:12]})"), len(body)


def check(tested, before, url, waits=WAITS):
    """(the faults, the files compared, the bytes fetched)."""
    if not tested:
        return ["the list of the tested files is empty"], 0, 0
    listed = "".join(f"{line}\n" for line in tested)
    lines = [f"{hashlib.sha256(listed.encode()).hexdigest()}  {LIST}", *sorted(set(tested) - set(before))]
    count, size = len(lines), 0
    with concurrent.futures.ThreadPoolExecutor(16) as pool:
        for wait in waits:
            said = list(pool.map(lambda line: fault(url, line), lines))
            size += sum(n for _, n in said)
            found = [(line, what) for line, (what, _) in zip(lines, said) if what]
            if not found or not wait:
                break
            lines = [line for line, _ in found]
            time.sleep(wait)
    return [what for _, what in found], count, size


def main():
    what, site = sys.argv[1], sys.argv[2]
    if what == "digests":
        Path(site, LIST).write_text("".join(f"{line}\n" for line in digests(site)))
        return
    if what == "links":
        faults = list(broken(site))
    else:
        before = Path(sys.argv[3])
        faults, count, size = check(Path(site).read_text().splitlines(), before.read_text().splitlines() if before.is_file() else [], sys.argv[4])
        print(f"{count} files of the live site compared, {size / 1e6:.0f} MB fetched")
    for said in faults[:30]:
        print(f"::error title={'broken link' if what == 'links' else 'the live site differs'}::{said}")
    if faults:
        sys.exit(f"{len(faults)} faults")


if __name__ == "__main__":
    main()
