#!/usr/bin/env python3
"""Tests of doc/site/build.py's readers: a run or a file that gives nothing is named, never taken as empty."""

import contextlib
import gzip
import importlib.util
import io
import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock


def site_build():
    """doc/site/build.py as a module."""
    at = Path(__file__).resolve().parents[1] / "doc/site"
    sys.path.insert(0, str(at))
    spec = importlib.util.spec_from_file_location("site_build", at / "build.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


class NotFound(unittest.TestCase):
    def test_the_links_of_a_wrong_address_start_at_the_sites_path(self):
        dst, _, body, _, _, root = site_build().not_found("https://x.github.io/satex-analyzer/")
        self.assertEqual((dst, root), ("404.html", "/satex-analyzer/"))
        self.assertIn('href="/satex-analyzer/play/index.html"', body)


class Mined(unittest.TestCase):
    """`mine`, the manual records of packages, over a satex that stands in for the real one."""

    def mine(self, script):
        build = site_build()
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        work = Path(tmp.name)
        satex = work / "satex"
        satex.write_text(f"#!/bin/sh\n{script}\n")
        satex.chmod(0o755)
        build.SATEX = satex
        with mock.patch.object(build, "folders", lambda names: {"a.sty": work / "a"}), \
                mock.patch.object(build, "run", lambda *a, **k: str(work)), contextlib.redirect_stderr(io.StringIO()):
            records = build.mine(satex, work, ["a.sty"])
        return records, build.LEFT_OUT, list((work / "memo").glob("*.pkl"))

    def test_records(self):
        records, lacking, kept = self.mine("""echo '[{"records": [{"name": "x"}]}]'""")
        self.assertEqual((records, lacking, len(kept)), ([{"name": "x"}], [], 1))

    def test_no_manual_is_no_fault(self):
        records, lacking, _ = self.mine("""echo '[{"records": []}]'""")
        self.assertEqual((records, lacking), ([], []))

    def test_a_failing_satex_is_named_and_not_remembered(self):
        records, lacking, kept = self.mine("echo boom >&2; exit 3")
        self.assertEqual((records, kept), ([], []))
        self.assertRegex(" ".join(lacking), r"the manual of a\.sty: .*exit 3.*boom")

    def test_another_shape_of_answer_is_named(self):
        _, lacking, _ = self.mine("""echo '[{"rows": []}]'""")
        self.assertEqual(len(lacking), 1)


class Descriptions(unittest.TestCase):
    """`catalogue`, the package list of the playground's bundle."""

    def described(self, tree_list, newest):
        build = site_build()
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        root = Path(tmp.name)
        for folder in ("texmf-dist", "tlpkg", "lists"):
            (root / folder).mkdir()
        (root / "tlpkg/texlive.tlpdb").write_bytes(tree_list)
        if newest:
            (root / "lists/2026.gz").write_bytes(gzip.compress(newest))
        short = lambda data: (re.findall(rb"^shortdesc (.*)$", data, re.M) or [b""])[0].decode()
        parsed = lambda _, data: {"a": {"short": short(data), "run": ["texmf-dist/tex/latex/a/a.sty"]}}
        with mock.patch.object(build, "parse", parsed), contextlib.redirect_stderr(io.StringIO()):
            return build.catalogue("satex", root / "texmf-dist", {"tex/latex/a/a.sty"}, root / "lists"), build.LEFT_OUT

    def test_a_list_without_the_catalogue_takes_the_newest_ones(self):
        """TeX Live's list of 2026-12-20, in the image the site is built in, has not one description."""
        bare, whole = b"name a\nrevision 1\n", b"name a\nrevision 1\nshortdesc A thing\n"
        out, lacking = self.described(bare, whole)
        self.assertEqual((b"shortdesc A thing" in out, lacking), (True, []))

    def test_no_description_anywhere_is_named(self):
        out, lacking = self.described(b"name a\nrevision 1\n", None)
        self.assertEqual((out, len(lacking)), (b"", 1))


class Listings(unittest.TestCase):
    def test_a_listing_has_no_clock(self):
        """ctexart's files were missing from the site wherever the machine needed more than 240 s for them."""
        build = site_build()
        asked = {}

        def proc(cmd, **kw):
            asked.update(kw)
            return subprocess.CompletedProcess(cmd, 0, '[{"path": "a.sty"}]', "")

        with tempfile.TemporaryDirectory() as tmp, mock.patch.object(build, "proc", proc):
            doc = Path(tmp, "probe-a.tex")
            doc.write_text("x")
            self.assertEqual(build.files_read("satex", [], doc, tmp, {}), ["a.sty"])
        self.assertNotIn("timeout", asked)


if __name__ == "__main__":
    unittest.main()
