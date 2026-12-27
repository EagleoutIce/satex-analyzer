#!/usr/bin/env python3
"""The pages `satex gui` serves, packed for the binary: SITE (a built site, `doc/site/build.py --fast`
is enough) -> gui-pages.zip in the checkout's root, which crates/cli/build.rs compiles in. Left out is what only
the static site needs: the browser's satex and TeX, their packages, the documentation (the server
sends a link to it to the web site), the source maps. The zip's bytes depend on SITE alone."""
import re, sys, zipfile
from pathlib import Path

ONLY_STATIC = re.compile(r"\.map$|\.(gz|wasm|js)\.js$|^play/(pkg|texfiles)/|"
                         r"^play/(satex-[0-9a-f]+\.(js|wasm)|busytex|tex-(core|worker)|(pdf|lua|xe)tex-|plain-|offline|sw\.js)")


def pack(site, out):
    files = sorted(p for p in [*site.glob("*"), *site.glob("play/**/*")] if p.is_file())
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        for p in files:
            name = p.relative_to(site).as_posix()
            if (name.endswith(".html") and name != "play/index.html") or ONLY_STATIC.search(name):
                continue
            z.writestr(zipfile.ZipInfo(name), p.read_bytes(), zipfile.ZIP_DEFLATED, 9)
        names = z.namelist()
    assert "play/index.html" in names, f"{site} has no play/index.html: not a built site"
    print(f"{out}: {len(names)} files, {out.stat().st_size / 1e6:.1f} MB", file=sys.stderr)


if __name__ == "__main__":
    root = Path(__file__).resolve().parent.parent
    pack(Path(sys.argv[1]), Path(sys.argv[2]) if len(sys.argv) > 2 else root / "gui-pages.zip")
    (root / "crates/cli/build.rs").touch()  # it watches the pack only once there is one
