#!/usr/bin/env python3
"""Tests of texlive-docs.py: which containers it takes and what it puts into the tree."""

import hashlib
import importlib.util
import io
import subprocess
import tarfile
import unittest
from pathlib import Path

spec = importlib.util.spec_from_file_location("texlive_docs", Path(__file__).with_name("texlive-docs.py"))
docs = importlib.util.module_from_spec(spec)
spec.loader.exec_module(docs)

LIST = """name color
category Package
depend base
depend color.ARCH
doccontainerchecksum d1
srccontainerchecksum s1
runfiles size=2
 texmf-dist/tex/latex/color/color.sty
 texmf-dist/dvips/color/other.sty

name base
category Package
depend color
doccontainerchecksum d2
runfiles size=1
 RELOC/tex/latex/base/base.sty

name collection-all
category Collection
depend color

name other
category Package
srccontainerchecksum s3
runfiles size=1
 texmf-dist/tex/latex/other/other.sty
"""


def packed(files, kind=tarfile.REGTYPE):
    out = io.BytesIO()
    with tarfile.open(fileobj=out, mode="w:xz") as t:
        for name, text in files.items():
            m = tarfile.TarInfo(name)
            m.type, m.size = kind, len(text)
            t.addfile(m, io.BytesIO(text))
    return out.getvalue()


class Docs(unittest.TestCase):
    def test_a_package_comes_with_what_it_needs(self):
        listed = docs.packages(LIST)
        self.assertEqual(docs.needed(listed, {"color.sty"}), ["base", "color"])
        self.assertEqual(docs.needed(listed, {"other.sty"}), ["other"], "a file outside of tex is none TeX loads")

    def test_only_the_containers_a_package_has(self):
        got = docs.containers(docs.packages(LIST), ["base", "color", "gone"])
        self.assertEqual(got, [("base.doc.tar.xz", "d2"), ("color.doc.tar.xz", "d1"), ("color.source.tar.xz", "s1")])

    def test_only_texts_below_doc_and_source_are_taken(self):
        got = docs.texts(packed({
            "texmf-dist/source/latex/a/a.dtx": b"1", "doc/latex/b/b.tex": b"2", "doc/latex/b/b.pdf": b"3",
            "texmf-dist/tex/latex/a/a.tex": b"4", "tlpkg/tlpobj/a.tex": b"5", "doc/../tex/x.tex": b"6", "/doc/latex/y.tex": b"7"}))
        self.assertEqual(got, {"source/latex/a/a.dtx": b"1", "doc/latex/b/b.tex": b"2"})
        self.assertEqual(docs.texts(packed({"doc/latex/b/link.tex": b""}, tarfile.SYMTYPE)), {})

    def test_a_container_of_another_checksum_is_never_used(self):
        want, asked = hashlib.sha512(b"right").hexdigest(), []

        def mirror(*said):
            answers = iter(said)

            def get(path):
                asked.append(path)
                got = next(answers)
                if got is None:
                    raise subprocess.CalledProcessError(28, "curl")
                return got
            return get
        self.assertEqual(docs.checked("a.doc.tar.xz", want, mirror(None, b"old", b"right")), b"right")
        self.assertEqual(asked, ["archive/a.doc.tar.xz"] * 3)
        self.assertIsNone(docs.checked("a.doc.tar.xz", want, mirror(*[b"old"] * docs.TRIES)))

    def test_a_manual_that_is_missing_is_named(self):
        listed = docs.packages(LIST)
        self.assertIsNone(docs.incomplete(listed, listed, ["base", "color"], [], 3))
        bare = docs.packages(LIST.replace("doccontainerchecksum d2\n", ""))
        self.assertIn("of base,", docs.incomplete(listed, bare, ["base", "color"], [], 3))
        self.assertIn("color.doc.tar.xz", docs.incomplete(listed, listed, ["base", "color"], ["color.doc.tar.xz"], 3))
        self.assertIn("no manual file", docs.incomplete(listed, listed, [], [], 0))
        left = docs.packages(LIST.split("name base")[0])
        self.assertIsNone(docs.incomplete(listed, left, ["base", "color"], [], 1), "a package TeX Live no longer has")


if __name__ == "__main__":
    unittest.main()
