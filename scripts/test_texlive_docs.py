#!/usr/bin/env python3
"""Tests of texlive-docs.py: which containers it takes and what it puts into the tree."""

import hashlib
import importlib.util
import io
import lzma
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

    def test_the_list_and_its_containers_are_of_one_mirror(self):
        old, new = (packed({"doc/latex/a/a.tex": text}) for text in (b"old", b"new"))
        row = "name a\ncategory Package\ndoccontainerchecksum {}\n"
        listing = lambda data: lzma.compress(row.format(hashlib.sha512(data).hexdigest()).encode())
        mirrors = {
            "down": {},
            "half": {docs.LIST: listing(new), "archive/a.doc.tar.xz": old},
            "bare": {docs.LIST: listing(new)},
            "late": {docs.LIST: listing(old), "archive/a.doc.tar.xz": old},
        }

        def run(*order):
            sent = iter(order)

            def get(url):
                at, _, path = url.partition("/")
                if path not in mirrors[at]:
                    raise subprocess.CalledProcessError(22, "curl")
                return mirrors[at][path]
            return docs.complete(["a"], lambda: next(sent), get)[1:]
        self.assertEqual(run("down", "half", "bare", "late"), ({"a.doc.tar.xz": {"doc/latex/a/a.tex": b"old"}}, []))
        self.assertEqual(run(*["half"] * docs.TRIES), ({}, ["a.doc.tar.xz"]), "another checksum is never used")
        with self.assertRaises(SystemExit):
            run(*["down"] * docs.TRIES)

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
