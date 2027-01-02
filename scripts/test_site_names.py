#!/usr/bin/env python3
"""Tests of site_names.py: the names a reader can look up on a built site, and which are gone."""

import gzip
import json
import tempfile
import unittest
from pathlib import Path

import site_names
from pkgdb import shards


LISTED = {"TeX Live": ["booktabs", "tikz"], "symbol list": ["\\alpha", "\\beta"], "documentation": ["#install"],
          "settings": ["lint.quiet"]}


def site(root, symbols=("\\alpha", "\\beta"), manual=("\\toprule",), listed=LISTED, packages=("booktabs", "tikz"),
         commands={"\\toprule": ["booktabs"], "\\draw": ["tikz"]}, heading="Install", finding="clash \\x", settings=("lint.quiet",)):
    """A small built site with the data of every search, and a finding, which no search names."""
    out = Path(root)
    (out / "play").mkdir(parents=True)
    rows = [[1, s, "math", "x", 0, "kernel"] for s in symbols]
    (out / "play/symbols-0123456789ab.json").write_text(json.dumps({"rows": rows}))
    (out / "docs-0123456789ab.json").write_text(json.dumps([["guide.html#install", "Docs", heading, "some text"]]))
    (out / "library-0123456789ab.json").write_text(json.dumps([{"name": "midrule", "files": ["booktabs.sty"], "kind": "command"}]))
    held = json.dumps([{"name": n} for n in manual]).encode()
    (out / "play/a.bin.gz").write_bytes(gzip.compress(held))
    manifest = {"packages": [{"id": "pdftex/a", "bundle": "play/a.bin.gz", "files": [["/a/a.satex-docs", len(held)]]}],
                "completion": {"command": {"name": "satex", "args": [{"long": "fix"}], "subcommands": [{"name": "check", "args": []}]},
                               "config_keys": dict.fromkeys(settings, True), "queries": ["options"], "rules": ["already-defined"],
                               "types": [{"name": "length"}]}}
    (out / "play/index.html").write_text(f'<script id="satex-play" type="application/json">{json.dumps(manifest)}</script>')
    at = {p: i for i, p in enumerate(packages)}
    held_by = {n: [at[p] for p in of if p in at] for n, of in commands.items()}
    files = {"index.json": {"packages": [[p, 1] for p in packages]}, "issues.json": [finding],
             "n/.json": {n: of for n, of in held_by.items() if of}} \
        | {f"p/{p}.json": {"cmds": [{"n": n} for n, of in commands.items() if p in of], "effects": [finding]} for p in packages}
    shards.written({name: json.dumps(value).encode() for name, value in files.items()}, out / "db/data")
    site_names.write(out, listed)
    return json.loads(gzip.decompress((out / "names.json.gz").read_bytes()))


class Names(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = Path(self.tmp.name)
        self.addCleanup(self.tmp.cleanup)
        self.online = site(self.dir / "online")

    def lost(self, **changed):
        new = site(self.dir / str(len(list(self.dir.iterdir()))), **changed)
        return {part: [n.split("\t")[0] for n in names] for part, names in site_names.gone(new, self.online).items()}

    def test_the_names_of_every_search(self):
        found = {part: [n.split("\t")[0] for n in names] for part, names in self.online.items()}
        for part, name in (("header search", "Install"), ("names index", "midrule"), ("database packages", "booktabs"),
                           ("database commands", "\\toprule"), ("database package commands", "tikz \\draw"),
                           ("draw symbols", "kernel \\alpha"), ("playground packages", "pdftex/a"),
                           ("playground settings", "lint.quiet"), ("playground rules", "already-defined"),
                           ("playground types", "length"), ("playground queries", "options"), ("playground commands", "satex check"),
                           ("playground commands", "satex --fix"), ("manual entries", "/a/a.satex-docs: \\toprule"),
                           ("pages", "play/index.html"), ("bundled files", "/a/a.satex-docs")):
            self.assertIn(name, found.get(part, []), f"{part} of {found}")
        self.assertNotIn("clash", json.dumps(self.online))
        self.assertNotIn("some text", json.dumps(self.online))

    def test_a_fixed_finding_is_no_loss(self):
        self.assertEqual(self.lost(finding="another"), {})

    def test_a_lost_package_command_symbol_or_manual_is_listed(self):
        self.assertEqual(self.lost(packages=("booktabs",))["database packages"], ["tikz"])
        self.assertEqual(self.lost(symbols=("\\alpha",)), {"draw symbols": ["kernel \\beta"]})
        self.assertEqual(self.lost(manual=()), {"manual entries": ["/a/a.satex-docs: \\toprule"]})

    def test_a_name_the_database_corrected_is_no_loss(self):
        self.assertEqual(self.lost(commands={"\\toprule": ["booktabs"], "env:draw": ["tikz"]}), {})

    def test_the_site_shows_every_command_of_the_database(self):
        held = {"booktabs": {"\\toprule"}, "tikz": {"\\draw"}, "withdrawn": {"\\old"}}
        self.assertEqual(site_names.unshown(self.online, held, {"booktabs", "tikz"}), [])
        held["tikz"] |= {"env:scope"}
        self.assertEqual(site_names.unshown(self.online, held, {"booktabs"}), ["tikz env:scope"])
        self.assertEqual(site_names.unshown(self.online, held, {"tikz"}), ["env:scope", "tikz env:scope"])

    def test_a_source_that_dropped_it_explains_the_loss(self):
        now = lambda **changed: LISTED | changed
        self.assertEqual(self.lost(packages=("booktabs",), commands={"\\toprule": ["booktabs"]}, listed=now(**{"TeX Live": ["booktabs"]})), {})
        self.assertEqual(self.lost(symbols=("\\alpha",), listed=now(**{"symbol list": ["\\alpha"]})), {})
        self.assertEqual(self.lost(heading="Setup", listed=now(documentation=["#setup"])), {})
        self.assertEqual(self.lost(settings=(), listed=now(settings=["lint.other"])), {})
        self.assertEqual(self.lost(heading="Setup"), {"header search": ["Install"]})
        # a source that reads nothing explains nothing
        self.assertEqual(list(self.lost(symbols=("\\alpha",), listed=now(**{"symbol list": []}))), ["draw symbols"])


if __name__ == "__main__":
    unittest.main()
