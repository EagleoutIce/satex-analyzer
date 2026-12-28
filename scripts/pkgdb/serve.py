"""The database's page on this machine, made by the site's own build, with what a collection adds to it."""

import functools
import http.server
import os
import shutil
import subprocess
import sys
import threading
from pathlib import Path

from .begin import ROOT, satex_of
from .machine import ENDS
from .shards import named_in

KEPT = 3  # manifests: an open page goes on with an older one until it asks what is new


def serve(args):
    """Shows the database of OUT at http://127.0.0.1:PORT/db/ and takes in new records. An open page follows."""
    out, satex = args.out.resolve(), satex_of(args.satex)
    www, over = out / "www", threading.Event()

    def renewed(before, offline=True):
        now = newest(out / "raw")
        if now != before:
            built(out, satex, offline)
            taken_over(out / "www.new", www)
            print(f"the page has the records of {out}", flush=True)
        return now

    state = renewed("never", args.offline)

    def follow(state):
        while not over.wait(args.every):
            try:
                state = renewed(state)
            except subprocess.CalledProcessError as e:  # the page stays as it was, and it is tried again
                print(f"the page is not renewed: {e}", file=sys.stderr, flush=True)

    threading.Thread(target=follow, args=(state,), daemon=True).start()
    handler = functools.partial(Quiet, directory=str(www))
    with http.server.ThreadingHTTPServer(("127.0.0.1", args.port), handler) as server:
        print(f"http://127.0.0.1:{server.server_port}/db/", flush=True)
        try:
            server.serve_forever()
        except KeyboardInterrupt:
            over.set()


class Quiet(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *_):
        pass


def newest(folder):
    """When the last record was written, None before the first."""
    return max((at.stat().st_mtime_ns for at in folder.glob("*/*.json.gz")), default=None)


def built(out, satex, offline):
    """Packs the records, those of the repository where OUT has none, and makes the page of it below OUT/www.new.
    The lists of CTAN and MiKTeX are asked for unless `offline`, which goes on with those of the last time."""
    pack = out / "pack"
    if newest(out / "raw"):
        packing = [ROOT / "scripts/texdb.py", "pack", "--satex", satex, "--out", out, "--to", pack]
        subprocess.run([*ENDS, sys.executable, *packing], check=True)
    else:
        pack = ROOT / "doc/site/texdb"
    page = ["--database", pack, "--out", out / "www.new", "--work", out / "www.work"]
    page += ["--fast"] if offline else []
    subprocess.run([*ENDS, sys.executable, ROOT / "doc/site/build.py", "--satex", satex, *page], check=True)


def taken_over(new, www):
    """Moves the files of `new` to `www`, those that name others last, and drops the oldest data."""
    last = {Path("db/index.html"): 1, Path("db/now.json"): 2}
    files = [at.relative_to(new) for at in new.rglob("*") if at.is_file()]
    for name in sorted(files, key=lambda name: last.get(name, 0)):
        (www / name).parent.mkdir(parents=True, exist_ok=True)
        os.replace(new / name, www / name)
    shutil.rmtree(new)
    data = www / "db/data"
    newest_first = sorted(data.glob("*.json"), key=lambda at: at.stat().st_mtime, reverse=True)
    kept = set().union(*map(named_in, newest_first[:KEPT]))
    for at in data.iterdir():
        if at.name not in kept:
            at.unlink()
