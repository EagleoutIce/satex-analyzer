"""What `texdb.py` needs of a machine: where it is, and in one sentence what is missing."""

import contextlib
import os
import shutil
import signal
import subprocess
import sys
import time
from pathlib import Path

from .machine import alone, said_by
from .running import Runner
from .tree import Tree
from .work import Room

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "target/texdb"  # where the commands keep their records unless told
GB = 1 << 30


def satex_option(parser):
    parser.add_argument("--satex", type=Path, help="the program, the newest one built here unless given")


def built(root=ROOT):
    """The newest satex built below `root`, None where a source is newer than it."""
    made = max(root.glob("target/*/satex"), key=lambda at: at.stat().st_mtime, default=None)
    named = [at for name in ("Cargo.toml", "Cargo.lock", "build.rs") if (at := root / name).is_file()]
    folders = [folder for top in ("src", "crates") for folder in os.walk(root / top)]
    code = [Path(folder, name) for folder, _, names in folders for name in names]
    stands = made and all(at.stat().st_mtime <= made.stat().st_mtime for at in named + code)
    return made if stands else None


def satex_of(named):
    """The satex `named` by `--satex`, else the one built from the sources here. An installed one is never taken
    unasked: it may be older than what calls it."""
    found = named or built()
    if not found:
        sys.exit(
            "There is no satex built from these sources: run `cargo build --release --bin satex`, or name one with --satex."
        )
    found = Path(found).resolve()  # a bare name would be looked up in PATH
    if not said_by([str(found), "--version", "--format", "json"], 20, {"PATH": "/usr/bin:/bin"}).startswith("{"):
        sys.exit(f"{found} does not say its version, so it is no satex that runs here.")
    return found


def trees_of(args):
    """`{year: Tree}` of the releases of `--tree`, else the installed one."""
    named = [part.partition("=")[::2] for part in args.tree or ()]
    if not named and (kpsewhich := shutil.which("kpsewhich")):
        root = subprocess.run([kpsewhich, "-var-value=SELFAUTOPARENT"], capture_output=True, text=True).stdout.strip()
        year = Path(root).name
        named = [(year, root)] if year.isdigit() else []
    if not named:
        sys.exit("There is no TeX Live: install one, or name its folder with --tree 2026=/usr/local/texlive/2026.")
    return {int(year): Tree(int(year), Path(root).absolute()) for year, root in named}


@contextlib.contextmanager
def runs_of(args, part):
    """`(runner, trees)` of a command that runs satex, whose records are below OUT, in the folder `part` of it. One at
    a time writes there."""
    satex, trees, out = satex_of(args.satex), trees_of(args), args.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    free = shutil.disk_usage(out).free
    if free < args.min_disk * GB:
        sys.exit(f"{out} has {free // GB} GB free, and {args.min_disk} have to stay free (--min-disk).")
    load = os.cpu_count() * 0.75 if args.max_load is None else args.max_load
    room = Room(out, args.always, load, args.min_memory * GB, args.min_disk * GB, args.max_disk * GB)
    room.end = time.monotonic() + args.seconds
    folder = out / part
    folder.mkdir(exist_ok=True)
    with alone(folder / "lock"):
        runner = Runner(satex, folder, room, args.cache.resolve() if args.cache else out / "cache")
        signal.signal(signal.SIGTERM, runner.stop)
        yield runner, trees
