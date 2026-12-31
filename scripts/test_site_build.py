#!/usr/bin/env python3
"""Tests of doc/site/build.py's readers: a run or a file that gives nothing is named, never taken as empty."""

import contextlib
import importlib.util
import io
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


if __name__ == "__main__":
    unittest.main()
