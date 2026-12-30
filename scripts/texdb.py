#!/usr/bin/env python3
"""What satex knows about each package of TeX Live, for the site's database.

    texdb.py collect [--first A,B] [--jobs N]
    texdb.py serve
    texdb.py ctan|extra
    texdb.py lists --repo OWNER/NAME --years YEAR,… --to DIR
    texdb.py job JOB [OPTION …]
    texdb.py news --pack PACK --out OUT --years YEAR,… [--full]
    texdb.py pack --to PACK
    texdb.py check PACK [--was PACK]

`collect` keeps the facts of each run in OUT/raw and makes a run again only where the package's files, satex or the
time it may take changed, so it can be stopped and started at will. `ctan` and `extra` do the same for what only CTAN
has and for the repositories of a list; the OUT folders of several machines are joined by copying one over the other.
`job` is one of those on a machine of texdb.yml. `news` tells what is new. `pack` writes what the site reads,
`doc/site/texdb/README.md` describes it, `serve` shows it as it grows."""

import argparse
import json
import sys
from pathlib import Path

from pkgdb.begin import OUT, ROOT, satex_option
from pkgdb.collection import Part, collect, range_of
from pkgdb.jobs import Job, argv_of
from pkgdb.news import news
from pkgdb.outside import ctan, extra
from pkgdb.pack import check, packed
from pkgdb.remote import catalogue, latest, lists, pins
from pkgdb.serve import serve
from pkgdb.work import NoStart

FOREVER = float("inf")
PACK = ROOT / "doc/site/texdb"


def runs(sub, name, run, timeout):
    """A command that runs satex over packages, and what it leaves alone of the machine."""
    p = sub.add_parser(name, help=run.__doc__.split(". ")[0])
    satex_option(p)
    p.add_argument("--out", type=Path, default=OUT, help="the folder of the records, target/texdb unless given")
    p.add_argument("--tree", action="append", metavar="YEAR=ROOT", help="a TeX Live, the installed one unless given")
    p.add_argument("--cache", type=Path, help="satex's cache, OUT/cache unless given")
    p.add_argument("--timeout", type=int, default=timeout, help="seconds of computing one run may take")
    p.add_argument("--jobs", type=int, default=1, choices=range(1, 17), metavar="N", help="satex runs at once")
    p.add_argument("--always", type=int, default=1, metavar="N", help="runs that go on whatever the load")
    p.add_argument("--max-load", type=float, help="no other starts above it, 3/4 of the processors unless given")
    p.add_argument("--min-memory", type=float, default=5, metavar="GB", help="no run starts with less free")
    p.add_argument("--min-disk", type=float, default=5, metavar="GB", help="no run starts with less free")
    p.add_argument("--max-disk", type=float, default=FOREVER, metavar="GB", help="what OUT may take")
    p.add_argument("--for", dest="seconds", type=float, default=FOREVER, help="begin no run after this many seconds")
    p.add_argument("--asked", action="store_true", help="only the packages the last `news` in OUT asks for")
    p.add_argument(
        "--redo", type=Part, choices=list(Part), default=Part.ALL, help="what to make again that another satex made"
    )
    p.set_defaults(run=run)
    return p


def names(text):
    return text.split(",")


def shard_option(p):
    p.add_argument("--shard", type=range_of, metavar="A-C", help="only packages whose names begin with these letters")


def arguments(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = ap.add_subparsers(dest="command", required=True)
    p = runs(sub, "collect", collect, 90)
    p.add_argument("--limit", type=int, default=1 << 30, help="runs to make at most")
    shard_option(p)
    p.add_argument("--packages", type=names, metavar="A,B", help="only these")
    p.add_argument("--first", type=names, default=(), metavar="A,B.sty", help="packages and files to begin with")
    p.add_argument("--pack", type=Path, default=PACK, help="the last pack: how many load a package")
    p.add_argument("--newest", type=int, help="the newest release of all, where another collection has it")

    p = runs(sub, "ctan", ctan, 60)
    shard_option(p)
    p.add_argument("--lists", type=Path, help="the folder of YEAR.gz package lists, OUT/lists unless given")
    p = runs(sub, "extra", extra, 300)
    p.add_argument("--list", type=Path, default=Path(__file__).with_name("packages-extra.txt"))

    p = sub.add_parser("job", help="a job of texdb.yml, on a machine of its own, with more options of its command")
    p.add_argument("job", type=lambda text: Job(**json.loads(text)))
    p.add_argument("--newest", type=int, required=True)
    p.set_defaults(run=lambda args: main([*argv_of(args.job, args.newest), *args.more]))

    p = sub.add_parser("serve", help=serve.__doc__.split(". ")[0])
    satex_option(p)
    p.add_argument("--out", type=Path, default=OUT)
    p.add_argument("--port", type=int, default=8030)
    p.add_argument("--every", type=float, default=300, help="seconds between two looks for new records")
    p.add_argument("--offline", action="store_true", help="take the lists of the last time from CTAN and MiKTeX")
    p.set_defaults(run=serve)

    p = sub.add_parser("catalogue")
    p.add_argument("--out", type=Path, required=True)
    p.add_argument("--again", type=int, default=0, help="records to ask anew beside the missing ones")
    p.set_defaults(run=catalogue)

    p = sub.add_parser("pack")
    satex_option(p)
    p.add_argument("--lists", type=Path, help="the folder of YEAR.gz package lists, OUT/lists unless given")
    p.add_argument("--out", type=Path, default=OUT, help="where `collect` keeps its records")
    p.add_argument("--to", type=Path, required=True)
    p.add_argument("--last", type=Path, help="the pack before it: its pages stay until new ones have as much")
    p.set_defaults(run=packed)

    p = sub.add_parser("check")
    p.add_argument("folder", type=Path)
    p.add_argument("--was", type=Path, help="the pack before it")
    p.set_defaults(run=check)

    p = sub.add_parser("news", help="what CTAN and TeX Live have that a pack does not know")
    satex_option(p)
    p.add_argument("--pack", type=Path, required=True)
    p.add_argument("--years", type=lambda s: [int(y) for y in s.split(",")], required=True, help="the releases to run")
    p.add_argument("--full", action="store_true", help="every part of the collection in one run, not only the next")
    p.add_argument("--minutes", type=int, help="how long each job runs satex, the first of what waits in a short one")
    p.add_argument("--sources", default="", help="names the state of satex's sources: another one makes all due again")
    p.add_argument("--out", type=Path, required=True)
    p.add_argument("--for", dest="seconds", type=float, default=FOREVER, help="ask no record after this many seconds")
    p.set_defaults(run=news)

    p = sub.add_parser("latest")
    p.add_argument("--repo", required=True, metavar="OWNER/NAME")
    p.add_argument("--name", default="texdb-pack")
    p.add_argument("--or", dest="fallback", type=Path, help="the folder to copy where there is none")
    p.add_argument("--to", type=Path, required=True)
    p.set_defaults(run=latest)

    p = sub.add_parser("lists", help="the package list of each release")
    p.add_argument("--repo", required=True, metavar="OWNER/NAME")
    p.add_argument("--years", type=lambda s: [int(y) for y in s.split(",")], required=True)
    p.add_argument("--to", type=Path, required=True)
    p.set_defaults(run=lists, kept=PACK)

    p = sub.add_parser("pins")
    p.add_argument("url")
    p.add_argument("--tags", type=int, default=5, help="how many of the last tags")
    p.set_defaults(run=pins)
    args, args.more = ap.parse_known_args(argv)
    if args.more and args.command != "job":
        ap.error(f"unknown: {' '.join(args.more)}")
    return args


def main(argv=None):
    args = arguments(argv)
    try:
        args.run(args)
    except NoStart as why:
        sys.exit(str(why))


if __name__ == "__main__":
    main()
