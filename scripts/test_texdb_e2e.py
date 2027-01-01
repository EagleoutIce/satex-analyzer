"""The package database from a clone to an open page, with the real satex, a browser and the packages of tests/texdb.

    python3 scripts/test_texdb_e2e.py [--satex PROGRAM] [--keep FOLDER] [-k TEST]

Needs an installed TeX Live, node and Chromium."""

import argparse
import contextlib
import gzip
import json
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PACKAGES = ROOT / "tests/texdb"
LATER = "later"  # the package that is analyzed while a browser shows its page
SATEX = KEEP = None


def package_files():
    return sorted(at.name for at in PACKAGES.iterdir() if at.suffix in (".sty", ".cls"))


def cloned(to):
    """What a clone of the repository with the changes here would have: an ignored file it needs is missed."""
    names = subprocess.run(
        ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard"],
        cwd=ROOT,
        capture_output=True,
        check=True,
    ).stdout
    for name in filter(None, names.decode().split("\0")):
        if (at := ROOT / name).is_file():
            (to / name).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(at, to / name)


def linked(at, to, own):
    """The folder `at` as `to`: links to what is in it, but a folder of its own for each one in the paths `own`."""
    to.mkdir()
    for entry in at.iterdir():
        inside = [path[1:] for path in own if path[0] == entry.name]
        if inside and all(inside):
            linked(entry, to / entry.name, inside)
        elif not inside:
            (to / entry.name).symlink_to(entry)


def tree_of(installed, root):
    """A TeX Live that has the installed one's LaTeX, but of all packages only those of [`PACKAGES`]."""
    (program,) = installed.glob("bin/*/kpsewhich")
    ours = [("tlpkg", "texlive.tlpdb"), ("texmf-dist", "ls-R"), ("texmf-dist", "tex", "latex", "own")]
    linked(installed, root, [*ours, program.relative_to(installed).parts])
    shutil.copy2(program, root / program.relative_to(installed))  # it finds the files from where it is itself
    dist, names = root / "texmf-dist", package_files()
    (dist / "tex/latex/own").mkdir()
    for name in names:
        shutil.copy(PACKAGES / name, dist / "tex/latex/own" / name)
    listing = (installed / "texmf-dist/ls-R").read_text(encoding="utf-8")
    (dist / "ls-R").write_text("\n".join([listing, "./tex/latex/own:", *names, ""]), encoding="utf-8")
    (root / "tlpkg/texlive.tlpdb").write_text("\n".join(map(entry_of, names)), encoding="utf-8")


def entry_of(name):
    """A package's part of the list of TeX Live."""
    return f"""name {Path(name).stem}
category Package
revision 1
shortdesc The package {name} of a test
runfiles size=1
 texmf-dist/tex/latex/own/{name}
catalogue-version 1
"""


class Whole(unittest.TestCase):
    def setUp(self):
        self.at = Path(KEEP or self.enterContext(tempfile.TemporaryDirectory())).resolve()
        self.clone, self.out = self.at / "clone", self.at / "clone/target/texdb"
        cloned(self.clone)
        installed = Path(
            subprocess.run(
                ["kpsewhich", "-var-value=SELFAUTOPARENT"], capture_output=True, text=True, check=True
            ).stdout.strip()
        )
        self.tree = self.at / "texlive"
        tree_of(installed, self.tree)
        self.year = installed.name

    def argv(self, command, *more):
        return [sys.executable, self.clone / "scripts/texdb.py", command, "--satex", SATEX, *more]

    def planted(self):
        """The environment of another user, whose own texmf tree has a broken file of the name of a package."""
        home = self.at / "home"
        own = home / "texmf/tex/latex"
        own.mkdir(parents=True)
        (own / "optioned.sty").write_text(r"\errmessage{Not the one of the release}")
        return {"HOME": str(home), "TEXMFHOME": str(home / "texmf"), "TEXINPUTS": f"{own}:", "LANG": "tr_TR.UTF-8"}

    def collect(self, *more, start=subprocess.run, **how):
        """`collect` with what a small machine has, five seconds for a run."""
        own = ["--tree", f"{self.year}={self.tree}", "--jobs", "4", "--always", "4", "--timeout", "5"]
        return start(self.argv("collect", *own, *more), text=True, stdout=subprocess.PIPE, **how)

    def records(self):
        return {at: at.stat().st_mtime_ns for at in self.out.glob("raw/*/*.json.gz")}

    def record(self, package, stage="load", out=None):
        (at,) = (out or self.out).glob(f"raw/{package}/*.{stage}.json.gz")
        return json.loads(gzip.decompress(at.read_bytes()))

    def killed_half_way(self, packages):
        """Ends a collection by force once it has a record. Gives those it had made."""
        collecting = self.collect("--packages", packages, start=subprocess.Popen)
        while not self.records() and collecting.poll() is None:
            time.sleep(0.1)
        collecting.send_signal(signal.SIGKILL)
        collecting.communicate()
        self.assertEqual(collecting.returncode, -signal.SIGKILL, "it was still at work")
        return self.records()

    @contextlib.contextmanager
    def served(self):
        """The address of the page, which takes in new records each second and asks nothing of the network."""
        argv = self.argv("serve", "--port", "0", "--every", "1", "--offline")
        lists = {"SATEX_TLPDB": str(self.out / "lists")}
        with subprocess.Popen(argv, text=True, stdout=subprocess.PIPE, env=os.environ | lists) as serving:
            try:
                yield next(line.strip() for line in serving.stdout if line.startswith("http://"))
            finally:
                serving.terminate()

    def test_from_a_clone_to_an_open_page(self):
        first = ",".join(Path(name).stem for name in package_files() if name != f"{LATER}.sty")
        before = self.killed_half_way(first)
        self.collect("--packages", first, check=True)
        after = self.records()
        self.assertEqual({at: after[at] for at in before}, before, "what was there is not made again")
        self.assertIn(" 0 left", self.collect("--packages", first, check=True).stdout)
        self.assertEqual(self.records(), after, "a second collection has nothing to do")

        self.facts()
        pack = self.at / "pack"
        subprocess.run(self.argv("pack", "--to", pack), check=True)
        subprocess.run([sys.executable, self.clone / "scripts/texdb.py", "check", pack], check=True)
        more = [str(word) for word in self.argv("collect", "--tree", f"{self.year}={self.tree}", "--packages", LATER)]
        with self.served() as address:
            subprocess.run(
                ["node", self.clone / "doc/site/e2e/database.mjs", address, LATER, *more],
                check=True,
                env=os.environ | {"E2E_TEX": "browser"},
            )

    def test_the_environment_leaves_no_trace(self):
        asked = ["--packages", "optioned", "--timeout", "60"]  # no run is cut off, which the machine would decide
        self.collect(*asked, check=True)
        self.assertEqual(self.record("optioned")["said"]["luatex"], {"answer": "ok"})
        self.collect(*asked, "--out", self.at / "other", check=True, env=os.environ | self.planted())
        ours, theirs = self.record("optioned"), self.record("optioned", out=self.at / "other")
        for timing in ("s", "day"):
            del ours[timing], theirs[timing]
        self.assertEqual(ours, theirs)

    def facts(self):
        """What satex has to say of each package."""
        optioned, plate = self.record("optioned"), self.record("plate")
        self.assertEqual(optioned["defs"]["\\optionedframe"]["signature"], "O{red}m")
        self.assertEqual({row["feature"] for row in optioned["model"]["rows"]}, {"optioned/small", "optioned/large"})
        self.assertIn("\\platetitle", plate["defs"])
        self.assertIn("\\optionedframe", plate["there"], "it comes from the other package")
        self.assertIn("needs LuaTeX", self.record("luaonly")["said"]["pdftex"]["error"])
        self.assertIn("This package is broken", self.record("broken")["errors"][0][0])
        self.assertEqual(self.record("endless")["failed"], "stopped after 5 s")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--satex", type=Path, default=ROOT / "target/release/satex")
    parser.add_argument("--keep", help="an empty folder to work in, which stays")
    parser.add_argument("-k", action="append", default=[], help="run the tests of this name only")
    args = parser.parse_args()
    SATEX, KEEP = args.satex.resolve(), args.keep
    unittest.main(argv=sys.argv[:1] + [word for name in args.k for word in ("-k", name)])
