"""python3 -m unittest discover -s scripts -p 'test_texdb.py'"""

import argparse
import ast
import collections
import contextlib
import dataclasses
import datetime
import gzip
import http.client
import io
import json
import lzma
import os
import shutil
import subprocess
import sys
import tarfile
import tempfile
import threading
import time
import unittest
import urllib.error
import zipfile
from pathlib import Path
from unittest import mock

import texdb
import tlpdb_site
import verdicts
from pkgdb import (
    gone,
    begin,
    collection,
    columns,
    export,
    inside,
    jobs,
    letters,
    loaders,
    machine,
    models,
    news,
    one_run,
    outside,
    pack,
    package_pages,
    programs,
    records,
    remote,
    running,
    schema,
    tagging,
    tlpdb,
    totals,
    tree,
    web,
    work,
)
from test_tlpdb_site import SATEX, entry, lists, load

OWN = {"tex/latex/a/a.sty"}


def lint(seconds, *findings):
    return {
        "kernel": "2020-10-01",
        "s": seconds,
        "stats": {"steps": 10, "cpu": seconds, "exhausted": False, "stopped": None},
        "lint": list(findings),
    }


class Tagging(unittest.TestCase):
    def test_the_list_fills_in_what_ctan_does_not_say(self):
        known = {"a.sty": 4, "a-more.sty": 2, "b1.sty": 4, "b2.sty": 1, "c.sty": 0, "d.cls": 3, "e.sty": 4}
        files = {"a": ["a.sty", "a-more.sty"], "b": ["b1.sty", "b2.sty"], "c": ["c.sty"], "d": ["d.cls"], "e": ["e.sty"]}
        newest = {n: {"topics": "tagged-pdf-incompatible" if n == "e" else "maths"} for n in files}
        entries = {"d": {"topics": "class"}, "z": {}}
        given = tagging.told({2025: {}, 2026: newest}, entries, known, lambda p: files[next(n for n in newest if newest[n] is p)])
        self.assertEqual(given, 4)
        of = {n: p["topics"].split() for n, p in newest.items()}
        self.assertEqual(of["a"], ["maths", "tagged-pdf"], "the file it is named for")
        self.assertEqual(of["b"], ["maths", "tagged-pdf-partially"], "its files differ")
        self.assertEqual(of["c"], ["maths"], "unchecked says nothing")
        self.assertEqual(of["d"], ["maths", "tagged-pdf-partially"])
        self.assertEqual(of["e"], ["tagged-pdf-incompatible"], "CTAN's own word stays")
        self.assertEqual(entries, {"d": {"topics": ["class", "tagged-pdf-partially"]}, "z": {}})

    def test_satex_reads_the_list(self):
        with tempfile.TemporaryDirectory() as tmp:
            at = Path(tmp)
            (at / tagging.LIST).write_text(
                "\\makeatletter\n\\def\\say#1#2{\\expandafter\\chardef\\csname t@status@#1\\endcsname#2\\relax}\n"
                "\\say{one_two.sty}{4}\\say{b.cls}{0}\n\\makeatother\n"
            )
            self.assertEqual(tagging.statuses(SATEX, at), {"one_two.sty": 4, "b.cls": 0})


class Runs(unittest.TestCase):
    def export(self, runs, packages=("a",), index=None, years=(2019, 2020), ctan={}):
        """The pages of kept `{(package, year, stage): record}`, and of `{package: record}` of CTAN's archives."""
        with tempfile.TemporaryDirectory() as tmp:
            old = [entry(n) for n in packages]
            lists(tmp, [(str(y), old) for y in years])
            Path(tmp, "sat").mkdir()
            for (package, year, stage), record in runs.items():
                at = collection.kept_at(Path(tmp, "sat"), year, package, f"tex/latex/{package}/{package}.sty", stage)
                at.parent.mkdir(parents=True, exist_ok=True)
                at.write_bytes(gzip.compress(json.dumps(record).encode()))
            for package, record in ctan.items():
                at = Path(tmp, "sat/ctan", package, f"{package}.sty.2020.load.json.gz")
                at.parent.mkdir(parents=True)
                own = {"files": [f"{package}.sty"], "at": [f"{package}.sty", "2020", "load"], "key": "k", "satex": "s"}
                at.write_bytes(gzip.compress(json.dumps(record | own).encode()))
            if index:
                Path(tmp, "sat/exports-2020.json.gz").write_bytes(gzip.compress(json.dumps(index).encode()))
            for year in years:
                Path(tmp, f"sat/kernel-{year}.json").write_text(json.dumps(["\\par"]))
            files = tlpdb_site.write(SATEX, tmp, Path(tmp, "out"), sat=Path(tmp, "sat"))
        return {n: json.loads(d) for n, d in files.items()}

    def test_a_package_newer_than_the_lists_has_its_version(self):
        page = {"years": {"2020": [True, 3]}, "versions": {"2020": "1.5"}, "dates": {}}
        detail = {"key": "b", "kind": "CTAN"}
        export.by_release(page, [2019, 2020], detail)
        self.assertEqual((detail["v"], detail["c"]), ([None, "1.5"], [None, 3]))

    def test_broken_commands(self):
        files = self.export(
            {
                ("a", 2019, "load"): load(
                    {
                        "\\kept": "\\kept{1}",
                        "\\gone": "\\gone",
                        "\\moved": "\\moved",
                        "\\par": "\\par",
                        "\\args": "\\args{1}",
                        "\\in@side": "\\in@side",
                    }
                ),
                ("a", 2020, "load"): load(
                    {"\\kept": "\\kept{1}", "\\args": "\\args[x]{1}", "\\fresh": "\\fresh"}, others=["\\moved"]
                ),
            }
        )
        self.assertEqual(
            files["p/a.json"]["tls"],
            {
                "2019": {
                    "to": 2020,
                    "gone": ["\\gone"],
                    "new": ["\\fresh"],
                    "sig": [["\\args", "\\args{1}", "\\args[x]{1}"]],
                }
            },
        )
        self.assertEqual(files["p/a.json"]["works"], {"2019": "ok", "2020": "ok"})
        (broken,) = files["index.json"]["stats"]["sat"]["broken"]
        self.assertEqual(
            broken,
            {
                "from": 2019,
                "to": 2020,
                "gone": 1,
                "sig": 1,
                "added": 1,
                "packages": 1,
                "lost": 1,
                "altered": 0,
                "grew": 0,
                "top": [["a", 2]],
            },
        )

    def test_a_run_that_says_too_little_breaks_nothing(self):
        old, new = load({"\\x": "\\x"}), load({})
        for bad in ({"errors": [["stop", "a.sty", 1]]}, {"unexplained": 3}, {"failed": "stopped after 9 s"}):
            self.assertIsNone(package_pages.compared(old, new | bad, set()))
        self.assertEqual(
            package_pages.compared(load({"\\x": "\\x{1}…"}), load({"\\x": "\\x[1]"}), set())["sig"], []
        )  # … is not known

    def test_every_library_says_how_it_is_loaded(self):
        calc, needed = "tex/generic/pgf/tikzlibrarycalc.code.tex", "\\usepackage{b}\n\\usepackage{a}"
        self.assertEqual(package_pages.loaded_with(calc, {}), "\\usepackage{tikz}\n\\usetikzlibrary{calc}")
        self.assertEqual(package_pages.loaded_with("tex/latex/a/a.sty", {"via": needed}), needed)
        self.assertFalse(package_pages.loaded_with("tex/latex/a/a.sty", {}))

    def test_findings_and_times(self):
        findings = [
            ["warning", "real", "correctness", "a.sty", 3, "m", "n"],
            ["warning", "unread-document", "precision", "a.sty", 3, "m", "n"],
            [
                "warning",
                "package-call-error",
                "correctness",
                "a.sty",
                3,
                "`\\x` called on unknown arguments raises: Oops",
                "\\x",
            ],
            ["info", "hint", "style", "a.sty", 3, "m", "n"],
        ]
        runs = {(n, 2020, "load"): load({"\\x": "\\x"}) | {"files": [f"tex/latex/{n}/{n}.sty"]} for n in "abc"}
        runs |= {("a", 2020, "lint"): lint(4, *findings), ("b", 2020, "lint"): lint(2), ("c", 2020, "lint"): lint(1)}
        files = self.export(runs, "abcd")
        sat = files["index.json"]["stats"]["sat"]
        self.assertEqual(
            (sat["cover"], sat["linted"], sat["rules"], sat["severity"]), ([3, 4], 3, [["real", 1, 1]], {"warning": 1})
        )
        self.assertEqual([files[f"p/{n}.json"]["run"]["rel"] for n in "abc"], [2, 1, 0.5])
        self.assertEqual(sum(n for _, n in sat["times"]["hist"]), 3)
        self.assertNotIn("p/d.json", files)
        self.assertEqual(
            {r[0]: r[9] for r in files["index.json"]["packages"] if len(r) > 9 and r[9]},
            {"a": [1, 1, 0, 200, 4000], "b": [1, 0, 0, 100, 2000], "c": [1, 0, 0, 50, 1000]},
        )

    def test_versions_clashes_and_engines(self):
        said = {
            "pdftex": {"answer": "error", "error": "only Lua", "at": ["a.sty", 3]},
            "xetex": {"answer": "open", "error": "stopped after 90 s"},
            "luatex": {"answer": "ok"},
        }
        files = self.export(
            {
                ("a", 2020, "load"): load({"\\x": "\\x", "\\y": "\\y"}, said=said, engine="luatex"),
                ("b", 2020, "load"): load({"\\x": "\\x"}) | {"files": ["tex/latex/b/b.sty"]},
            },
            "ab",
        )
        page, sat = files["p/a.json"], files["index.json"]["stats"]["sat"]
        self.assertEqual(sat["clash"], [1, 2])
        self.assertEqual((page["runsin"], page["only"]), (["lualatex"], "lualatex"))
        self.assertEqual({i["k"] for i in page["issues"]}, {"clash"})
        of = lambda name: files[f"d-{schema.shard_of(name)}.json"][name]["engines"]
        self.assertEqual(
            of("a"),
            {"pdflatex": "fails: only Lua (a.sty, line 3)", "xelatex": "open: stopped after 90 s", "lualatex": "ok"},
        )
        self.assertEqual(of("b"), {"pdflatex": "ok"})
        listed = files["lists.json"]
        self.assertEqual(files["index.json"]["stats"]["answered"], 2)
        self.assertEqual(
            listed["engines"],
            {
                "pdflatex": {"fails": [0], "ok": [1]},
                "xelatex": {"open": [0]},
                "lualatex": {"ok": [0]},
            },
        )
        self.assertEqual(
            (listed["clash"], listed["tagging"], listed["folders"]),
            ([0, 1], {"compatible": [0]}, {"latex": [0, 1]}),
        )
        self.assertEqual(
            {(row, kind) for row, kind, _ in files["issues.json"]},
            {(0, "clash"), (1, "clash")},
        )
        self.assertEqual(files["n/.json"]["\\x"], [0, 1])

    def test_a_pack_gives_the_same_pages(self):
        with tempfile.TemporaryDirectory() as tmp:
            tlpdb_lists = Path(tmp, "lists")
            tlpdb_lists.mkdir()
            Path(tlpdb_lists, "2020.tlpdb").write_text(
                "name a\ncategory Package\nrevision 1\nrunfiles size=1\n texmf-dist/tex/latex/a/a.sty\n\n"
            )
            sat = Path(tmp, "sat")
            for folder, name, record in (
                ("raw/a", "tex~latex~a~a.sty.2020.load", load({"\\x": "\\x"})),
                (
                    "ctan/only",
                    "only.sty.2020.load",
                    load({"\\y": "\\y{1}"}) | {"files": ["only.sty"], "at": ["only.sty", "2020", "load"]},
                ),
            ):
                Path(sat, folder).mkdir(parents=True)
                Path(sat, folder, name + ".json.gz").write_bytes(
                    gzip.compress(json.dumps(record | {"key": "k", "satex": "s"}).encode())
                )
            Path(sat, "catalogue.json.gz").write_bytes(
                gzip.compress(
                    json.dumps(
                        {
                            "people": {},
                            "packages": {
                                "only": {
                                    "topics": ["maths"],
                                    "license": "lppl",
                                    "ctan": {"path": "/macros/latex/contrib/only"},
                                    "descriptions": [
                                        {
                                            "language": None,
                                            "text": "<p>Superseded by <ref refid='newer'>newer</ref>.</p>",
                                        }
                                    ],
                                    "documentation": [{"href": "ctan:/macros/latex/contrib/only/README.md"}],
                                }
                            },
                        }
                    ).encode()
                )
            )
            releases = tlpdb.releases_of(SATEX, tlpdb_lists)
            pack.pack(pack.gathered(sat, releases), Path(tmp, "packed"))
            pack.pack(pack.gathered(sat, releases), Path(tmp, "again"))
            self.assertEqual(
                [p.read_bytes() for p in sorted(Path(tmp, "packed").iterdir())],
                [p.read_bytes() for p in sorted(Path(tmp, "again").iterdir())],
            )
            ctan = [{"key": "only", "name": "only", "caption": "Only on CTAN"}, {"key": "newer", "name": "newer"}]
            made = [
                tlpdb_site.write(SATEX, tlpdb_lists, Path(tmp, out), ctan=ctan, sat=Path(tmp, at))
                for out, at in (("o1", "sat"), ("o2", "packed"))
            ]
            self.assertEqual(*made)
            page, row = json.loads(made[0]["p/only.json"]), json.loads(made[0]["index.json"])["packages"][2]
            self.assertEqual((page["cmds"][0]["n"], row[0], row[7], row[9][0]), ("\\y", "only", schema.ONLY, 1))
            detail = json.loads(made[0][f"d-{schema.shard_of('only')}.json"])["only"]
            self.assertEqual(
                (detail["instead"], detail["readme"], detail["ctan"]),
                ("newer", "README.md", "/macros/latex/contrib/only"),
            )

    def test_a_package_new_in_tex_live_keeps_its_page_of_ctan(self):
        files = self.export({("a", 2020, "load"): load({})}, ("a", "new"), ctan={"new": load({"\\n": "\\n"})})
        self.assertEqual([c["n"] for c in files["p/new.json"]["cmds"]], ["\\n"])
        runs = {("new", 2020, "load"): load({"\\m": "\\m"})}
        files = self.export(runs, ("a", "new"), ctan={"new": load({"\\n": "\\n"})})
        self.assertEqual([c["n"] for c in files["p/new.json"]["cmds"]], ["\\m"], "a run of TeX Live's takes its place")

    def test_a_repository_names_its_place(self):
        shards = [{} for _ in range(schema.SHARDS)]
        shards[3]["r"] = {
            "contact": {"repository": "https://github.com/o/r"},
            "ship": {"texlive": {"name": "r"}},
            "ctan": "/macros/r",
        }
        index = {"sources": ["texlive", "ctan"], "packages": [], "short": [], "years": [2020]}
        entry = {
            "name": "o/r",
            "url": "https://github.com/o/r",
            "size": 1,
            "releases": [{"tag": "v1", "commit": "a" * 40}],
            "readme": "https://github.com/o/r/blob/x/README.md",
            "page": None,
            "styles": [],
        }
        export.git_pages([entry], index, shards, 0)
        d = shards[schema.shard_of("o/r")]["o/r"]
        self.assertEqual(
            (d["same"], d["ship"], d["ctan"], index["packages"][0][7]),
            ("r", {"texlive": {"name": "r"}}, "/macros/r", schema.GIT),
        )

    def test_the_copy_in_the_repository(self):
        with tempfile.TemporaryDirectory() as tmp:
            self.assertIsNone(pack.first_with_results(Path(tmp, "none")))
            Path(tmp, "copy").mkdir()
            Path(tmp, "copy/rest.json.xz").write_bytes(b"")
            self.assertEqual(pack.first_with_results(Path(tmp, "none"), Path(tmp, "copy")), Path(tmp, "copy"))

    def test_a_name_counts_as_redefined_when_its_meaning_differs(self):
        said = lambda name, body, path: {"name": name, "tag": "macro", "args": "", "body": body, "path": f"/d/{path}"}
        after = [
            said("\\new", "2", "a.sty"),
            said("\\back", "1", "a.sty"),
            said("\\provided", "1", "latex.ltx"),
            {"name": "\\csname", "path": "/d/latex.ltx"},
        ]
        before = {n: [running.meaning(said(n, "1", "latex.ltx"))] for n in ("\\new", "\\back", "\\provided")}
        names = ["\\new", "\\back", "\\provided", "\\csname"]
        runner = mock.Mock(ask=lambda *a, **k: ({"explain": after}, "", 1), meanings=lambda *a: before, setup={})
        # \\x was set in a group, \\seen was explained before
        record = {
            "engine": "pdftex",
            "redefines": [*names, "\\in@ner"],
            "defs": {n: {} for n in (*names, "\\x")} | {"\\seen": {"tag": "macro"}},
            "others": [],
        }
        self.assertIsNone(one_run.confirm(runner, mock.Mock(dist=Path("/d")), "tex/latex/a/a.sty", {"a.sty"}, record))
        self.assertEqual(
            (record["redefines"], list(record["defs"]), record["others"]),
            (["\\new"], ["\\new", "\\seen"], sorted(names[1:])),
        )

    def test_a_command_of_another_encoding_is_the_same(self):
        of = lambda body: running.meaning({"name": "\\ae", "arity": 0, "body": body})
        self.assertEqual(of("\\T1-cmd \\ae \\T1\\ae "), of("\\PU-cmd \\ae \\PU\\ae "))
        self.assertEqual(of("\\T1-cmd \\`\\T1\\` "), of("\\?-cmd \\`\\?\\` "))
        self.assertNotEqual(of("\\T1-cmd \\ae \\T1\\ae "), of("\\char 26"))

    def test_the_packages_that_do_not_load_are_named_with_the_reason(self):
        fails = {"errors": ["no\n good"]}
        runs = {
            (n, y, "load"): load(
                {}, **({} if n == "a" else fails | ({} if n == "b" else {"said": {"pdftex": {"answer": "open"}}}))
            )
            | {"files": [f"tex/latex/{n}/{n}.sty"]}
            for n in "abc"
            for y in (2019, 2020)
        }
        engines = lambda *names: {name: {"answer": "ok"} for name in names}
        with mock.patch.object(totals, "COMMON", 2):
            files = self.export(runs, "abc")
        got, behind = files["index.json"]["stats"]["sat"]["common"]["loads"], files["lists.json"]["common"]
        self.assertEqual(got["names"], [["b", {"2019": ["bad", "no good", ""], "2020": ["bad", "no good", ""]}]])
        names = [r[0] for r in files["index.json"]["packages"]]
        for y in ("2019", "2020"):
            self.assertEqual({n for n, of in got["names"] if y in of}, {names[i] for i in behind["bad"].get(y, [])})
        self.assertNotIn("why", files["p/b.json"])
        self.assertEqual(
            [
                schema.takes(t)
                for t in (
                    {"shell": True},
                    {"shell": False, "said": engines("luatex", "xetex")},
                    {"shell": False, "said": engines("eptex")},
                    {"shell": False, "said": engines("pdftex")},
                )
            ],
            ["needs -shell-escape", "LuaTeX or XeTeX only", "pTeX only", ""],
        )

    def test_the_rows_behind_the_changes_add_up_to_them(self):
        one = lambda n, y, names: load({x: x for x in names}) | {"files": [f"tex/latex/{n}/{n}.sty"]}
        runs = {
            ("a", 2018, "load"): one("a", 2018, ["\\x", "\\y"]),
            ("a", 2019, "load"): one("a", 2019, ["\\x"]),
            ("a", 2020, "load"): one("a", 2020, ["\\x", "\\z"]),
            ("b", 2018, "load"): one("b", 2018, ["\\x"]),
            ("b", 2019, "load"): one("b", 2019, ["\\x"]),
            ("b", 2020, "load"): one("b", 2020, ["\\x"]),
        }
        with mock.patch.object(totals, "COMMON", 2):
            got = self.export(runs, "ab", years=(2018, 2019, 2020))["index.json"]["stats"]["sat"]["common"]["changes"]
        self.assertEqual(got["rows"], [["a", 2018, 2019, 1, 0, 0], ["a", 2019, 2020, 0, 0, 1]])
        for p in got["pairs"]:
            self.assertEqual(
                [p["gone"], p["added"]], [sum(r[i] for r in got["rows"] if r[1] == p["from"]) for i in (3, 5)]
            )

    def test_only_findings_on_the_package_are_published(self):
        row = lambda rule, severity="warning", category="correctness": [
            severity,
            rule,
            category,
            "a.sty",
            3,
            "text",
            "\\x",
        ]
        shown = lambda **l: [
            x[1]
            for x in self.export(
                {
                    ("a", 2020, "load"): load({}, **l),
                    ("a", 2020, "lint"): lint(
                        1,
                        row("write-without-open"),
                        row("raised-error", "error"),
                        row("undefined-control-sequence", "error"),
                        row("unread-document", category="precision"),
                        row("new-redefines", "error"),
                        row("group-local-definition", category="style"),
                        row("expl3-type", category="style"),
                    ),
                }
            )["p/a.json"].get("lint", [])
        ]
        self.assertEqual(shown(), ["write-without-open"])
        # satex could not follow: no word on the error; it could: it is the package's
        self.assertEqual(shown(errors=["no"], said={"pdftex": {"answer": "open"}}), ["write-without-open"])
        self.assertEqual(shown(errors=["no"]), ["write-without-open", "raised-error", "undefined-control-sequence"])

    def said(self, message="", line=7, unknown=()):
        """The rows of a run that raises an error with this message, "" for none."""
        error = {"kind": "message", "detail": "errmessage", "key": message, "file": "a.sty", "line": line}
        return {"occurrences": [error] * bool(message), "diagnostics": list(unknown)}

    def test_an_error_of_a_dropped_path_is_not_raised(self):
        def dropped(error, line=7, end=""):
            message = f"a path raising {error}{end} was dropped: the document is assumed to compile"
            return {"code": "assumed-compiles", "message": message, "file": "a.sty", "line": line}

        counted = [["Missing number", "a.sty", 7]]
        for note in (dropped("Missing number"), dropped("Missing number", end=" (approximated: may be spurious)")):
            self.assertEqual(one_run.raised(self.said("Missing number", 7, [note])), [])
        for note in (dropped("Missing number", 8), dropped("Missing number inserted"), dropped("Missing")):
            self.assertEqual(one_run.raised(self.said("Missing number", 7, [note])), counted)
        self.assertEqual(one_run.raised(self.said("Missing number", 7)), counted)

    def test_an_error_that_may_come_of_an_undecided_number_is_open(self):
        unknown = {"code": "undecided-number", "message": "not known", "file": "a.sty", "line": 7}
        self.assertEqual(
            one_run.answer(self.said("Missing number", 7, [unknown])), {"answer": "open", "error": "not known"}
        )
        self.assertEqual(
            one_run.answer(self.said("Missing number", 8, [unknown])),
            {"answer": "error", "error": "Missing number", "at": ["a.sty", 8]},
        )
        self.assertEqual(one_run.answer(self.said()), {"answer": "ok"})
        self.assertEqual(one_run.answer(None, "stopped after 90 s"), {"answer": "open", "error": "stopped after 90 s"})

    def tried(self, message, year=2026, form="latex2e"):
        """What [`one_run.tried`] finds of a file, `message(engine, settings)` the error a run raises."""

        def ask(_tree, _file, _queries, engine, _limit, more):
            return self.said(message(engine, more)), "", 1

        with tempfile.TemporaryDirectory() as tmp:
            (Path(tmp) / "tex/platex/base").mkdir(parents=True)
            runner, tree = mock.Mock(ask=ask, newest=2026), mock.Mock(dist=Path(tmp), year=year)
            _, engine, settings, said = one_run.tried(runner, tree, "a.sty", form, [], 90)
        return engine, settings, {engine: str(of["answer"]) for engine, of in said.items()}

    def test_every_file_is_loaded_in_every_engine(self):
        every = {"pdftex": "ok", "xetex": "ok", "luatex": "ok", "eptex": "ok"}
        self.assertEqual(self.tried(lambda *_: ""), ("pdftex", {}, every))
        lua = lambda engine, _: "" if engine == "luatex" else "no"
        no = dict.fromkeys(every, "error")
        self.assertEqual(self.tried(lua), ("luatex", {}, no | {"luatex": "ok"}))
        self.assertEqual(self.tried(lambda *_: "", form="plain"), ("pdftex", {}, {"pdftex": "ok"}))
        # what nothing loads is not asked in the engines of Japanese
        self.assertEqual(self.tried(lambda *_: "no")[2], {"pdftex": "error", "xetex": "error", "luatex": "error"})

    def test_an_older_release_is_asked_until_an_engine_loads_the_file(self):
        self.assertEqual(self.tried(lambda *_: "", 2019)[2], {"pdftex": "ok"})
        others = lambda engine, _: "no" if engine == "pdftex" else ""
        self.assertEqual(self.tried(others, 2019), ("xetex", {}, {"pdftex": "error", "xetex": "ok"}))

    def test_a_file_that_runs_a_program_gets_a_shell(self):
        self.assertEqual(
            self.tried(lambda _, more: "" if more else "no", 2019), ("pdftex", one_run.SHELL, {"pdftex": "ok"})
        )

    def test_who_loads_a_package_and_with_which_option(self):
        row = lambda name, by, certain=1: ["package", name, by, "", "read", 1, certain]
        model = {"rows": [{"feature": "a/colour", "loads": ["c.sty", "c.def"]}, {"feature": "a/b", "loads": ["b.sty"]}]}
        runs = {("tex/latex/a/a.sty", 2020, "load"): load({}, loads=[row("b", "a"), row("d", "b")], model=model)}
        page = package_pages.package_page("a", runs, [2020], {})
        self.assertEqual(page["uses"], {"b.sty": "", "c.sty": "a/colour"})
        packages = {n: {"run": [f"texmf-dist/tex/latex/{n}/{n}.sty"]} for n in "abcd"}
        self.assertEqual(package_pages.users_of({"a": page}, packages), {"b": {"a": ""}, "c": {"a": "a/colour"}})
        runs = {("tex/latex/a/a.sty", 2020, "load"): load({}, loads=[row("b", "a", 0)])}
        page = package_pages.package_page("a", runs, [2020], {})
        self.assertEqual((page["uses"], page["loads"]), ({}, [["package", "b", "a", "", "undecided"]]))

    def test_a_load_that_reads_nothing_is_none(self):
        row = lambda kind, by, status: [kind, "k", by, "", status, 1, 1]
        loads = lambda *rows: package_pages.loaded_by({"loads": list(rows)})
        # another file of the same name stood for it
        self.assertEqual(loads(row("input", "x", "read"), row("package", "g", "already-loaded")), [])
        for again in ("already-loaded", "reconfigured"):
            self.assertEqual(
                loads(row("package", "x", "read"), row("package", "g", again)),
                [["package", "k", "x", "", "read"], ["package", "k", "g", "", "read"]],
            )
        self.assertEqual(loads(row("package", "g", "not-found")), [["package", "k", "g", "", "missing"]])

    def test_a_load_by_a_hook_is_kept(self):
        row = lambda name, file, depth: {"kind": "package", "name": name, "by": None, "file": file, "depth": depth}
        rows = [row("a", "<load.alone>", 0), row("hooked", "a.sty", 0), row("late", "latex.ltx", 0)]
        got = dict.fromkeys(("side-effects", "files", "occurrences", "diagnostics"), [])
        got["dependencies"] = [r | {"status": "read", "certain": True} for r in rows]
        record = one_run.reduced(got, set(), set(), Path("/dist"))
        self.assertEqual([r[1] for r in package_pages.loaded_by(record)], ["hooked", "late"])

    def test_a_key_belongs_to_the_file_that_writes_it(self):
        """A run through a document places a key at the load, and the file that writes it under `defined`."""
        at = lambda key, path, **more: {"key": key, "kind": "code", "path": path} | more
        got = dict.fromkeys(("side-effects", "files", "occurrences", "diagnostics", "dependencies"), [])
        got["keys"] = [
            at("a/own", "/out/start.tex", defined={"path": "/dist/a.sty"}),
            at("a/direct", "/dist/a.sty"),
            at("b/other", "/dist/a.sty", defined={"path": "/dist/b.sty"}),
        ]
        record = one_run.reduced(got, {"a.sty"}, set(), Path("/dist"))
        self.assertEqual([k["key"] for k in record["keys"]], ["a/own", "a/direct"])

    def test_a_page_names_why_a_run_has_no_result_and_not_that_there_was_none(self):
        why = lambda **runs: pack.origin({2026: {"a": {"rev": 2}}}, 2026, 2026, "a", 2, {"2026": {"a": runs}})["why"]
        self.assertIsNone(why(lint="not run"))
        self.assertEqual(why(lint="stopped after 90 s"), "lint: stopped after 90 s")
        files = self.export({("a", 2020, "load"): {"failed": "stopped after 15 s", "key": "", "satex": ""}}, "ab")
        open_ = lambda name: files[f"d-{schema.shard_of(name)}.json"][name].get("open")
        self.assertEqual([open_("a"), open_("b")], ["stopped after 15 s", None])

    def test_every_year_counts_the_packages_run_in_it(self):
        fails = {"errors": [["stop", "a.sty", 1]]}
        named = lambda n, **more: load({}, **more) | {"files": [f"tex/latex/{n}/{n}.sty"]}
        files = self.export(
            {
                ("a", 2019, "load"): named("a"),
                ("a", 2020, "load"): named("a") | fails,
                ("b", 2019, "load"): named("b"),
                ("b", 2020, "load"): named("b"),
                ("c", 2020, "load"): named("c") | fails | {"said": {"pdftex": {"answer": "open"}}},
            },
            "abc",
        )
        self.assertEqual(
            files["index.json"]["stats"]["sat"]["releases"],
            [{"ok": 2, "bad": 0, "packages": 2}, {"ok": 1, "bad": 1, "packages": 3}],
        )
        self.assertEqual(files["lists.json"]["bad"], {"2019": [], "2020": [0]})

    def test_plots_over_releases_stand_on_the_same_packages(self):
        t = lambda to, **more: {"to": to, "gone": [], "sig": [], "new": []} | more
        page = lambda ran, works, tls: {"ran": ran, "works": works, "tls": tls}
        three = page(
            [2019, 2022, 2025],
            {"2019": "ok", "2022": "ok", "2025": "ok"},
            {"2019": t(2022, new=["\\n"]), "2022": t(2025, gone=["\\g"], new=["\\n"])},
        )
        waits = page([2019, 2022, 2025], {"2019": "stop", "2022": "ok"}, {"2019": t(2022)})
        young = page([2022, 2025], {"2022": "ok", "2025": "ok"}, {"2022": t(2025)})
        pages = {"a": three, "b": three, "waits": waits, "young": young}
        with mock.patch.object(totals, "COMMON", 2):
            got, behind = totals.common(pages, [2019, 2020, 2022, 2025])
        self.assertEqual(got["loads"], {"packages": 3, "years": [2019, 2022, 2025], "ok": [2, 3, 2], "bad": [1, 0, 0]})
        self.assertEqual(
            got["changes"],
            {
                "packages": 2,
                "pairs": [
                    {"from": 2019, "to": 2022, "lost": 0, "altered": 0, "grew": 2, "gone": 0, "added": 2},
                    {"from": 2022, "to": 2025, "lost": 2, "altered": 0, "grew": 0, "gone": 2, "added": 2},
                ],
            },
        )
        self.assertEqual(
            behind,
            {
                "loads": {"a", "b", "waits"},
                "bad": {"2019": ["waits"], "2022": [], "2025": []},
                "open": {"2019": [], "2022": [], "2025": ["waits"]},
                "changes": {"a", "b"},
                "changed": {k: mock.ANY for k in ("2022", "2025")},
            },
        )
        self.assertEqual(
            [len(behind["changed"][str(p["to"])]) for p in got["changes"]["pairs"]],
            [p["lost"] + p["altered"] + p["grew"] for p in got["changes"]["pairs"]],
        )
        with mock.patch.object(totals, "COMMON", 2):
            got, _ = export.compared_releases(pages, [2019, 2022, 2025], lambda name: 0)
        self.assertEqual(got["loads"]["names"], [["waits", {"2019": ["bad", "", ""], "2025": None}]])  # not settled
        # 2019 has only just begun: three of seven
        with mock.patch.object(totals, "COMMON", 2):
            got, _ = totals.common(
                pages
                | {f"y{i}": young for i in range(3)}
                | {f"n{i}": page([2025], {"2025": "ok"}, {}) for i in range(9)},
                [2019, 2022, 2025],
            )
        self.assertEqual((got["loads"]["packages"], got["loads"]["years"]), (7, [2022, 2025]))
        with mock.patch.object(totals, "COMMON", 4):
            got, _ = totals.common(pages, [2019, 2022, 2025])
        self.assertEqual((got["loads"]["years"], "changes" in got), ([2022, 2025], False))

    def test_a_change_no_run_confirmed_is_unchecked(self):
        seems = load({"\\x": "\\x", "\\par": "\\par"}) | {"redefines": ["\\par"]}
        page = lambda r: self.export({("a", 2020, "load"): r})["p/a.json"]
        self.assertEqual((page(seems)["changed"], [c["n"] for c in page(seems)["cmds"]]), ("unchecked", ["\\x"]))
        self.assertEqual([c["n"] for c in page(seems | {"checked": one_run.CHECKED})["changed"]], ["\\par"])

    def test_a_page_says_when_which_version_was_analyzed(self):
        run = load({"\\x": "\\x"}) | {"day": 20814, "program": "0.2.11", "rev": 1}
        files = self.export({("a", 2020, "load"): run, ("b", 2020, "load"): load({})}, "ab")
        analyzed = {"day": 20814, "by": "0.2.11", "version": "1", "rev": 1, "of": 2020, "took": 1.0}
        self.assertEqual(files["p/a.json"]["analyzed"], files["p/a.json"]["analyzed"] | analyzed)
        shipped = {2020: {"a": {"rev": 5}}}
        self.assertEqual(pack.origin(shipped, 2020, 2020, "a", 3, {}), {"of": 2020, "now": 5, "why": None})
        self.assertIsNone(pack.origin(shipped, 2020, 2020, "a", 5, {})["now"])
        self.assertNotIn("day", files["p/b.json"]["analyzed"])  # an old run told none
        days = [schema.field(row, schema.Column.ANALYZED) for row in files["index.json"]["packages"]]
        self.assertEqual(days, [20814, 0])

    def findings(self, files):
        return schema.field(files["index.json"]["packages"][0], schema.Column.NUMBERS)[1]

    def test_a_page_names_what_was_never_run(self):
        runs = {("a", 2020, "load"): load({"\\x": "\\x"}) | {"depth": schema.Depth.LOADED}}
        self.assertEqual(self.export(runs)["p/a.json"]["unchecked"], ["signatures", "lint"])
        runs = {("a", 2020, "load"): load({"\\x": "\\x"}), ("a", 2020, "lint"): lint(1)}
        files = self.export(runs)
        self.assertNotIn("unchecked", files["p/a.json"])
        self.assertEqual(self.findings(files), 0)
        unsure = self.export(runs | {("a", 2020, "lint"): lint(1) | {"lint": None}})
        self.assertIsNone(self.findings(unsure))  # not none: satex did not say which are sure
        self.assertNotIn("findings", unsure["index.json"]["stats"]["sat"]["releases"][-1])
        runs["a", 2020, "load"] |= {"depth": schema.Depth.EXPLAINED, "unexplained": 1, "defs": {"\\x": {"f": 0}}}
        self.assertEqual(self.export(runs)["p/a.json"]["unchecked"], ["signatures"])
        runs["a", 2020, "load"]["defs"]["\\y"] = {"f": 0, "tag": "macro"}
        self.assertNotIn("unchecked", self.export(runs)["p/a.json"])

    def test_the_nature_of_a_clash(self):
        page = lambda h=None, loads=(), main="a.sty": {
            "main": main,
            "files": [],
            "cmds": [{"n": "\\x"} | ({"h": h} if h else {})],
            "loads": loads,
        }
        how = lambda a, b: (totals.nature("\\x", a, b), totals.nature("\\x", b, a))
        self.assertEqual(how(page("1"), page("1", main="b.sty")), ("same",) * 2)
        self.assertEqual(how(page("1"), page("2", main="b.sty")), ("differs",) * 2)
        self.assertEqual(
            how(page("1", loads=[["package", "b", "", "", "read"]]), page("2", main="b.sty")), ("wraps",) * 2
        )
        self.assertEqual(how(page(), page("2", main="b.sty")), (None,) * 2)

    def test_a_clash_names_both_definitions(self):
        page = lambda path, use: {
            "main": path,
            "files": [path],
            "cmds": [{"n": "\\x", "f": 0, "l": 3, "h": use, "use": use}],
            "loads": [],
        }
        self.assertEqual(
            export.compared("\\x", page("a.sty", "\\x{a}"), page("b.sty", "\\x")),
            {"how": "differs", "at": ["a.sty", 3], "theirs": ["b.sty", 3], "args": True},
        )

    def test_the_history_of_a_command(self):
        page = {
            "ran": [2019, 2022, 2025],
            "tls": {
                "2019": {"to": 2022, "new": ["\\n"], "gone": ["\\g"], "sig": [["\\s", "", "{1}"]]},
                "2022": {"to": 2025, "new": [], "gone": ["\\n"], "sig": []},
            },
        }
        self.assertEqual(
            totals.history({"a": page}, {"a": 3}),
            {
                "\\g": [[3, [2019, 2019], [2019, 2022], []]],
                "\\n": [[3, [2019, 2022], [2022, 2025], []]],
                "\\s": [[3, [2019, 2019], 0, [[2019, 2022]]]],
            },
        )

    def test_a_version_in_what_a_file_says(self):
        self.assertEqual(
            [
                schema.version_of(i)
                for i in (
                    "2023/08/05 v3.6o Customizing captions (AR)",
                    "2020-01-02 1.61803398 x",
                    "2020/01/02 A package",
                    "",
                )
            ],
            ["3.6o", "1.61803398", "", ""],
        )

    def test_how_a_command_is_called(self):
        self.assertEqual(
            [
                schema.usage_of("\\x", d)
                for d in (
                    {"usage": "\\x{1}"},
                    {"usage": "\\x", "takes": {"max": 0}},
                    {"usage": "\\x", "takes": {"max": 0, "unseen": True}},
                    {},
                )
            ],
            ["\\x{1}", "", None, None],
        )

    def test_gone_commands_are_issues(self):
        files = self.export(
            {
                ("a", 2019, "load"): load({"\\gone": "\\gone", "\\x": "\\x"}),
                ("a", 2020, "load"): load({"\\x": "\\x{1}"}),
            }
        )
        self.assertEqual(
            files["issues.json"],
            [[0, "gone", "\\gone was there in TeX Live 2019 and is gone"], [0, "sig", "\\x is now \\x{1}"]],
        )
        self.assertEqual(files["lists.json"]["broken"], {"2020": [0]})

    def test_nothing_collected(self):
        index = self.export({})["index.json"]
        self.assertNotIn("sat", index["stats"])
        self.assertTrue(all(len(r) < 10 for r in index["packages"]))


FAKE = """#!/usr/bin/python3
import json, os, sys
row = {"name": "\\\\x", "tag": "variable-definition", "path": "/DIST/tex/latex/a/a.sty", "line": 1, "body": "1"}
if sys.argv[1] == "--version":
    said = {"version": "1", "commit": "c", "source": "s"}
elif "package-list" in sys.argv:
    os.execv("/SATEX", ["satex", *sys.argv[1:]])
elif "--request" in sys.argv:
    request = json.load(open(sys.argv[sys.argv.index("--request") + 1]))
    rows = {"project": [{"kind": "document", "kernel": "2025-11-01"}]}
    if request["file"].endswith("a.sty"):
        rows |= dict.fromkeys(("side-effects", "definitions", "scope", "explain"), [row])
    said = [{"type": q["type"], "records": rows.get(q["type"], [])} for q in request["queries"]]
else:
    said = []
print(json.dumps(said))
"""


class Answers(unittest.TestCase):
    def test_a_query_that_failed_is_not_one_without_records(self):
        none, stopped = [{"code": "x"}], [{"code": "budget-exhausted", "message": "steps"}]
        said = lambda **of: [{"type": kind, **answer} for kind, answer in of.items()]
        whole = said(definitions={"records": []}, diagnostics={"records": none})
        self.assertEqual(running.answers(whole), ({"definitions": [], "diagnostics": none}, ""))
        self.assertEqual(running.answers(said(diagnostics={"records": stopped}))[1], "stopped, steps")
        for lost in ({"error": "takes no limit"}, {"records": None}, {}):
            for kind in ("definitions", "diagnostics"):
                why = running.answers(said(**{"docs": {"records": []}, kind: lost}))[1]
                self.assertIn(kind, why)


class Sources(unittest.TestCase):
    """What a TeX file says is satex's to tell: the collector opens one for its digest alone."""

    def tree(self, root):
        dist = root / "texmf-dist"
        for file in ("tex/latex/a/a.sty", "tex/latex/a/a.def", "doc/latex/a/a.tex", "source/latex/a/a.dtx"):
            (dist / file).parent.mkdir(parents=True, exist_ok=True)
            (dist / file).write_text("\\RequirePackage{b}[2030/01/01]")
        (root / "bin/x").mkdir(parents=True)
        (root / "bin/x/kpsewhich").touch()
        (root / "tlpkg").mkdir()
        (root / "tlpkg/texlive.tlpdb").write_text(
            "name a\ncategory Package\nrevision 1\nrunfiles size=1\n texmf-dist/tex/latex/a/a.sty\n"
            " texmf-dist/tex/latex/a/a.def\ndocfiles size=1\n texmf-dist/doc/latex/a/a.tex\n"
            "srcfiles size=1\n texmf-dist/source/latex/a/a.dtx\n\n"
        )
        satex = root / "satex"
        satex.write_text(FAKE.replace("/DIST", str(dist)).replace("/SATEX", str(SATEX)))
        satex.chmod(0o755)
        return satex

    def watched(self, root, satex, found):
        """Adds to `found` each TeX file below `root` that is opened but for its digest, and each program but satex.
        Gives the list that ends it when emptied: a hook stays."""
        watching = [True]

        def hook(event, args):
            if not watching:
                return
            if event == "subprocess.Popen" and str(satex) not in map(str, args[1]):
                found.append(args[1])
            if event != "open" or args[2] & (os.O_WRONLY | os.O_RDWR):
                return
            file, frame, callers = Path(str(args[0])), sys._getframe(), set()
            if not file.is_relative_to(root) or file.suffix not in outside.TEX:
                return
            while frame := frame.f_back:
                callers.add((Path(frame.f_code.co_filename).name, frame.f_code.co_name))
            if ("tree.py", "digest") not in callers:
                found.append(file)

        sys.addaudithook(hook)
        return watching

    def run_all(self, root, satex, out):
        """Every command that runs satex, on one package at each place, and the site's files made of it."""
        common = ["--satex", str(satex), "--out", str(out), "--tree", f"2026={root}"]
        pins = root / "extra.txt"
        pins.write_text(f"https://github.com/o/a 1={'0' * 40}\n")
        machine.keep(out / "catalogue.json.gz", {"packages": {"b": {"ctan": {"path": "/macros/b.sty"}}}, "people": {}})

        archive = io.BytesIO()
        with zipfile.ZipFile(archive, "w") as files:
            files.writestr("a/a.sty", "\\RequirePackage{b}")
            files.writestr("a/a.ins", "\\generate{}")
        found = lambda *_: archive.getvalue()
        commands = [
            ["collect", *common, "--pack", str(out)],
            ["extra", *common, "--list", str(pins)],
            ["ctan", *common],
        ]
        for command in [*commands, ["pack", "--satex", str(satex), "--out", str(out), "--to", str(out / "pack")]]:
            with (
                mock.patch.object(sys, "argv", ["texdb.py", *command]),
                mock.patch.object(outside, "fetched", found),
                mock.patch.object(outside, "fetch", found),
                contextlib.redirect_stdout(io.StringIO()),
            ):
                args = texdb.arguments()
                args.run(args)
        return tlpdb_site.write(satex, out / "lists", out / "site", sat=out / "pack")

    def test_no_source_is_read_for_its_content(self):
        found = []
        with tempfile.TemporaryDirectory() as tmp:
            root, out = Path(tmp, "2026").resolve(), Path(tmp, "out").resolve()
            root.mkdir()
            satex = self.tree(root)
            watching = self.watched(Path(tmp).resolve(), satex, found)
            files = self.run_all(root, satex, out)
            watching.clear()
            made = {
                str(path.relative_to(out)).split("/")[1]
                for path in out.glob("*/*/**/*.load.json.gz")
                if "raw" not in path.relative_to(out).parts[0]
            }
        self.assertEqual([c["n"] for c in json.loads(files["p/a.json"])["cmds"]], ["\\x"])
        self.assertEqual(made, {"o~a", "b"})
        self.assertEqual(found, [])

    def test_a_lint_waits_for_the_load_of_its_file(self):
        def slow(*args):
            time.sleep(0.3)
            return one_run.load_run(*args)

        with tempfile.TemporaryDirectory() as tmp:
            root, out = Path(tmp, "2026"), Path(tmp, "out")
            root.mkdir()
            command = [
                "texdb.py",
                "collect",
                "--satex",
                str(self.tree(root)),
                "--out",
                str(out),
                "--jobs",
                "2",
                "--pack",
                tmp,
            ]
            with (
                mock.patch.object(sys, "argv", [*command, "--tree", f"2026={root}"]),
                mock.patch.object(collection, "load_run", slow),
                contextlib.redirect_stdout(io.StringIO()),
            ):
                args = texdb.arguments()
                args.run(args)
            said = [machine.read_kept(at).get("failed") for at in out.glob("raw/**/*.lint.json.gz")]
        self.assertTrue(said)
        self.assertNotIn(schema.NOT_RUN, said)

    def test_a_command_is_explained_once_for_a_package(self):
        """Not by each file that loads the one that defines it."""
        asked = []

        def ask(_tree, _file, queries, *_, **__):
            asked.append(queries[0]["names"])
            return (
                {"explain": [{"name": n, "tag": "macro", "path": f"{tmp}/a.sty", "line": 3} for n in asked[-1]]},
                "",
                1,
            )

        runner = mock.Mock(ask=ask)
        with tempfile.TemporaryDirectory() as tmp:
            tree = mock.Mock(dist=Path(tmp))
            of = collection.Collection(Path(tmp), runner, {2026: tree}, 90, collection.Part.ALL)
            with mock.patch.object(collection, "described"):
                for name in ("a", "b"):
                    task = collection.Task(2026, "a", f"{name}.sty", "load", frozenset({"a.sty"}))
                    made = {"defs": {"\\x": {"f": 0, "l": 3}}, "files": ["a.sty"], "redefines": []}
                    of.explain(task, made)
                    self.assertNotIn("unexplained", made)
        self.assertEqual(asked, [["\\x"]])

    def test_the_families_a_command_reads_come_with_its_explanation(self):
        def ask(_tree, _file, queries, *_, **__):
            self.assertEqual([q["type"] for q in queries], ["explain", "options"])
            self.assertEqual(queries[1]["names"], queries[0]["names"])
            rows = [{"name": n, "tag": "macro", "path": "/d/a.sty", "line": 3} for n in queries[0]["names"]]
            said = [{"for": "\\x", "family": f} for f in ("/a", "a")]
            return {"explain": rows, "options": said}, "", 1

        made = {"defs": {n: {"f": 0, "l": 3} for n in ("\\x", "\\y")}, "files": ["a.sty"], "redefines": []}
        one_run.explain(mock.Mock(ask=ask), None, None, {"a.sty"}, made, 90, "/d")
        x, y = (package_pages.command(n, made["defs"][n], {}) for n in ("\\x", "\\y"))
        self.assertEqual((x["fam"], "fam" in y), (["/a", "a"], False))

    def test_a_run_that_ends_sooner_forgets_no_command(self):
        """What the last run told of a command stays where the time ends first, unless its definition changed."""
        asked = []

        def ask(_tree, _file, queries, *_, **__):
            asked.extend(queries[0]["names"])
            rows = [{"name": n, "tag": "macro", "path": "/d/a.sty", "line": 3, "effective": "new"} for n in asked]
            return {"explain": rows}, "", 90

        names = ["\\" + "x" * (i + 1) for i in range(one_run.AT_ONCE + 2)]
        before = {"defs": {n: {"f": 0, "l": 1, "h": "1", "tag": "macro", "effective": "old"} for n in names[1:]}}
        defs = {n: {"f": 0, "l": 3, "h": "2" if n == names[-1] else "1"} for n in names}
        made = {"defs": defs, "files": ["a.sty"], "redefines": []}
        one_run.explain(mock.Mock(ask=ask), None, None, {"a.sty"}, made, 90, "/d", before=before)
        self.assertEqual(asked[:2], [names[0], names[-1]], "what no run told comes first")
        said = {n: d["effective"] for n, d in defs.items()}
        self.assertEqual(said, {n: "new" if n in asked else "old" for n in names})
        self.assertNotIn("unexplained", made)

    def test_a_run_goes_on_until_it_finds_nothing_more(self):
        names, asked = ["\\" + "x" * (i + 1) for i in range(2 * one_run.AT_ONCE)], []

        def ask(_tree, _file, queries, *_, **__):
            asked.append(queries[0]["names"])
            rows = [{"name": n, "tag": "macro", "path": "/d/a.sty", "line": 3} for n in asked[-1]]
            return {"explain": rows}, "", 90

        before, due = None, []
        for _ in range(2):
            made = {"defs": {n: {"f": 0, "l": 3} for n in names}, "files": ["a.sty"], "redefines": [], "limit": 90}
            one_run.explain(mock.Mock(ask=ask), None, None, {"a.sty"}, made, 90, "/d", before=before)
            due.append((made.get("unexplained"), records.unfinished(made, 90)))
            before = made
        self.assertEqual(due, [(one_run.AT_ONCE, True), (None, False)])
        self.assertEqual(sorted(asked[0] + asked[1]), sorted(names))
        cut = {"unexplained": 1, "limit": 90}
        self.assertTrue(records.unfinished(cut, 90), "a record of before this was told")
        self.assertEqual([records.unfinished(cut | {"ended": True}, limit) for limit in (90, 91)], [False, True])

    def test_a_package_of_ctan_is_due_while_a_load_of_it_goes_on(self):
        full = {"key": f"{schema.FORMAT} now", "limit": 60}
        more = full | {"unexplained": 3}
        cut = full | {"again": "stopped after 60 s", "tries": 1}
        for loads, due in (((full,), False), ((full, more), True), ((more | {"ended": True},), False),
                           ((cut,), True), ((cut | {"tries": records.TRIES},), False),
                           # of a file that the archive has no more
                           ((full, more | {"key": f"{schema.FORMAT} before"}), False)):
            with tempfile.TemporaryDirectory() as tmp:
                for i, load_ in enumerate(loads):
                    machine.keep(Path(tmp, f"{i}.sty.2026.load.json.gz"), load_)
                machine.keep(Path(tmp, "0.sty.2026.lint.json.gz"), more)
                machine.keep(Path(tmp, "done.json.gz"), {"archive": "now"})
                self.assertEqual(outside.open_ended(Path(tmp), 2026, 60), due, loads)

    def test_a_slow_machine_takes_no_record_away(self):
        good = {"key": "k", "format": 1, "said": {"luatex": {"answer": "ok"}}}
        cut = good | {"said": {"luatex": {"answer": "open", "error": "stopped after 60 s"}}}
        self.assertEqual(records.whole(cut, good), good | {"again": "stopped after 60 s", "tries": 1})
        self.assertEqual(records.whole(good | {"failed": "stopped after 9 s"}, good)["again"], "stopped after 9 s")
        kept = records.whole(cut, good) | {"limit": 60}
        self.assertEqual([records.settled(of, "k", 60) for of in (kept, good)], [False, True])
        for _ in range(records.TRIES - 1):
            kept = records.whole(cut, kept)
        self.assertTrue(records.settled(kept, "k", 60), "one that is always cut is not tried for ever")
        other_satex = records.whole(cut | {"satex": "2", "limit": 60}, kept)
        self.assertEqual((other_satex["tries"], records.settled(other_satex, "k", 60)), (1, False))
        other, failed = good | {"key": "other"}, good | {"failed": ""}
        for new, old in ((good, cut), (cut, None), (cut, cut), (cut, other), (cut, failed)):
            self.assertIs(records.whole(new, old), new)

    def test_the_watch_sees_a_source_and_a_program(self):
        found = []
        with tempfile.TemporaryDirectory() as tmp:
            source = Path(tmp).resolve() / "a.sty"
            source.write_text("x")
            watching = self.watched(source.parent, "satex", found)
            source.read_text()
            tree.digest(source)
            subprocess.run(["/bin/true", str(source)], check=True)
            watching.clear()
        self.assertEqual(found, [source, ["/bin/true", str(source)]])


class Queue(unittest.TestCase):
    """What the runs leave to others on the machine, and what a queue does with an end."""

    def room(self, **limits):
        room = work.Room(Path("/"), **limits)
        room.used, room.measured = 1, float("inf")
        return room

    def test_above_the_load_only_the_oldest_piece_of_work_goes_on(self):
        room = self.room(always=1, load=4)
        room.turns[:] = ["another thread", threading.get_ident()]
        with mock.patch.object(work.os, "getloadavg", lambda: (30, 0, 0)):
            self.assertEqual(room.lacks(), "the load is 30")
            room.turns.pop(0)
            self.assertEqual(room.lacks(), "")

    def test_without_memory_or_disk_nothing_starts(self):
        self.assertIn("memory", self.room(memory=1 << 60).lacks())
        self.assertIn("the disk", self.room(disk=1 << 60).lacks())
        self.assertIn("has its", self.room(most=0).lacks())

    def test_the_newest_run_ends_when_memory_gets_short(self):
        room = self.room(memory=1 << 60)
        with room.run() as ends:
            self.assertTrue(ends())
            room.running.append("a newer one")
            self.assertFalse(ends())
            room.running.pop()

    def test_a_satex_that_does_not_start_stops_the_queue(self):
        with tempfile.TemporaryDirectory() as tmp:
            satex, tree = Path(tmp, "satex"), type("T", (), {"bin": Path(tmp), "clock": "2020-01-01"})
            satex.write_text("#!/bin/sh\necho '{}'\n")
            satex.chmod(0o755)
            runner = running.Runner(satex, Path(tmp), work.Room(Path(tmp), load=1e9))
            satex.unlink()
            made = []
            with self.assertRaisesRegex(work.NoStart, "did not start 5 times in a row: .*(No such file|not found)"):
                work.work_off(runner.room, "ab", lambda item: made.append(runner.run(tree, [], 1)), jobs=2)
        self.assertEqual(made, [])

    def test_nothing_begins_after_the_end(self):
        room, made = self.room(load=1e9), []
        self.assertEqual(work.work_off(room, "abc", made.append, jobs=2, most=2), ["a", "b"])
        room.end = 0
        self.assertEqual(work.work_off(room, "abc", made.append), [])
        self.assertEqual(sorted(made), ["a", "b"])

    def test_an_error_of_one_ends_all(self):
        room, made = self.room(load=1e9), []

        def make(item):
            made.append(item)
            raise KeyError(item)

        self.assertRaises(KeyError, work.work_off, room, "abc", make)
        self.assertEqual(made, ["a"])


class News(unittest.TestCase):
    """What a check of CTAN and TeX Live finds, on small lists."""

    known = {"a": "/macros/a", "b": "/macros/b", "c": "/macros/c"}

    def ctan(self, paths, changes=()):
        events = news.ctan_events(self.known, paths, dict(changes), "2026-12-25", "2026-12-27")
        return [(e.what, e.name, e.before) for e in events]

    def test_a_new_package(self):
        self.assertEqual(self.ctan(self.known | {"d": "/macros/d"}), [("new", "d", "")])

    def test_an_updated_package(self):
        self.assertEqual(self.ctan(self.known, {"a": "2026-12-26", "b": "2026-12-25"}), [("updated", "a", "")])

    def test_a_renamed_package_keeps_its_path(self):
        self.assertEqual(self.ctan({"a": "/macros/a", "b2": "/macros/b", "c": "/macros/c"}), [("renamed", "b2", "b")])

    def test_a_withdrawn_package(self):
        with mock.patch.object(news, "LEAST", 0.5):
            self.assertEqual(self.ctan({"a": "/macros/a", "b": "/macros/b"}), [("withdrawn", "c", "")])

    def test_a_list_that_lost_many_packages_is_damaged(self):
        with self.assertRaises(news.Damaged):
            self.ctan({"a": "/macros/a"})
        with self.assertRaises(news.Damaged):
            news.texlive_events({"a": 1, "b": 1}, {"a": 2}, "2026-12-27")

    def test_a_list_without_the_catalogue_still_tells_the_revisions(self):
        """TeX Live's archive serves such a list at times: no licence, but every name and revision."""
        state = {"modified": {}, "texlive": {"a": 1, "b": 1}}
        listed = entry("a", rev=2) + "\n\n" + entry("b")
        served = "\n".join(line for line in listed.split("\n") if not line.startswith("catalogue-")).encode()
        self.assertNotIn(b"catalogue-license", served)
        with mock.patch.object(news, "changed_since", return_value=(served, "today")):
            found = news.check_texlive(SATEX, state, "2026-12-29")
        self.assertEqual([(e.what, e.name) for e in found], [("updated", "a")])

    def test_a_revision_of_tex_live(self):
        with mock.patch.object(news, "LEAST", 0):
            events = news.texlive_events({"a": 1, "b": 1, "c": 1}, {"a": 1, "b": 2, "d": 1}, "2026-12-27")
        self.assertEqual([(e.what, e.name) for e in events], [("updated", "b"), ("new", "d"), ("withdrawn", "c")])

    def test_a_change_belongs_to_the_package_above_it(self):
        listing = """2026/12/27 | 1 | macros/a/a.sty
2026/12/26 | 1 | macros/a/doc/a.tex
2026/12/24 | 1 | macros/a.zip
2026/12/23 | 1 | macros/ab/x.sty"""
        self.assertEqual(news.last_changes(listing, self.known, "2026-12-27"), {"a": "2026-12-26"})

    def check(self, last, ctan, texlive, today="2026-12-27"):
        """The state after a check where each source gives its events or raises."""
        with (
            mock.patch.object(news, "check_ctan", side_effect=[ctan]),
            mock.patch.object(news, "check_texlive", side_effect=[texlive]),
            contextlib.redirect_stderr(io.StringIO()),
        ):
            return news.checked(SATEX, last, today, {})

    def test_the_first_check_only_learns(self):
        event = news.Event("2026-12-27", "ctan", "new", "a")
        nothing = {"ctan": [], "texlive": []}
        self.assertEqual(self.check(None, [event], [])["asked"], nothing)
        late = self.check(None, [], OSError("away"))
        new = news.Event("2026-12-28", "texlive", "new", "t")
        self.assertEqual(self.check(late, [], [new])["asked"], nothing)  # TeX Live answers for the first time

    def test_a_damaged_list_changes_nothing(self):
        last = self.check(None, [], [])
        state = self.check(last, news.Damaged("short"), OSError("away"))
        self.assertEqual(state, last)

    def test_a_package_without_a_record_is_new_again(self):
        """CTAN lists `b` and has no record of it: the check goes on, and the next one finds it new."""
        state = news.FIRST | {"ctan": {"a": "/macros/a"}, "through": "2026-12-26", "modified": {}}
        packages = {"a": {"ctan": {"path": "/macros/a"}}}
        answers = [(b'[{"key": "a"}, {"key": "b"}]', ""), (b"2026/12/26 | 1 | macros/a.zip", "Sun")]
        with (
            mock.patch.object(news, "changed_since", side_effect=answers),
            mock.patch.object(remote, "record_of", side_effect=OSError("404")),
            contextlib.redirect_stderr(io.StringIO()),
        ):
            self.assertEqual(news.check_ctan(state, packages, "2026-12-27"), [])
        self.assertEqual(state["ctan"], {"a": "/macros/a"})

    def packed_news(self, state, revision, done):
        """What the pack says of `state` when TeX Live's `t` was run in `revision` and CTAN's `a` ended with `done`."""
        with tempfile.TemporaryDirectory() as tmp:
            Path(tmp, "ctan/a").mkdir(parents=True)
            machine.keep(Path(tmp, "news.json.gz"), {"jobs": [], "parts": {}} | state)
            machine.keep(Path(tmp, "ctan/a/done.json.gz"), done)
            return pack.news_of(pack.Kept(Path(tmp)), pack.Seen(), {2026: {"t": {"rev": revision}}}, {"a"})

    def test_a_package_that_failed_is_asked_again_for_a_week(self):
        events = [news.Event("2026-12-26", "ctan", "updated", "a"), news.Event("2026-12-26", "texlive", "updated", "t")]
        known = self.check(None, [], []) | {"ctan": {"a": "/a"}, "texlive": {"t": 7}}
        state = self.check(known, events, []) | {"texlive": {"t": 8}}
        failed = self.packed_news(state, 7, {"failed": "no archive"})
        self.assertEqual(
            failed["failed"],
            {"ctan": {"a": "no archive"}, "texlive": {"t": "the release that was run has an older revision"}},
        )
        self.assertEqual(self.check(failed, [], [])["asked"], {"ctan": ["a"], "texlive": ["t"]})
        later = self.check(failed, [], [], "2027-01-20")
        self.assertEqual(later["asked"], {"ctan": [], "texlive": []})
        self.assertEqual(self.packed_news(later, 7, {"failed": "no archive"})["failed"], failed["failed"])
        self.assertEqual(self.packed_news(later, 8, {})["failed"], {"ctan": {}, "texlive": {}})


class Jobs(unittest.TestCase):
    """What a run of the workflow does, and what the next one goes on with."""

    NONE = {"texlive": [], "ctan": []}

    def test_a_satex_named_without_a_folder_is_the_one_here(self):
        with tempfile.TemporaryDirectory() as tmp, contextlib.chdir(tmp):
            Path("satex").write_text("#!/bin/sh\necho '{}'\n")
            Path("satex").chmod(0o755)
            self.assertEqual(begin.satex_of(Path("satex")), Path(tmp, "satex").resolve())

    def test_a_satex_older_than_its_sources_is_not_taken(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for at, when in (("target/release/satex", 10), ("target/fast/satex", 20), ("src/a.rs", 15)):
                (root / at).parent.mkdir(parents=True, exist_ok=True)
                (root / at).write_text("")
                os.utime(root / at, (when, when))
            self.assertEqual(begin.built(root), root / "target/fast/satex", "the newest, whatever its profile")
            os.utime(root / "src/a.rs", (30, 30))
            self.assertIsNone(begin.built(root))
            with mock.patch.object(begin, "built", return_value=None), self.assertRaises(SystemExit):
                begin.satex_of(None)

    def night(self, state, day, satex="1", ended=lambda job: (0, 0)):
        """`(what ran, the state after it)`. `ended` gives for a job what it left, None where it died."""
        with tempfile.TemporaryDirectory() as tmp:
            out, state = Path(tmp), {"asked": self.NONE} | state | {"checked": f"2026-12-{day}", "satex": satex}
            state["jobs"] = jobs.jobs_of([2025, 2026], state, False)
            machine.keep(out / "news.json.gz", state)
            for job in state["jobs"]:
                if (left := ended(job)) is not None:
                    jobs.keep_left(out, job.year, job.shard, *left)
            ran = [jobs.part_of(job) for job in state["jobs"]]
            return sorted(set(ran)), state | {"parts": jobs.parts_after(out, state)}

    def test_from_nothing_a_night_goes_on_with_every_part_until_all_is_done(self):
        ran, state = self.night({"parts": {}}, 1)
        self.assertEqual(ran, ["2025", "2026", "ctan", "extra"])
        self.assertEqual(self.night(state, 2)[0], [])

    def test_a_part_without_time_for_all_goes_on_the_next_night(self):
        ran, state = self.night({"parts": {}}, 1, ended=lambda job: (5 * (job.year == 2025), 0))
        of_2025 = sum(job.year == 2025 for job in state["jobs"])
        self.assertEqual(state["parts"]["2025"]["missing"], 5 * of_2025)
        self.assertEqual(self.night(state, 2)[0], ["2025"])

    def test_a_job_that_dies_loses_its_own_part_only(self):
        dies = lambda job: None if job.year == 2025 else (0, 0)
        ran, first = self.night({"parts": {}}, 1, ended=dies)
        self.assertEqual((first["parts"]["2025"]["missing"], first["parts"]["2026"]["missing"]), (None, 0))
        ran, second = self.night(first, 2, ended=dies)
        self.assertEqual((ran, second["parts"]["2025"]["died"]), (["2025"], 2))

    def test_another_satex_makes_all_due_again(self):
        _, state = self.night({"parts": {}}, 1)
        ran, state = self.night(state, 2, "2", lambda job: (0, 7))
        self.assertEqual(ran, ["2025", "2026", "ctan", "extra"])
        of_ctan = sum(jobs.part_of(job) == "ctan" for job in state["jobs"])
        self.assertEqual(state["parts"]["ctan"]["stale"], 7 * of_ctan)

    def test_jobs_go_where_the_most_runs_wait(self):
        never = {"load": schema.NOT_RUN}
        waiting = {
            "2026": {f"{letter}{i}": never for letter in "abcxyz" for i in range(50)},
            "2025": {"a": never, "1b": never},
        }
        found = jobs.jobs_of([2025, 2026], {"parts": {}, "asked": self.NONE, "satex": "1"}, False, waiting)
        of = {2025: [], 2026: []}
        for job in found:
            if jobs.part_of(job) not in jobs.ELSEWHERE:
                of[job.year].append(job.shard)
        self.assertEqual((of[2025], of[2026]), (["a-z"], ["a-a", "b-b", "c-c", "d-d", "e-e", "f-x", "y-y", "z-z"]))

    def test_what_only_ctan_has_is_dealt_by_letters_too(self):
        packages, state = {"a1": {}, "b": {}, "m": {}, "x": {}, "t": {}}, {"parts": {}, "texlive": {"t": 1}}
        waiting = news.waiting_at_ctan(state, packages, {"x": {}})
        self.assertEqual([*waiting], ["a1", "b", "m"])
        never = {f"{letter}{i}": ("load", "lint") for letter in "abcdefghijklmnopqrstuvwxyz" for i in range(50)}
        state = {"parts": {}, "asked": self.NONE, "satex": "1"}
        found = jobs.jobs_of([2025, 2026], state, False, {"ctan": never})
        of_ctan = [job.shard.removeprefix("ctan-") for job in found if jobs.part_of(job) == "ctan"]
        self.assertGreater(len(of_ctan), 2)
        self.assertEqual("".join(map(jobs.letters, of_ctan)), "abcdefghijklmnopqrstuvwxyz")
        self.assertEqual(len(found), jobs.NIGHT.at_once)
        done = {"parts": {"ctan": {"missing": 0}}, "texlive": {}}
        self.assertEqual(news.waiting_at_ctan(done, packages, {}), {}, "what is left are names TeX Live has otherwise")

    def test_every_name_is_in_one_range_of_letters(self):
        for waiting in ({}, {"a": 9}, {"z": 9}, {"m": 1, "p": 300, "t": 2}, dict.fromkeys("abcdefghijklmnopqrstuvwxyz", 3)):
            for most in (1, 2, 4, 12, 26):
                ranges = jobs.by_letters(waiting, most)
                self.assertLessEqual(len(ranges), most)
                self.assertEqual("".join(map(jobs.letters, ranges)), "abcdefghijklmnopqrstuvwxyz")
        self.assertEqual([jobs.letter_of(name) for name in ("Beamer", "12many", "élan")], ["b", "a", "a"])
        for wrong in ("2/3", "c-a", "a", "a-é"):
            self.assertRaises(ValueError, jobs.letters, wrong)

    def test_what_is_asked_for_has_a_job_beside_the_others(self):
        parts = {"2026": {"missing": 0, "stale": 0, "died": 0, "ran": "2026-12-01", "satex": "1"}}
        asked = {"texlive": ["a"], "ctan": ["b"]}
        _, state = self.night({"parts": parts, "asked": asked}, 2, ended=lambda job: (int(job.asked), 0))
        self.assertEqual([job.asked for job in state["jobs"] if jobs.part_of(job) in jobs.ELSEWHERE or job.asked][-1:], [True])
        self.assertEqual(state["parts"]["2026"], parts["2026"] | {"missing": 1})

    def test_a_run_by_hand_is_every_part_with_more_time(self):
        state = {"parts": {}, "asked": self.NONE, "satex": "1"}
        found = jobs.jobs_of([2025, 2026], state, True)
        self.assertEqual({job.shard for job in found}, {"a-z", "ctan-a-z", "extra"}, "without a pack nothing says where to cut")
        self.assertGreater(jobs.BY_HAND.at_once, jobs.NIGHT.at_once)
        short = jobs.jobs_of([2025, 2026], state, True, minutes=40)
        self.assertEqual({job.minutes for job in short}, {40})
        self.assertEqual({job.minutes for job in found}, {jobs.BY_HAND.minutes})

    def test_the_summary_says_of_how_many_and_what_is_left(self):
        never = {"load": schema.NOT_RUN}
        got = {
            "meta": {"releases": {"2025": {}, "2026": {}}},
            "open": {"2025": {"a": never, "b": never}, "2026": {"b": never | {"lint": schema.NOT_RUN}}},
            "timing": {"costs": {"2026": {"a": 1.0}}},
            "catalogue": {"packages": {"a": {}, "x": {}}},
            "ctan": {},
            "git": [],
            "news": {"parts": {"2026": {"missing": 2}, "extra": {"missing": 0}}},
        }
        self.assertEqual(
            [*pack.progress(got)],
            [
                "TeX Live 2025: 0 of 2 packages run, 2 wait for their first run",
                "TeX Live 2026: 1 of 2 packages run, 1 wait for their first run, 1 wait for their lint",
                "CTAN: 0 packages run that TeX Live does not have, 2 known in all",
                "Elsewhere: 0 packages run",
                "Not done yet, the next run goes on with: 2025, 2026, ctan",
            ],
        )

    def test_more_packages_without_a_run_than_the_jobs_said_are_a_fault(self):
        never = {"load": schema.NOT_RUN}
        got = {"open": {"2025": {"a": never, "b": never}, "2026": {"c": {"load": "stopped after 90 s"}}}}
        lacking = lambda missing, ran="2026-12-27": [
            fault.partition(":")[0]
            for fault in pack.lacking(
                got | {"news": {"checked": "2026-12-27", "parts": {"2025": {"missing": missing, "ran": ran}}}}
            )
        ]
        self.assertEqual([lacking(2), lacking(1), lacking(None)], [[], ["2025"], []])
        self.assertEqual(lacking(1, "2026-12-03"), [], "it did not run now")
        self.assertEqual([*pack.lacking({"news": None})], [])

    def test_a_page_stays_until_each_of_its_releases_is_run_anew(self):
        of = lambda pages, runs: {
            "pages": pages,
            "ctan": {},
            "open": runs,
            "catalogue": {"packages": {"c": {}}},
            "timing": {"ms": {"pages": {}, "ctan": {}}, "days": {"pages": {n: [1, 2] for n in pages}, "ctan": {}}},
            "git": [],
            "kernel": [],
            "manuals": {},
            "dates": {},
            "meta": {"satex": [], "releases": {"2025": {}, "2026": {}}},
        }
        old, new = {"works": {"2025": "ok", "2026": "ok"}}, {"works": {"2026": "ok"}}
        last = of({"a": old, "b": old, "gone": old}, {}) | {"ctan": {"c": {}, "d": {}}}
        last["dates"] = {"2025": "3.14/USenglish", "2026": "2025-11-01"}  # an older pack's, of plain TeX
        runs = {"2025": {"a": {"load": schema.NOT_RUN}, "b": {"load": "stopped after 90 s"}}}
        got = pack.not_lost(of({"a": new, "b": new}, runs), last)
        self.assertEqual((got["pages"], [*got["ctan"]]), ({"a": old, "b": new}, ["c"]))
        self.assertEqual(got["dates"], {"2026": "2025-11-01"})

        # 2025 has no list this time: its pages stay
        now = of({"a": new}, {})
        now["meta"]["releases"] = {"2026": {}}
        got = pack.not_lost(now, last)
        self.assertEqual((got["pages"]["a"], sorted(got["meta"]["releases"])), (old, ["2025", "2026"]))

    def test_effects_left_out_of_a_row_say_that_they_are_exact(self):
        page = lambda *rows: {"models": {"a.sty": {"models": [list(rows)]}}}
        path = ("models", "a.sty", "models", "a/x", "effects")
        self.assertTrue(gone.exact(path, page({"feature": "a/x"})))
        self.assertFalse(gone.exact(path, page({"feature": "a/y"})), "the feature is gone with it")
        self.assertFalse(gone.exact((*path[:4], "governs"), page({"feature": "a/x"})))

    def test_an_empty_model_has_no_name(self):
        empty = {"models": {"a.cls": {"models": [[], [{"feature": "a/x"}]]}}}
        full = {"models": {"a.cls": {"models": [[{"feature": "a/x"}]]}}}
        self.assertEqual(gone.lost(empty, full), [])
        self.assertTrue(gone.lost(empty, {"models": {"a.cls": {"models": [[]]}}}), "the feature of the other one")

    def test_a_cut_off_model_is_the_last_one_of_the_same_files(self):
        model = lambda found: {"x.sty": {"models": [[{"feature": "x/a"}]], "in": {"2025": 0}, "open": {}} | found}
        was = {"revs": {"2025": 1, "2026": 2}, "models": model({"in": {"2025": 0, "2026": 0}})}
        cut = {"models": [], "in": {}, "open": {"2025": "stopped after 90 s", "2026": "stopped after 90 s"}}
        page = {"revs": {"2025": 1, "2026": 3}, "models": model(cut | {"cut": {"2025": "v1"}})}
        pack.kept_models(page, was, "old")
        of = page["models"]["x.sty"]
        self.assertEqual((of["in"], of["kept"], [*of["open"]]), ({"2025": 0}, {"2025": {"satex": "old", "cut": "v1"}},
                                                                ["2026"]))
        broken = {"revs": {"2025": 1}, "models": model({"in": {}, "open": {"2025": "exit code 1: satex: broke"}})}
        pack.kept_models(broken, was, "old")
        self.assertNotIn("kept", broken["models"]["x.sty"], "a run that ended says of its package what it says")

    def test_a_kept_model_ends_with_the_next_satex_that_is_cut_off_too(self):
        row = [{"feature": "x/a"}]
        kept = {"models": [row], "in": {"2025": 0}, "open": {}, "kept": {"2025": {"satex": "old", "cut": "v1"}}}
        was = {"revs": {"2025": 1}, "models": {"x.sty": kept}}
        for satex, held in ("v1", True), ("v2", False):
            of = {"models": [], "in": {}, "open": {"2025": "stopped after 90 s"}, "cut": {"2025": satex}}
            pack.kept_models({"revs": {"2025": 1}, "models": {"x.sty": of}}, was, "newer")
            self.assertEqual("2025" in of["in"], held, satex)
        self.assertEqual(gone.lost({"kept": kept["kept"]}, {}), [], "the mark itself may go")

    def test_keys_stay_only_while_their_writer_waits(self):
        keys = lambda *names: {"keys": [{"n": n} for n in names]}
        of = lambda **pages: {"pages": pages, "ctan": {}}
        last = of(user=keys("user/own", "/pgf/starpoints", "/tikz/visible on"))
        written = {"lib/w.tex": {"/tikz/visible on"}}
        for loads, held in (
            ({"lib/w.tex": False, "u.sty": True}, True),
            ({"lib/w.tex": True, "u.sty": False}, False),
            ({}, False),
        ):
            got = of(user=keys("user/own"), writer=keys("/pgf/star points"))
            pack.kept_keys(got, last, pack.waiting_keys(loads, written), "old")
            added = [{"kept": "old", "n": "/tikz/visible on"}] if held else []
            self.assertEqual(got["pages"]["user"]["keys"], [{"n": "user/own"}, *added], loads)
        self.assertEqual(pack.waiting_keys({"lib/w.tex": False}, {}), [], "no writer is known")

    def test_a_record_with_the_script_s_own_error_counts_as_not_run(self):
        with tempfile.TemporaryDirectory() as tmp:
            c = collection.Collection(Path(tmp), mock.Mock(), {}, 9, collection.Part.ALL)
            c.digest = lambda *_: "k"
            task = collection.Task(2026, "a", "tex/latex/a/a.sty", "inside", frozenset(), modeled=False)
            for why, again in (f"no answer to explain: {collection.UNNAMED}, such as", True), ("Undefined", False):
                old = {"key": "k", "recipe": inside.RECIPE, "places": {"x": why}, "skipped": []}
                self.assertEqual(c.missing(task, old, 9), again, why)

    def test_what_is_derived_from_the_commands_is_no_fact(self):
        self.assertTrue(gone.derived(("files", "b.sty")) and gone.derived(("cmds", "\\x", "h")))
        self.assertFalse(gone.derived(("cmds", "\\x")) or gone.derived(("cmds", "\\x", "args")))
        was = {"files": ["a.sty", "b.sty"], "cmds": [{"n": "\\x", "f": 1, "args": "o"}]}
        now = {"files": ["a.sty"], "cmds": [{"n": "\\x", "f": 0}]}
        self.assertTrue(gone.redefined(("cmds", "\\x", "args"), was, now))
        self.assertFalse(gone.redefined(("cmds", "\\x", "args"), was, was), "the same definition lost it")

    def test_a_year_without_a_list_leaves_the_others(self):
        whole = b"name a\n" + b"catalogue-license lppl\n" * 1001

        def answer(url, timeout):
            if "2019" in url:
                raise OSError("away")
            return io.BytesIO(gzip.compress(whole) if "releases/download" in url else lzma.compress(whole))

        with tempfile.TemporaryDirectory() as tmp, contextlib.redirect_stderr(io.StringIO()):
            to, kept = Path(tmp, "lists"), Path(tmp, "kept")
            kept.mkdir()
            with mock.patch.object(web.urllib.request, "urlopen", answer), mock.patch.object(web.time, "sleep"):
                self.assertEqual(tlpdb.fetch_lists(to, "https://r", kept, [2019, 2020]), [2019])
                (kept / "tlpdb-2019.xz").write_bytes(lzma.compress(whole))
                self.assertEqual(tlpdb.fetch_lists(to, "https://r", kept, [2019, 2020]), [])
            self.assertEqual(sorted(tlpdb.releases_in(to)), [2019, 2020])

    def test_a_list_without_the_catalogue_takes_it_from_the_last_whole_one(self):
        entry = lambda n, rev, more=b"": b"name %s\nrevision %d%s\n" % (n, rev, more)
        said = b"\nshortdesc S\ncatalogue-license lppl\ncatalogue-version %d"
        filler = [entry(b"f%d" % i, 1, said % 1) for i in range(1001)]
        last = b"\n".join([entry(b"a", 1, said % 1), entry(b"b", 1, said % 1), entry(b"gone", 1, said % 1), *filler])
        others = [entry(b"f%d" % i, 1) for i in range(1001)]
        bare = b"\n".join([entry(b"a", 1), entry(b"b", 2), entry(b"new", 1), *others])
        with tempfile.TemporaryDirectory() as tmp, contextlib.redirect_stderr(io.StringIO()):
            to, kept = Path(tmp, "lists"), Path(tmp, "kept")
            kept.mkdir()
            (kept / "tlpdb-2026.xz").write_bytes(lzma.compress(last))
            live = lambda url, **_: io.BytesIO((gzip if "releases/download" in url else lzma).compress(bare))
            with mock.patch.object(tlpdb, "newest_release", lambda _known: 2026):
                with mock.patch.object(web.urllib.request, "urlopen", live):
                    self.assertEqual(tlpdb.fetch_lists(to, "https://r", kept, [2026]), [])
            got = gzip.decompress((to / "2026.gz").read_bytes()).split(b"\n\n")
        self.assertEqual(got[0], entry(b"a", 1, said % 1).strip())
        self.assertEqual(got[1], b"name b\nrevision 2\nshortdesc S\ncatalogue-license lppl", "its version is another")
        self.assertEqual(got[2], b"name new\nrevision 1")
        self.assertEqual(len(got), 1004)

    def test_a_list_without_the_catalogue_and_without_a_last_one_is_no_list(self):
        self.assertEqual(tlpdb.with_catalogue(b"name a\nrevision 1\n", b""), b"name a\nrevision 1\n")

    def test_an_error_that_may_come_of_an_approximation_is_none_the_engine_says(self):
        row = {"kind": "message", "detail": "errmessage", "file": "a.sty", "line": 1}
        error = lambda key, **more: row | {"key": key} | more
        said = lambda *rows: one_run.answer({"occurrences": rows, "diagnostics": []})
        maybe, sure = error("LaTeX Error: A.\nmore", possible=True), error("B")
        self.assertEqual(said(maybe), {"answer": "open", "error": "may raise: LaTeX Error: A."})
        self.assertEqual(said(maybe, sure), {"answer": "error", "error": "B", "at": ["a.sty", 1]})

    def test_a_request_that_fails_for_a_moment_is_asked_again(self):
        no = lambda code: urllib.error.HTTPError("u", code, "", {}, None)
        cut, page = http.client.IncompleteRead(b""), io.BytesIO(b"page")
        for answers, tries in (
            ([OSError("certificate"), cut, page], 3),
            ([no(404), page], 1),
            ([cut, cut, cut, page], 3),
        ):
            ask = mock.Mock(side_effect=answers)
            with (
                mock.patch.object(web.urllib.request, "urlopen", ask),
                mock.patch.object(web.time, "sleep"),
                contextlib.redirect_stderr(io.StringIO()),
            ):
                if answers[tries - 1] is page:
                    self.assertEqual(web.read("https://a")[0], b"page")
                else:
                    self.assertRaises(OSError, web.read, "https://a")
            self.assertEqual(ask.call_count, tries)

    def test_the_list_says_its_release_not_the_calendar(self):
        """In January the mirrors still serve last year's release, and its packages still change."""
        for release, text in ((2026, b"name 00texlive.config\ndepend release/2026\n"), (2027, b"name a\n")):
            live = mock.Mock(side_effect=lambda *_, **__: io.BytesIO(lzma.compress(text)))
            with mock.patch.object(tlpdb, "datetime") as today, mock.patch.object(web.urllib.request, "urlopen", live):
                today.date.today.return_value = datetime.date(2027, 1, 1)
                self.assertEqual(tlpdb.newest_release([]), release)
                self.assertEqual(tlpdb.newest_release([2025, 2026]), 2026)
        self.assertEqual([url for url, _ in tlpdb.list_sources("https://r", 2026, False)][1], tlpdb.LIVE)

    def test_records_asked_before_the_time_runs_out_are_kept(self):
        state = news.FIRST | {"through": "2026-12-26", "modified": {}}
        packages = {}
        listing = [(b'[{"key": "a"}, {"key": "b"}]', ""), (b"", "Sun")]
        with (
            mock.patch.object(news, "changed_since", side_effect=listing),
            mock.patch.object(remote, "record_of", return_value={"ctan": {"path": "/a"}}),
            mock.patch.object(remote.time, "monotonic", side_effect=[0, 2]),
        ):
            self.assertRaises(TimeoutError, news.check_ctan, state, packages, "2026-12-27", 1)
        self.assertEqual(([*packages], state["ctan"]), (["a"], {}), "no check yet: none of them is new next time")

    def test_the_version_of_another_format_is_no_release_date(self):
        seen = pack.Seen()
        for kernel in ("2025-11-01", "3.1415926535/USenglish"):
            seen.add("a", 2026, {"kernel": kernel})
        self.assertEqual(seen.kernels, {"2026": "2025-11-01"})

    def latest(self, tmp, name, runs):
        """What `latest` puts into a folder that had an old file, by the runs `(id, branch, repository, expired)`."""
        to, archive = Path(tmp, "to"), io.BytesIO()
        Path(tmp, "own").mkdir(exist_ok=True)
        Path(tmp, "own/kept").touch()
        with zipfile.ZipFile(archive, "w") as z:
            z.writestr("records.tar.zst", "7")
        artifacts = [
            {
                "id": number,
                "expired": expired,
                "created_at": "",
                "workflow_run": {"head_branch": branch, "head_repository_id": repository, "repository_id": 1},
            }
            for number, branch, repository, expired in runs
        ]
        answers = {
            f"actions/artifacts?name={name}&per_page=30": json.dumps({"artifacts": artifacts}).encode(),
            "actions/artifacts/7/zip": archive.getvalue(),
        }
        argv = ["latest", "--repo", "o/r", "--name", name, "--or", str(Path(tmp, "own")), "--to", str(to)]
        with (
            mock.patch.object(remote, "asked", lambda _, path: io.BytesIO(answers[path])),
            mock.patch("builtins.print"),
        ):
            texdb.main(argv)
        return [at.name for at in to.iterdir()]

    def test_the_last_artifact_is_one_of_our_main(self):
        with tempfile.TemporaryDirectory() as tmp:
            fork, branch, gone = (1, "main", 2, False), (2, "other", 1, False), (3, "main", 1, True)
            self.assertEqual(self.latest(tmp, "texdb-records", [fork, branch, gone]), ["kept"])
            ours = (7, "main", 1, False)
            self.assertEqual(self.latest(tmp, "texdb-records", [fork, branch, gone, ours]), ["records.tar.zst"])
            self.assertEqual(self.latest(tmp, "texdb-pack", [ours]), ["kept"], "what is no pack is not taken")

    def test_records_that_do_not_come_stop_the_run(self):
        """A run without them would replace all that was found by what it makes itself."""
        asked, slept = [], []

        def fails(_, path):
            asked.append(path)
            raise OSError("no network")

        with (
            tempfile.TemporaryDirectory() as tmp,
            mock.patch.object(remote, "asked", fails),
            mock.patch.object(web.time, "sleep", slept.append),
            mock.patch("sys.stderr"),
        ):
            Path(tmp, "own").mkdir()
            for more in ([], ["--or", str(Path(tmp, "own"))]):
                with self.assertRaises(OSError):
                    texdb.main(["latest", "--repo", "o/r", "--name", "texdb-records", "--to", str(Path(tmp, "to")), *more])
        self.assertEqual((len(asked), slept), (8, [5, 30, 120] * 2))

    def test_an_archive_that_broke_off_is_read_from_its_start(self):
        class Broken(io.BytesIO):
            def read(self, *_):
                if self.tell():
                    raise OSError("broke off")
                return super().read(2)

        answers = [Broken(b"wrong"), io.BytesIO(b"right")]
        archive = io.BytesIO()
        with (
            mock.patch.object(remote, "asked", lambda *_: answers.pop(0)),
            mock.patch.object(web.time, "sleep"),
            mock.patch("sys.stderr"),
        ):
            web.patiently(lambda: remote.artifact_into("o/r", 7, archive))
        self.assertEqual(archive.getvalue(), b"right")

    def test_an_archive_of_a_repository_is_fetched_once(self):
        packed, asked = io.BytesIO(), []
        with tarfile.open(fileobj=packed, mode="w:gz") as t:
            of = tarfile.TarInfo("own-1/own.sty")
            of.size = 2
            t.addfile(of, io.BytesIO(b"%%"))
        with (
            tempfile.TemporaryDirectory() as tmp,
            mock.patch.object(remote, "fetch", lambda url, _: asked.append(url) or packed.getvalue()),
        ):
            for _ in range(2):
                root, size = outside.unpacked_from_git("https://example.org/a/own", "c" * 40, Path(tmp, "own"))
                self.assertEqual(((root / "own.sty").read_bytes(), size), (b"%%", len(packed.getvalue())))
        self.assertEqual(len(asked), 1)

    def test_the_archive_of_one_package_ends_no_shard(self):
        def fetched(url, _):
            raise {"big": remote.TooLarge("larger"), "odd": ValueError("odd"), "gone": OSError("gone")}[Path(url).stem]

        with tempfile.TemporaryDirectory() as tmp, mock.patch.object(outside, "fetch", fetched), mock.patch("sys.stderr"):
            runner = mock.Mock(out=Path(tmp), cache=Path(tmp))
            for key in ("big", "odd", "gone"):
                outside.from_ctan(runner, None, key, f"/fonts/{key}", {"satex": 1}, 1)
            of = {key: outside.read_kept(Path(tmp, key, "done.json.gz")) for key in ("big", "odd", "gone")}
        self.assertEqual(of["big"], {"satex": 1, "note": "larger"})
        self.assertEqual((of["odd"], of["gone"]), ({"failed": "odd"}, {"failed": "gone"}))

    def test_no_script_defines_a_name_twice(self):
        for path in Path(__file__).parent.rglob("*.py"):
            tree = ast.parse(path.read_text())
            for scope in [tree, *(n for n in ast.walk(tree) if isinstance(n, ast.ClassDef))]:
                own = [n for n in scope.body if isinstance(n, (ast.FunctionDef, ast.ClassDef)) and not n.decorator_list]
                twice = [n for n, k in collections.Counter(n.name for n in own).items() if k > 1]
                self.assertEqual(twice, [], f"{path.name}: the later one takes the place of the first")

    def test_an_archive_of_ctan_is_fetched_once_a_version(self):
        asked = []
        entry = {"ctan": {"path": "/macros/a b"}, "version": {"number": "1", "date": "2026-01-01"}}
        with (
            tempfile.TemporaryDirectory() as tmp,
            mock.patch.object(outside, "fetch", lambda url, _: asked.append(url) or b"zip"),
        ):
            for version in ("1", "1", "2"):
                at = outside.kept_for(Path(tmp), "a", entry | {"version": {"number": version}})
                self.assertEqual(outside.archive_of("/macros/a b", False, at), b"zip")
            self.assertEqual(asked, ["https://mirrors.ctan.org/macros/a%20b.zip"] * 2)
            self.assertEqual(len([*Path(tmp).iterdir()]), 2, "nothing half written stays")
            for version in ({}, None, {"number": "", "date": ""}):
                self.assertIsNone(outside.kept_for(Path(tmp), "a", entry | {"version": version}))

    def test_a_job_becomes_the_command_with_its_options(self):
        """As texdb-ci.sh starts it: the options of the machine stand behind those of the job."""
        made = []
        with mock.patch.object(texdb, "collect", made.append), mock.patch.object(texdb, "ctan", made.append):
            for shard, asked in (("d-f", False), ("ctan-x-z", True)):
                job = json.dumps({"year": 2025, "shard": shard, "asked": asked, "minutes": 3})
                texdb.main(["job", job, "--newest", "2026", "--satex", "s", "--tree", "2025=t"])
        found, ctan = made
        self.assertEqual((found.command, found.shard, found.newest, found.seconds), ("collect", "def", 2026, 180))
        self.assertEqual((ctan.command, ctan.shard, ctan.asked), ("ctan", "xyz", True))
        for args in made:
            self.assertEqual((str(args.satex), args.tree, args.jobs, args.always), ("s", ["2025=t"], 4, 4))

    def test_what_a_release_says_is_asked_again_for_another_state_of_it(self):
        with tempfile.TemporaryDirectory() as tmp:
            asked, at = [], Path(tmp, "x.json.gz")
            value = lambda version, state: running.Runner.kept(
                mock.Mock(version=version), at, mock.Mock(state=state), lambda: asked.append(1) or {"n": len(asked)}
            )["n"]
            self.assertEqual([value("1", "a"), value("1", "a"), value("2", "a"), value("2", "b")], [1, 1, 2, 3])


class Joined(unittest.TestCase):
    def test_the_list_of_the_tree_that_was_run_is_the_one_of_the_pack(self):
        """A fetched or kept list may be older: the records of the files it does not name would be left out."""
        with tempfile.TemporaryDirectory() as at:
            at = Path(at)
            for folder in ("scripts", "bin", "parts/manuals", "part/lists"):
                (at / folder).mkdir(parents=True)
            shutil.copy(Path(__file__).with_name("texdb-ci.sh"), at / "scripts")
            (at / "bin/python3").write_text(
                '#!/bin/sh\ncase "$*" in *" lists "*) mkdir -p out/lists; echo older > out/lists/2026.gz ;; esac\n'
            )
            (at / "bin/python3").chmod(0o755)
            (at / "part/lists/2026.gz").write_text("run")
            part = str(at / "parts/manuals/part.tar.zst")
            subprocess.run(["tar", "--zstd", "-cf", part, "-C", at / "part", "lists/2026.gz"], check=True)
            env = os.environ | {"PATH": f"{at / 'bin'}:{os.environ['PATH']}", "GH_REPO": "a/b"}
            subprocess.run(["bash", "scripts/texdb-ci.sh", "join"], cwd=at, env=env, check=True)
            self.assertEqual((at / "out/lists/2026.gz").read_text(), "run")


class Shards(unittest.TestCase):
    """However the packages are dealt and in whatever order the parts come, one pack comes of it."""

    def records(self, out, year, names, day=20000):
        for i, n in enumerate(sorted(names)):
            at = collection.kept_at(out, year, n, f"tex/latex/{n}/{n}.sty", "load")
            machine.keep(
                at,
                load({f"\\{n}": f"\\{n}"}, clock=f"{year}-01-01", program="1 (x)", depth=schema.Depth.LOADED)
                | {"files": [f"tex/latex/{n}/{n}.sty"], "s": 1.0, "day": day},
            )

    def test_a_pack_is_the_same_however_it_was_dealt(self):
        names = ["alpha", "beta", "gamma", "delta", "eps", "zeta", "eta", "theta"]
        own = {n: {"run": [f"texmf-dist/tex/latex/{n}/{n}.sty"], "docs": []} for n in names}
        packs = set()
        for shards, backwards in ((["a-z"], False), (["a-b", "c-d", "e-z"], False), (["a-b", "c-d", "e-z"], True)):
            with tempfile.TemporaryDirectory() as tmp:
                tmp, parts, seen = Path(tmp), [], []
                for year in (2019, 2020):
                    for k, shard in enumerate(shards):
                        mine = collection.beginning_with(own, jobs.letters(shard))
                        seen += [(year, n) for n in mine]
                        parts.append(tmp / f"{year}-{k}")
                        self.records(parts[-1], year, mine)
                        (parts[-1] / "lists").mkdir(exist_ok=True, parents=True)
                        (parts[-1] / "lists" / f"{year}.gz").write_bytes(
                            gzip.compress("\n\n".join(entry(n) for n in names).encode(), 9, mtime=0)
                        )
                        (parts[-1] / f"kernel-{year}.json").write_text("[]")
                self.assertEqual(sorted(seen), sorted((y, n) for y in (2019, 2020) for n in names))  # each once
                for part in parts[::-1] if backwards else parts:
                    shutil.copytree(part, tmp / "all", dirs_exist_ok=True)
                got = pack.gathered(
                    tmp / "all", tlpdb.releases_of(SATEX, tmp / "all/lists")
                )
                pack.pack(got, tmp / "pack")
                self.assertEqual(sorted(got["pages"]), sorted(names))
                packs.add(tuple((p.name, p.read_bytes()) for p in sorted((tmp / "pack").iterdir())))
        self.assertEqual(len(packs), 1)

    def test_a_kept_record_of_a_file_that_starts_no_run_is_not_read(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp = Path(tmp)
            self.records(tmp, 2020, ["alpha"])
            old = "tex/latex/alpha/b1alpha.fd"
            machine.keep(
                collection.kept_at(tmp, 2020, "alpha", old, "load"),
                load({"\\old": "\\old"}, clock="2020-01-01", program="1 (x)") | {"files": [old], "s": 1.0},
            )
            (tmp / "lists").mkdir()
            (tmp / "lists/2020.gz").write_bytes(gzip.compress(entry("alpha").encode()))
            (tmp / "kernel-2020.json").write_text("[]")
            got = pack.gathered(tmp, tlpdb.releases_of(SATEX, tmp / "lists"))
            self.assertEqual(got["pages"]["alpha"]["main"], "alpha.sty")
            self.assertEqual([c["n"] for c in got["pages"]["alpha"]["cmds"]], ["\\alpha"])

    def test_the_day_of_the_runs_is_in_the_timing_alone(self):
        packs = []
        for day in (20000, 21000):
            with tempfile.TemporaryDirectory() as tmp:
                tmp = Path(tmp)
                self.records(tmp, 2020, ["alpha", "beta"], day)
                (tmp / "lists").mkdir()
                (tmp / "lists/2020.gz").write_bytes(
                    gzip.compress(b"\n\n".join(entry(n).encode() for n in ("alpha", "beta")))
                )
                (tmp / "kernel-2020.json").write_text("[]")
                got = pack.gathered(tmp, tlpdb.releases_of(SATEX, tmp / "lists"))
                pack.pack(got, tmp / "pack")
                packs.append({p.name: p.read_bytes() for p in (tmp / "pack").iterdir()})
        self.assertEqual({name for name in packs[0] if packs[0][name] != packs[1][name]}, {"timing.json.xz"})

    def test_where_a_missing_package_comes_from(self):
        p = lambda n, *run: {"rev": 7, "size": 9, "sum": n * 3, "run": [f"texmf-dist/{f}" for f in run]}
        got = pack.containers(
            2026,
            {
                "b": p("b", "tex/latex/b/b.sty", "tex/latex/b/x.cfg", "fonts/b.tfm"),
                "a": p("a", "tex/latex/a/x.cfg", "bibtex/bst/a/a.bst"),
                "old": {"run": []},
            },
        )
        self.assertEqual(
            got,
            {
                "release": 2026,
                "packages": {"a": [7, 9, "aaa"], "b": [7, 9, "bbb"]},
                "files": {"a.bst": "a", "b.sty": "b", "x.cfg": ["a", "b"]},
            },
        )

    def test_a_shard_is_the_packages_of_its_letters(self):
        names = ["amsmath", "Beamer", "cite", "12many"]
        own = {name: {"run": [f"texmf-dist/tex/latex/p/{name}.sty"], "docs": []} for name in names}
        self.assertEqual([*collection.beginning_with(own, "ab")], ["amsmath", "Beamer", "12many"])
        self.assertRaises(argparse.ArgumentTypeError, collection.range_of, "4/3")


class Models(unittest.TestCase):
    """The feature models of a package's files over the releases."""

    def history(self, revisions={}, **models_):
        runs = {("tex/latex/a/a.sty", int(y[1:]), "load"): r for y, r in models_.items()}
        return models.history(runs, revisions)["a.sty"]

    def test_a_model_is_kept_once_for_the_releases_that_have_it(self):
        small, large = {"rows": [{"feature": "a/x"}]}, {"rows": [{"feature": "a/x"}, {"feature": "a/y"}]}
        got = self.history(y2023=load({}, model=small), y2024=load({}, model=small), y2025=load({}, model=large))
        self.assertEqual(
            got, {"models": [small["rows"], large["rows"]], "in": {"2023": 0, "2024": 0, "2025": 1}, "open": {}}
        )

    def test_a_release_without_a_whole_model_lost_no_option(self):
        model = {"rows": [{"feature": "a/x"}]}
        got = self.history(
            y2023=load({}, model=model),
            y2024=load({}, model={"open": "stopped after 90 s"}),
            y2025={"failed": "stopped after 90 s"},
            y2026=load({}),
        )
        self.assertEqual(got["in"], {"2023": 0})
        self.assertEqual(got["open"], {"2024": "stopped after 90 s", "2025": "stopped after 90 s", "2026": "not run"})

    def test_releases_with_the_same_files_have_one_model(self):
        old, new = {"rows": [{"feature": "a/x"}]}, {"rows": [{"feature": "a/y"}]}
        cut = {"open": "stopped after 90 s"}
        runs = {"y2023": load({}, model=old), "y2024": load({}), "y2025": load({}, model=new)}
        got = self.history({2023: 7, 2024: 7, 2025: 7, 2026: 8}, **runs, y2026=load({}, model=cut))
        self.assertEqual((got["models"], got["in"]), ([new["rows"]], {"2023": 0, "2024": 0, "2025": 0}))
        got = self.history({2023: 7, 2024: 7}, y2023=load({}, model=cut), y2024=load({}))
        self.assertEqual(got["open"], {"2023": "stopped after 90 s", "2024": "stopped after 90 s"})

    def test_another_order_is_no_change(self):
        was, now = ({"rows": [{"feature": "a/x", "sets": sets}]} for sets in (["\\a", "\\b"], ["\\b", "\\a"]))
        self.assertEqual(models.steps(self.history(y2025=load({}, model=was), y2026=load({}, model=now))), [])

    def test_a_choice_changes_with_its_members_and_not_with_its_name(self):
        choice = lambda group, *names: {"rows": [{"feature": n, "group": [group]} for n in names]}
        history = self.history(
            y2024=load({}, model=choice("\\old", "a/x", "a/y")),
            y2025=load({}, model=choice("\\new", "a/x", "a/y")),
            y2026=load({}, model=choice("\\new", "a/x", "a/y", "a/z")),
        )
        (step,) = models.steps(history)
        self.assertEqual((step["year"], step["added"], step["changed"]), ("2026", ["a/z"], {}))
        apart = {"rows": [{"feature": "a/x"}, {"feature": "a/y"}]}
        (step,) = models.steps(
            self.history(y2025=load({}, model=apart), y2026=load({}, model=choice("g", "a/x", "a/y")))
        )
        self.assertEqual(step["changed"]["a/x"], {"group": [None, ["a/y"]]})

    def test_an_option_that_fails_alone_has_no_relations(self):
        rows = [
            {"feature": "a/x", "excludes": ["a/fails", "a/y"], "note": "not tried together with 3 others"},
            {"feature": "a/y", "implies": ["a/fails"]},
            {"feature": "a/fails", "errors": ["It takes a value"], "excludes": ["a/x"]},
        ]
        self.assertEqual(
            models.sure(rows),
            [
                {"feature": "a/x", "excludes": ["a/y"]},
                {"feature": "a/y"},
                {"feature": "a/fails"},
            ],
        )

    def test_a_file_says_what_loads_it(self):
        path = "tex/generic/pgf/frontendlayer/tikz/libraries/tikzlibraryangles.code.tex"
        runs = {(path, 2026, "load"): load({}, model={"rows": [{"feature": "/tikz/angle"}]})}
        (of,) = models.history(runs, {}).values()
        self.assertEqual(of["use"], ("\\usepackage{tikz}\n\\usetikzlibrary{angles}", "angles"))

    def test_the_history_of_real_packages(self):
        fixture = Path(__file__).parent / "../doc/site/tests/fixtures/texlive-models.json"
        runs = {
            (f, int(year), "load"): load({}, model=model)
            for f, of in json.loads(fixture.read_text(encoding="utf-8")).items()
            for year, model in of.items()
        }
        page = models.shown(models.history(runs, {}))
        (step,) = page["cwpuzzle.sty"]["steps"]
        self.assertEqual((step["since"], step["year"], step["removed"]), ("2025", "2026", []))
        self.assertEqual(step["added"], ["cwpuzzle/Huge", "cwpuzzle/french", "cwpuzzle/huge"])
        self.assertEqual(sorted(step["changed"]), ["cwpuzzle/german", "cwpuzzle/ngerman"])
        # the run of 2025 was cut off: nothing came with 2026
        self.assertEqual((page["picture.sty"]["steps"], page["picture.sty"]["in"]), ([], {"2026": 0}))
        self.assertIn("stopped", page["picture.sty"]["open"]["2025"])
        self.assertIn("french", models.option_names(page))

        def said(answer):
            runner = mock.MagicMock(run=lambda *_: answer, warm={})
            return models.feature_model(runner, mock.Mock(), "a.sty", "a.sty", 15, {"engine": "pdftex"})

    def test_a_row_says_how_sure_it_is(self):
        said = {"feature": "a/x", "col": 3, "implies": [], "sets": ["\\ifx=true"], "may": False, "default": None}
        self.assertEqual(models.row_of(said | {"effects": "exact"}), {"feature": "a/x", "sets": ["\\ifx=true"]})
        self.assertEqual(models.row_of(said | {"effects": "unknown", "may": True})["effects"], "unknown")

    def test_a_run_cut_off_is_no_empty_model(self):
        def said(answer):
            runner = mock.MagicMock(run=lambda *_: answer, warm={})
            return models.feature_model(runner, mock.Mock(), "a.sty", "a.sty", 15, {"engine": "pdftex"})

        self.assertEqual(said(([{"feature": "a/x"}], "", 1)), {"rows": [{"feature": "a/x"}]})
        self.assertEqual(said(([], "", 1)), {"rows": []})
        self.assertEqual(said((None, "stopped after 15 s", 15)), {"open": "stopped after 15 s"})


@unittest.skipUnless(
    {"TEXDB_SATEX", "TEXDB_TREE"} <= os.environ.keys(),
    "TEXDB_SATEX=the program and TEXDB_TREE=YEAR=ROOT run it, some minutes",
)
class Agnostic(unittest.TestCase):
    """The same packages give the same bytes in another language, time zone, home and folder, in another order, and
    where faketime is installed on another day. [`Shards`] has the day without it."""

    def test_the_machine_and_the_order_leave_no_trace(self):
        here, packs = Path(__file__).with_name("texdb.py"), []
        for i, (jobs, names, where, env) in enumerate(
            (
                (
                    1,
                    "booktabs,setspace,xspace,etaremune",
                    "a",
                    {"TZ": "UTC", "LC_ALL": "C", "HOME": "/nonexistent", "USER": "one"},
                ),
                (
                    4,
                    "etaremune,xspace,setspace,booktabs",
                    "a folder/of quite another/length",
                    {
                        "TZ": "Pacific/Kiritimati",
                        "LC_ALL": "de_DE.UTF-8",
                        "LANG": "tr_TR.UTF-8",
                        "HOME": "/tmp/anneliese",
                        "USER": "anneliese",
                        "TEXMFHOME": "/tmp/x",
                        "PWD": "/",
                        "PYTHONHASHSEED": "7",
                    },
                ),
            )
        ):
            with tempfile.TemporaryDirectory() as tmp:
                out = Path(tmp, where)
                out.mkdir(parents=True)
                call = lambda *a: subprocess.run(
                    [
                        *(["faketime", "2031-02-03 04:05:06"] if i and shutil.which("faketime") else []),
                        sys.executable,
                        "-X",
                        "utf8=0",
                        str(here),
                        *map(str, a),
                    ],
                    check=True,
                    env=env | {"PATH": os.environ["PATH"]},
                    capture_output=True,
                )
                call(
                    "collect",
                    "--satex",
                    os.environ["TEXDB_SATEX"],
                    "--out",
                    out,
                    "--tree",
                    os.environ["TEXDB_TREE"],
                    "--packages",
                    names,
                    "--jobs",
                    jobs,
                )
                call("pack", "--satex", SATEX, "--out", out, "--to", out / "pack")
                call("check", out / "pack")
                packs.append(
                    {p.name: p.read_bytes() for p in (out / "pack").iterdir() if not p.name.startswith("timing")}
                )
                # timing.json.xz alone tells of the machine
                texts = b"".join(lzma.decompress(b) if n.endswith(".xz") else b for n, b in packs[-1].items())
                # the date of its runs is no trace, also on the one day it is today's
                fixed = tree.Tree(*os.environ["TEXDB_TREE"].split("=", 1)).clock.encode()
                texts = texts.replace(b'"clock": "' + fixed, b"")
                for trace in (
                    tmp,
                    "anneliese",
                    os.environ["TEXDB_TREE"].split("=")[1],
                    str(Path.home()),
                    str(datetime.date.today()),
                    f"{datetime.date.today():%Y/%m/%d}",
                ):
                    self.assertNotIn(trace.encode(), texts)
        self.assertEqual(*(sorted(p) for p in packs))
        self.assertEqual([n for n in packs[0] if packs[0][n] != packs[1][n]], [])


def read_quietly(path):
    try:
        return path.read_bytes()
    except OSError:
        return b""


NEST = r"""\ProvidesPackage{nest}
\newenvironment{canvas}{\def\draw{d}\newenvironment{axis}{\def\plot{p}}{}}{}
\newenvironment{sheet}[1]{\def\cell{#1}}{}
\newcommand\sketch[1]{\begingroup\def\draw{d}\def\scratch{.}#1\endgroup}
\newcommand\twice[1]{#1#1}
\def\shared{s}
\def\same{s}
\def\canvaspaint{%
  % the colour a canvas takes
  \def\shared{t}%
  % set again as it is
  \def\same{s}}
\expandafter\def\expandafter\canvas\expandafter{\canvas\canvaspaint}
"""


class OnlyInside(unittest.TestCase):
    """Commands that stand only inside an environment or a command's argument."""

    def test_the_places_of_a_load(self):
        defs = {
            "\\a": {"tag": "environment", "args": "om", "usage": "\\begin{a}[⟨o⟩]{⟨width⟩} … \\end{a}"},
            "\\enda": {"tag": "macro"},
            "\\b": {},
            "\\endb": {},
            "\\c": {"tag": "macro", "args": "m"},
            "\\d": {"tag": "macro", "args": "o"},
        }
        environments, commands = inside.places({"defs": defs})
        self.assertEqual([p.open for p in environments], ["\\begin{a}{5cm}", "\\begin{b}"])
        self.assertEqual([p.lines() for p in commands], [["\\c{%", "x", "}"]])

    def test_the_environments_of_other_packages(self):
        record = {"defs": {}, "others": ["\\pic", "\\endpic", "\\list", "\\endlist", "\\endinput"], "there": []}
        self.assertEqual([p.label for p in inside.foreign(record, {"\\list", "\\endlist"})], ["pic"])

    def test_what_stands_inside_by_satex(self):
        root = os.environ.get("TEXDB_TREE", "").partition("=")[2]
        if not root:
            found = subprocess.run(["kpsewhich", "-var-value=SELFAUTOPARENT"], capture_output=True, text=True)
            root = found.stdout.strip()
        with tempfile.TemporaryDirectory() as tmp:
            dist, out = Path(tmp, "src").resolve(), Path(tmp, "out")
            dist.mkdir()
            out.mkdir()
            (dist / "nest.sty").write_text(NEST)
            runner = running.Runner(SATEX, out, work.Room(out, load=1e9))
            of = tree.Tree(2026, root)
            names = ["\\canvas", "\\endcanvas", "\\sheet", "\\endsheet", "\\sketch", "\\twice"]
            names += ["\\shared", "\\same", "\\canvaspaint"]
            defs = {n: {"tag": "macro", "args": ""} for n in names}
            defs["\\sheet"] = {"tag": "environment", "args": "m"}
            defs["\\sketch"] = defs["\\twice"] = {"tag": "macro", "args": "m"}
            load_ = {"defs": defs, "others": [], "engine": "pdftex", "form": "latex2e", "docs": {"shared": ["user", "a colour"]}}
            got = inside.inside_run(runner, of, "nest.sty", {"nest.sty"}, load_, dist, 90, {"dirs": [str(dist)]})
        found = {name: entry["in"] for name, entry in got["defs"].items()}
        self.assertEqual(found["\\draw"], ["canvas", "\\sketch"])
        # another meaning inside is told, the same one set again is not
        self.assertEqual((found["\\shared"], got["defs"]["\\shared"]["again"]), (["canvas"], 1))
        self.assertNotIn("\\same", found)
        self.assertEqual((found["\\plot"], found["\\axis"], found["\\cell"]), (["axis"], ["canvas"], ["sheet"]))
        # no manual names it and no environment has it
        self.assertNotIn("\\scratch", found)
        self.assertEqual(got["places"]["\\twice"], "")
        self.assertEqual(got["recipe"], inside.RECIPE)

    def test_commands_that_open_a_place_are_tried_first(self):
        rows = (("\\far", "\\near"), ("\\near", "\\bgroup"), ("\\no", "\\x"))
        calls = [{"name": n, "callee": c} for n, c in rows]
        self.assertEqual(inside.steps_to(calls, ["\\bgroup"]), {"\\bgroup": 0, "\\near": 1, "\\far": 2})

    def test_a_row_that_means_something_else_inside(self):
        entry = {"tag": "macro", "f": 0, "l": 2, "in": ["canvas"], "again": 1}
        record = {"files": ["tex/latex/a/a.sty"], "defs": {"\\x": entry, "\\fill": entry}, "docs": {}, "s": 1.0}
        runs = {("a", 2020, "load"): load({"\\x": "\\x"}), ("a", 2020, "inside"): record | {"untried": ["\\y"]}}
        page = Runs.export(self, runs)["p/a.json"]
        cmds = {c["n"]: (c.get("in"), c.get("also"), c.get("again")) for c in page["cmds"]}
        self.assertEqual(cmds, {"\\x": (None, ["canvas"], None), "\\fill": (["canvas"], None, 1)})
        self.assertEqual(page["untried"], 1)

    def test_the_page_and_the_search_say_where(self):
        def record(*names):
            defs = {n: {"tag": "macro", "f": 0, "l": 2, "in": where} for n, where in names}
            return {"files": ["tex/latex/a/a.sty"], "defs": defs, "places": {}, "docs": {}, "s": 1.0}

        runs = {("a", 2020, "load"): load({"\\x": "\\x"}), ("b", 2020, "load"): load({"\\y": "\\y"})}
        runs["b", 2020, "load"]["files"] = ["tex/latex/b/b.sty"]
        runs["a", 2020, "inside"] = record(("\\draw", ["canvas"]))
        runs["b", 2020, "inside"] = record(("\\draw", ["sheet", "\\y"])) | {"files": ["tex/latex/b/b.sty"]}
        files = Runs.export(self, runs, "ab")
        cmds = {c["n"]: c.get("in") for c in files["p/a.json"]["cmds"]}
        self.assertEqual(cmds, {"\\draw": ["canvas"], "\\x": None})
        rows = [r[0] for r in files["index.json"]["packages"]]
        where = {k: v for name, of in files.items() if name.startswith("in/") for k, v in of.items()}
        self.assertEqual(where, {"\\draw": {str(rows.index("a")): ["canvas"], str(rows.index("b")): ["sheet", "\\y"]}})
        named = {k: v for name, of in files.items() if name.startswith("n/") for k, v in of.items()}
        self.assertEqual(sorted(named["\\draw"]), sorted([rows.index("a"), rows.index("b")]))
        self.assertEqual([i for i in files["issues.json"] if i[1] == "clash"] if "issues.json" in files else [], [])

    def test_only_a_run_that_entered_a_place_spares_another_file_it(self):
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp)
            of = collection.Collection(out, mock.Mock(), {}, 90, collection.Part.ALL)
            picture = {"\\tikzpicture": {"f": 0, "l": 1}, "\\endtikzpicture": {"f": 0, "l": 2}}
            loaded = {"key": "k", "defs": picture, "files": ["tikz.code.tex"]}
            task = collection.Task(2026, "pgf", "tex/latex/tikz.sty", "inside", frozenset())
            library = "tex/generic/library.code.tex"  # before tikz.sty, and its own run comes much later
            at = collection.kept_at(out, 2026, "pgf", library, "load")
            at.parent.mkdir(parents=True)
            machine.keep(at, loaded)
            self.assertEqual(of.entered_by_others(task, loaded), set())
            machine.keep(collection.kept_at(out, 2026, "pgf", task.path, "load"), loaded)
            for old in {}, {"skipped": ["\\tikzpicture"]}:
                self.assertTrue(of.skipped_in_vain(task, {"key": "k"} | old), old)
            self.assertFalse(of.skipped_in_vain(task, {"key": "k", "skipped": []}))
            done = {"key": "k", "recipe": inside.RECIPE, "places": {"tikzpicture": ""}}
            machine.keep(collection.kept_at(out, 2026, "pgf", library, "inside"), done)
            self.assertEqual(of.entered_by_others(task, loaded), {"\\tikzpicture"})
            self.assertFalse(of.skipped_in_vain(task, {"key": "k"}))

    def test_a_record_is_made_again_for_another_recipe_and_goes_on_to_the_next_release(self):
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp)
            runner = mock.Mock(version="v")
            of = collection.Collection(out, runner, {2025: None, 2026: None}, 90, collection.Part.ALL)
            task = collection.Task(2026, "a", "a.sty", "inside", frozenset())
            old = {"key": of.digest(2026, task.own), "recipe": inside.RECIPE, "satex": "v", "defs": {}, "limit": 90}
            with mock.patch.object(of, "digest", return_value=old["key"]):
                self.assertFalse(of.missing(task, old, 90))
                self.assertTrue(of.missing(task, old | {"recipe": inside.RECIPE - 1}, 90))
                before = collection.kept_at(out, 2025, "a", "a.sty", "inside")
                before.parent.mkdir(parents=True)
                machine.keep(before, old)
                self.assertEqual(of.inside(task, {}, 90), old)


class Environments(Runs):
    """An environment is a row of its own, `env:NAME`, on its page and in the name index."""

    def test_the_rows_and_the_search(self):
        runs = {("a", 2020, "load"): load({n: n for n in ("\\box", "\\endbox", "\\two", "\\endtwo", "\\ender")})}
        defs = runs["a", 2020, "load"]["defs"]
        defs["\\box"] |= {"tag": "alias", "usage": "\\begin{box} … \\end{box}"}
        defs["\\two"] |= {"tag": "environment", "does": "\\two{x} also works.", "does_from": "a manual"}
        files = Runs.export(self, runs)
        rows = {c["n"]: c.get("k") for c in files["p/a.json"]["cmds"]}
        self.assertEqual(
            rows, {"env:box": "environment", "env:two": "environment", "\\two": "environment", "\\ender": "macro"}
        )
        named = {k for name, of in files.items() if name.startswith("n/") for k in of}
        self.assertEqual({n for n in named if n != "\\par"}, set(rows))


class PlainEngines(unittest.TestCase):
    """A file for plain TeX is answered for under each engine that runs the format."""

    PATH = "tex/plain/a/a.tex"

    def test_only_what_is_missing_is_asked(self):
        asked = []

        def ask(_tree, _file, _queries, engine, *_, **__):
            asked.append(engine)
            raised = {"kind": "message", "detail": "errmessage", "key": "no e-TeX", "file": "a.tex", "line": 1}
            return {"occurrences": [raised] if engine == "tex" else [], "diagnostics": []}, "", 0

        def kernel(_tree, engine, form):
            if engine == "xetex":
                raise machine.Cut("no kernel")

        runner = mock.Mock(ask=ask, kernel=kernel)
        got = one_run.engines_run(runner, None, self.PATH, {"said": {"pdftex": {"answer": "ok"}}}, 9)
        self.assertEqual(asked, ["tex", "luatex", "ptex", "uptex", "euptex"])
        self.assertEqual(sorted(got["said"]), sorted(asked))
        self.assertEqual(got["said"]["tex"]["answer"], "error")

    def test_a_file_for_plain_tex_has_the_run_and_the_page_has_its_answers(self):
        lists_ = {2020: {"a": {"run": [f"texmf-dist/{self.PATH}"]}, "b": {"run": ["texmf-dist/tex/latex/b/b.sty"]}}}
        found = collection.tasks([2020], lists_, {}, 2020)
        self.assertEqual([t.package for t in found if t.stage == "engines"], ["a"])
        first = load({}) | {"form": "plain", "files": [self.PATH]}
        more = {"said": {"ptex": {"answer": "ok"}, "tex": {"answer": "error", "error": "no"}}}
        runs = {(self.PATH, 2020, "load"): first, (self.PATH, 2020, "engines"): more}
        record = package_pages.PackageRuns("a", runs, [2020]).first
        self.assertEqual(
            package_pages.engines_of(record), {"pdftex": "ok", "ptex": "ok", "tex": "fails: no"}
        )


class Reading(unittest.TestCase):
    def test_public(self):
        self.assertEqual(
            [
                schema.public(n)
                for n in (
                    "\\ab",
                    "\\\\",
                    "\\'",
                    "\\a*",
                    "\\größe",
                    "\\a@b",
                    "\\a:n",
                    "\\l_x",
                    "\\\\ab",
                    "\\+ab",
                    "\\a b",
                )
            ],
            [True] * 5 + [False] * 6,
        )

    def test_usage_shape(self):
        self.assertEqual(
            [schema.usage_shape(u) for u in ("\\x", "\\x[\\a[b]]{2}", "\\x*(1)", None)], ["", "[]{}", "*()", ""]
        )

    def test_what_the_kernel_took_over_is_not_gone(self):
        old, new = load(
            {"\\x": "\\x", "\\y": "\\y", "\\z": "\\z"},
        ), load({}, still={"2019": ["\\x", "\\y"]})
        self.assertEqual(package_pages.compared(old, new, (), (2019, 2020))["gone"], ["\\z"])

    def test_a_first_run_says_what_it_knows(self):
        run = (
            lambda names, **more: {
                "errors": [],
                "others": [],
                "unexplained": 1,
                "defs": {n: {"f": 0, "l": 1} for n in names},
            }
            | more
        )
        old, new = run(["\\a", "\\b"]), run(["\\b", "\\c"])
        self.assertIsNone(package_pages.compared(old, new, set(), (2019, 2020)))
        self.assertEqual(
            package_pages.compared(old, new | {"still": {"2019": []}}, set(), (2019, 2020)),
            {"gone": ["\\a"], "sig": [], "new": ["\\c"]},
        )

    def test_a_passing_name_does_not_go(self):
        old, new = load({"\\a": "\\a", "\\x": "\\x"}), load({"\\a": "\\a"})
        said = lambda **more: package_pages.compared(old, new | more, set())
        self.assertEqual(said(checked=2, passing=["\\x"]), {"gone": [], "sig": [], "new": []})
        self.assertEqual(said(checked=2, passing=[])["gone"], ["\\x"])
        self.assertIsNone(said(checked=2))

    def test_the_list_of_other_packages(self):
        commit, checksum = "a" * 40, "b" * 64
        text = f"# a note\nhttps://github.com/o/r sub v1={commit} v2={commit} # why\n\nhttps://x.org/p.tar.gz 1.0={checksum}\n"
        self.assertEqual(
            remote.extra_list(text),
            [
                ("https://github.com/o/r", "sub", [("v1", commit), ("v2", commit)]),
                ("https://x.org/p.tar.gz", "", [("1.0", checksum)]),
            ],
        )
        for bad in (
            f"http://github.com/o/r v1={commit}",
            "https://github.com/o/r",
            "https://github.com/o/r v1=main",
            f"https://github.com/o/r ../x v1={commit}",
        ):
            with self.assertRaises(ValueError):
                remote.extra_list(bad)

    def test_addresses_of_a_commit(self):
        a = "a" * 40
        self.assertEqual(
            remote.at_commit("https://github.com/o/r", a),
            (f"https://github.com/o/r/archive/{a}.tar.gz", f"https://github.com/o/r/blob/{a}"),
        )
        self.assertEqual(
            remote.at_commit("https://gitlab.com/o/r", a),
            (f"https://gitlab.com/o/r/-/archive/{a}/r-{a}.tar.gz", f"https://gitlab.com/o/r/-/blob/{a}"),
        )
        self.assertEqual(
            remote.at_commit("https://codeberg.org/o/r", a),
            (f"https://codeberg.org/o/r/archive/{a}.tar.gz", f"https://codeberg.org/o/r/src/commit/{a}"),
        )
        self.assertEqual(
            remote.tagged("1\trefs/tags/v1\n2\trefs/tags/v1^{}\n3\trefs/tags/v2\n4\trefs/tags/odd name\n"),
            [("v1", "2"), ("v2", "3")],
        )

    def test_an_archive_stays_in_its_folder(self):
        def tar(*members):
            out = io.BytesIO()
            with tarfile.open(fileobj=out, mode="w:gz") as t:
                for name, kind in members:
                    m = tarfile.TarInfo(name)
                    m.type, m.linkname, m.size = kind, "/etc/passwd", 1 if kind == tarfile.REGTYPE else 0
                    t.addfile(m, io.BytesIO(b"x") if m.size else None)
            return out.getvalue()

        with tempfile.TemporaryDirectory() as tmp:
            remote.unpacked(tar(("p/a.sty", tarfile.REGTYPE), ("p/link.sty", tarfile.SYMTYPE)), Path(tmp, "in"))
            self.assertEqual([p.name for p in Path(tmp, "in/p").iterdir()], ["a.sty"])
            for name in ("../a.sty", "/a.sty", "p/../../a.sty", "C:/a.sty"):
                with self.assertRaises(ValueError):
                    remote.unpacked(tar((name, tarfile.REGTYPE)), Path(tmp, "bad"))

    def test_the_main_files_come_first_and_the_lint_right_after_its_load(self):
        """Of two packages the one that more need, `b`, goes first, but its second file after the main one of `a`."""
        names = {"a": ("a",), "b": ("b", "more")}
        run = lambda n: {"run": [f"texmf-dist/tex/latex/{n}/{f}.sty" for f in names[n]]}
        lists = {y: {n: run(n) for n in names} for y in (2019, 2020)}
        found = collection.tasks((2019, 2020), lists, {"b": 9}, 2020)
        self.assertEqual(
            [(task.year, Path(task.path).stem, task.stage) for task in found],
            [
                (2020, "b", "load"),
                (2019, "b", "load"),
                (2020, "a", "load"),
                (2019, "a", "load"),
                (2020, "more", "load"),
                (2019, "more", "load"),
                *((2020, name, stage) for name in ("b", "a", "more") for stage in ("inside", "lint", "shell")),
            ],
        )
        for first, begins in ((("a",), "a"), (("more.sty", "a"), "more")):
            self.assertEqual(Path(collection.tasks([2020], lists, {"b": 9}, 2020, {}, first)[0].path).stem, begins)

    def test_what_the_last_pack_shows_is_run_before_all_else(self):
        """A job may end before it has run everything, and the check wants no package back that had a page."""
        lists = {2020: {n: {"run": [f"texmf-dist/tex/latex/{n}/{n}{i}.sty" for i in (1, 2)]} for n in "abc"}}
        found = collection.tasks([2020], lists, {"a": 9, "b": 5, "c": 1}, 2020, {}, ("c",), {"b": {}})
        self.assertEqual([Path(task.path).stem for task in found[:6]], ["c1", "c2", "b1", "b2", "a1", "a2"])

    def queued(self, tasks, done=()):
        """The runs in their order, those `done` recorded."""
        of = collection.Collection(Path("out"), None, {}, 9, collection.Part.ALL)
        of.due = lambda todo, limit, *_: ((task, limit) for task in todo if (task.package, task.stage) not in done)
        return [(task.package, task.stage) for task, _ in of.queued(tasks, 9)]

    def test_the_second_stages_do_not_wait_for_all_loads(self):
        lists = {2020: {n: {"run": [f"texmf-dist/tex/latex/{n}/{n}.sty"]} for n in "abcd"}}
        found = collection.tasks([2020], lists, {"a": 9, "b": 5, "c": 1}, 2020)
        stages = [("inside"), ("lint"), ("shell")]
        # `a` and `b` are loaded: their second stages take turns with the loads of `c` and `d`
        self.assertEqual(
            self.queued(found, {("a", "load"), ("b", "load")})[:6],
            [("c", "load"), ("a", "inside"), ("d", "load"), ("a", "lint"), ("a", "shell"), ("b", "inside")],
        )
        # a load that is due goes before the first run that waits for it, and once
        order = self.queued(found, {(n, "load") for n in "bcd"})
        self.assertEqual(order[:3], [("a", "load"), ("a", "inside"), ("a", "lint")])
        self.assertEqual(order.count(("a", "load")), 1)
        self.assertEqual(len(order), 1 + 4 * len(stages))
        named = collection.tasks([2020], lists, {"a": 9}, 2020, {}, ("d",))
        self.assertEqual(self.queued(named)[:4], [("d", stage) for stage in ("load", *stages)])

    def test_names_too_many_for_a_file_go_on_by_their_letters(self):
        used = {"\\tikz": 9, "env:table": 8} | {f"\\t{letter}{n}": 1 for letter in "ab" for n in range(12000)}
        files = letters.split("n", {name: [n] for name, n in used.items()}, lambda name: -used[name])
        self.assertEqual({name for of in files.values() for name in of}, set(used))
        self.assertLessEqual({"\\tikz", "env:table"}, set(files["n/.json"]))
        self.assertTrue(all(letters.plain(name).startswith("ta") for name in files["n/-74-61.json"]))
        self.assertLess(max(len(json.dumps(of)) for of in files.values()), 2 * letters.SIZE)

    def test_models_are_packed_by_column_each_value_once(self):
        rows = [
            {"feature": "a/x", "overrides": ["a/y"], "initial": True},
            {"feature": "a/y", "overrides": ["a/x"]},
        ]
        packed = columns.packed({"a.sty": {"models": {0: rows, 1: rows[1:]}, "in": {"2026": 1}}})
        self.assertEqual(packed["texts"], ["a/x", "a/y"])
        self.assertEqual(packed["lists"], [[0, 1]])
        self.assertEqual(packed["columns"]["texts"], {"feature": [1, 2]})
        self.assertEqual(packed["columns"]["lists"], {"overrides": [1, 1]})
        self.assertEqual(packed["columns"]["plain"], {"initial": [True, None]})
        self.assertEqual(packed["files"], {"a.sty": {"models": {0: [0, 1], 1: [1]}, "in": {"2026": 1}}})

    def test_a_model_is_packed_whatever_its_fields_hold(self):
        of = lambda to: {"feature": "a/x", "changes": [{"name": "\\x", "from": "", "to": to}]}
        packed = columns.packed({"a.sty": {"models": {0: [of("1")], 1: [of("2")], 2: [of("1")]}}})
        self.assertEqual(packed["columns"]["plain"], {"changes": [of("1")["changes"], of("2")["changes"]]})
        self.assertEqual(packed["files"]["a.sty"]["models"], {0: [0], 1: [1], 2: [0]})

    def test_a_class_file_counts_the_packages_that_load_it(self):
        pages = {"a": {"uses": {"x.cls": "", "b.sty": ""}}, "b": {"uses": {"x.cls": "a/option", "y.cls": ""}}}
        self.assertEqual(export.classes_of(pages), [("x.cls", 2), ("y.cls", 1)])

    def test_a_package_is_needed_by_what_names_it_and_by_what_loads_a_file_of_it(self):
        entry = lambda name, *deps: {"run": [f"texmf-dist/tex/latex/{name}/{name}.sty"], "deps": list(deps)}
        pages = {name: {"uses": {"a.sty": ""}} for name in ("b", "c")}
        packages = {"a": entry("a"), "b": entry("b", "a"), "d": entry("d", "a")}
        self.assertEqual(collection.needed_by(pages, packages), {"a": 3})

    def test_a_kept_record_that_answers_is_not_made_again(self):
        task = collection.Task(2020, "a", "tex/latex/a/a.sty", "load", frozenset(OWN))
        deeper = collection.dataclasses.replace(task, depth=schema.Depth.EXPLAINED)
        with tempfile.TemporaryDirectory() as tmp:
            tree = type("T", (), {"dist": Path(tmp)})
            of = collection.Collection(
                Path(tmp), type("R", (), {"version": "1"}), {2020: tree}, 90, collection.Part.ALL
            )
            settled = {"checked": one_run.CHECKED, "depth": 0, "model": {"rows": []}}
            kept = load({}, **settled, satex="1", key=of.digest(2020, task.own))
            missing = lambda task=task, limit=15, **more: of.missing(task, kept | more, limit)
            self.assertTrue(of.missing(task, None, 15))
            self.assertFalse(missing())
            self.assertTrue(missing(key="other files"))
            self.assertTrue(missing(checked=1))
            self.assertTrue(missing(deeper))
            self.assertFalse(missing(deeper, depth=schema.Depth.EXPLAINED))
            (Path(tmp) / task.path).parent.mkdir(parents=True)
            (Path(tmp) / task.path).touch()
            machine.keep(task.kept_at(Path(tmp)), kept)
            due = lambda version: len([*of.due([task], 90, version)])
            self.assertEqual([due(None), due("1"), due("2")], [0, 0, 1])  # one of another satex, where it counts
            of_models = lambda version: len([*of.due([task], 90, version, collection.Part.MODELS)])
            machine.keep(task.kept_at(Path(tmp)), kept | {"model": {"rows": [], "satex": "2"}})
            self.assertEqual([of_models("1"), of_models("2")], [1, 0])  # a model has a version of its own
            self.assertTrue(missing(sums={task.path: "another text"}))
            kept |= {"failed": "stopped after 15 s", "limit": 15}
            self.assertFalse(missing(limit=15))
            self.assertTrue(missing(limit=90))

    def test_a_model_is_asked_for_where_the_files_are_others(self):
        package = {"run": [f"texmf-dist/{f}" for f in OWN], "src": [], "docs": [], "rev": 1}
        modeled = lambda newest, before: [
            task.modeled
            for task in collection.tasks([2020], {2020: {"a": package}}, {}, newest, before)
            if task.stage == "load"
        ]
        self.assertEqual(modeled(2021, {2020: {"a": package}}), [False])
        self.assertEqual(modeled(2021, {2020: {"a": package | {"rev": 0}}}), [True])
        self.assertEqual(modeled(2021, {}), [True])
        self.assertEqual(modeled(2020, {2020: {"a": package}}), [True])

    def test_a_load_without_its_model_is_due(self):
        due = lambda longer=False, path="a.sty", **more: models.due(path, load({}) | more, longer)
        self.assertTrue(due())
        self.assertFalse(due(path="a.tex"))
        self.assertFalse(due(model={"rows": []}))
        self.assertFalse(due(model={"open": "stopped after 15 s"}))
        self.assertTrue(due(longer=True, model={"open": "stopped after 15 s"}))

    def test_a_run_has_a_limit_of_computing(self):
        with tempfile.TemporaryDirectory() as tmp:
            for name, code in (
                ("good", "echo '[1]'; echo said >&2"),
                ("bad", "echo no; echo why >&2; exit 2"),
                ("killed", '[ "$1" = --version ] || kill -9 $$'),
                ("endless", '[ "$1" = --version ] || while :; do :; done'),
            ):
                Path(tmp, name).write_text("#!/bin/sh\n" + code + "\n")
                Path(tmp, name).chmod(0o755)
            tree = type("T", (), {"bin": Path(tmp), "clock": "2020-01-01"})
            run = lambda name: running.Runner(Path(tmp, name), Path(tmp), work.Room(Path(tmp), load=1e9)).run(
                tree, [], 1
            )
            self.assertEqual(run("good")[:2], ([1], "said\n"))
            self.assertEqual(run("bad")[:2], (None, "exit code 2: why"))
            self.assertEqual(run("killed")[:2], (None, "ended by SIGKILL"))
            self.assertEqual(run("endless")[:2], (None, "stopped after 1 s"))
            began = time.monotonic()
            self.assertEqual(machine.said_by(["/bin/sh", "-c", "sleep 98765 & sleep 98765"], 0.2, {}), "")
            self.assertLess(time.monotonic() - began, 60)
            alive = lambda: [p for p in Path("/proc").glob("[0-9]*/cmdline") if b"sleep\x0098765" in read_quietly(p)]
            while (left := alive()) and time.monotonic() - began < 60:
                time.sleep(0.05)
            self.assertEqual(left, [])


class Verdicts(unittest.TestCase):
    def test_a_probe_tells_which_command_reads_a_name_with_a_hole(self):
        pages = {
            "host": {"cmds": [{"n": "\\use", "args": "som"}, {"n": "\\two", "args": "mm"}]},
            "host-ext": {"own": {"host-lib-a.b.sty": {"engines": {"pdflatex": "error: x"}}}},
        }
        self.assertEqual(loaders.candidates(pages), {"host": {("host-ext", "host-lib-a.b.sty")}})
        other = {"main": "host-zz.ldf", "engines": {"pdflatex": "error: x"}}
        self.assertEqual(loaders.candidates(pages | {"host-zz": other})["host"] - {("host-ext", "host-lib-a.b.sty")},
                         {("host-zz", "host-zz.ldf")})  # fmt: skip
        said = {"dependencies": [{"status": "not-found", "name": "host-lib-zzqaqzz"}]}
        said |= {"files": [{"path": "t/host-lib-a.b.sty"}], "occurrences": []}
        self.assertEqual(list(loaders.recipes("h", [], "h-fr.ldf")), ["\\usepackage[fr]{h}"])
        runner = mock.Mock(written=lambda *_: "x.tex", ask=lambda *_, **__: (said, "", 0))
        self.assertEqual(
            loaders.hosted(runner, None, pages), {"host-lib-a.b.sty": "\\usepackage{host}\n\\use{a.b}"}
        )

    def test_a_refusal_is_told_from_a_break(self):
        self.assertTrue(loaders.demand([["Class x Error: no degree given"]]))
        self.assertTrue(loaders.demand([["LaTeX Error: This file needs \\DocumentMetadata."]]))
        self.assertFalse(loaders.demand([["Undefined control sequence \\y"]]))
        text = loaders.met(None, None, "a.cls", "This file needs \\DocumentMetadata.", 1)
        self.assertEqual(loaders.preamble_of(text), "\\DocumentMetadata{}\n\\documentclass{a}")

    def test_a_font_description_is_read_by_its_encoding_not_alone(self):
        at = "texmf-dist/tex/latex/p/"
        self.assertEqual(tree.starts({"run": [at + "b1cmr.fd", at + "b1enc.def"]}), ["tex/latex/p/b1enc.def"])
        self.assertEqual(tree.starts({"run": [at + "t1abc.fd"]}), ["tex/latex/p/t1abc.fd"])

    def test_a_load_is_asked_of_one_tex_run_on_a_clean_folder(self):
        with tempfile.TemporaryDirectory() as tmp:
            runner = running.Runner(shutil.which("true"), Path(tmp), work.Room(Path(tmp), load=1e9))
            runner.run, runner.last = lambda *_: ([], "", 0), collections.defaultdict(str)
            runner.ask(argparse.Namespace(clock="2026-12-31", year=2026), "x.tex", [], dirs=("d",))
            (request,) = runner.cache.glob("request-*.json")
            self.assertEqual(json.loads(request.read_text())["config"]["limits.build_runs"], 1)

    def test_a_file_that_runs_only_as_part_of_another_is_no_main_file(self):
        rec = lambda files, *errors: {"files": files, "errors": list(errors)}
        files = [f"tex/generic/p/{f}.tex" for f in ("p_a", "p_b", "p_help")]
        loads = [rec([files[0], files[2]]), rec([files[1], files[2]]), rec([files[2]], ["no", ""])]
        runs = {(f, 2026, "load"): r for f, r in zip(files, loads)}
        got = package_pages.PackageRuns("p", runs, [2026])
        self.assertNotEqual(got.main, files[2])
        self.assertIn(files[2], got.loaded)

    def test_the_first_file_takes_what_it_does_not_tell_of_a_command_from_the_next(self):
        rec = lambda **told: {"files": ["a.tex"], "defs": {"\\x": {"f": 0, "l": 1, "tag": "alias"} | told}, "errors": []}
        runs = mock.Mock(loaded={"b": rec(), "a": rec(signature="m")}, sets_anew=lambda *_: False)
        with mock.patch.object(package_pages, "only_inside", return_value={}):
            own, _, _ = package_pages.commands(runs, {})
        self.assertEqual(own["\\x"]["sig"], "m")

    def test_the_command_newenvironment_writes_with_its_end_is_an_environment(self):
        entry = lambda **told: {"f": 0, "l": 1} | told
        ends = lambda **told: {"\\y": entry(), "\\endy": entry(tag="environment", **told)}
        for told, kind in ({"by": "\\newenvironment"}, "environment"), ({"by": "\\def"}, None):
            record = {"files": ["a.tex"], "defs": ends(**told), "errors": []}
            runs = mock.Mock(loaded={"a": record}, sets_anew=lambda *_: False)
            with mock.patch.object(package_pages, "only_inside", return_value={}):
                own, _, _ = package_pages.commands(runs, {})
            self.assertEqual(own["\\y"].get("k"), kind)

    def test_changes_up_to_a_release_go_with_that_release_s_source(self):
        was = {"revs": {"2025": 1, "2026": 2}, "tls": {"2025": {"to": 2026}}}
        self.assertTrue(gone.explained(("tls", "2025"), was, {"revs": {"2025": 1, "2026": 3}}))
        self.assertFalse(gone.explained(("tls", "2025"), was, {"revs": {"2025": 1, "2026": 2}}))

    def test_a_change_told_of_releases_in_between_is_not_gone(self):
        step = lambda to, *new: {"to": to, "gone": [], "sig": [], "new": list(new)}
        was = {"revs": {}, "own": {"a.sty": {"tls": {"2022": step(2024, "\\x")}}}}
        now = {"own": {"a.sty": {"tls": {"2022": step(2023), "2023": step(2024, "\\x")}}}}
        path = ("own", "a.sty", "tls", "2022", "new", "\\x")
        self.assertTrue(gone.narrowed(path, was, now))
        for none in (path[:4] + ("to",), path[:4] + ("gone",)):  # no change named, none found again
            self.assertFalse(gone.narrowed(none, was, now))
        now["own"]["a.sty"]["tls"]["2023"] = step(2024)
        self.assertFalse(gone.narrowed(path, was, now))

    def test_an_engine_that_is_no_longer_asked_is_not_gone(self):
        refused = {"engines": {"xelatex": "error: no font", "pdflatex": "error: no font"}}
        of_a_file = ("own", "a.sty", "engines", "platex"), {"own": {"a.sty": refused}}
        for path, now in (("engines", "platex"), refused), of_a_file:
            self.assertTrue(gone.unasked(path, now))
        self.assertFalse(gone.unasked(("engines", "platex"), {"engines": {"xelatex": "ok"}}))
        self.assertFalse(gone.unasked(("engines", "xelatex"), refused))
        self.assertFalse(gone.unasked(("engines", "platex"), {}))

    def test_the_end_of_an_environment_is_no_command_that_can_go(self):
        now = {"cmds": [{"n": "\\x", "k": "environment"}, {"n": "\\y", "k": "macro"}]}
        self.assertTrue(gone.closes(("cmds", "\\endx"), now))
        for none in "\\endy", "\\endz", "\\x":
            self.assertFalse(gone.closes(("cmds", none), now))
        self.assertFalse(gone.closes(("cmds", "\\endx", "keys"), now), "a part of it that is lost")
        two = {"cmds": [{"n": "\\foo", "f": 0, "l": 10}, {"n": "\\endfoo", "f": 0, "l": 10}]}
        after = {"cmds": two["cmds"][:1]}
        self.assertEqual(gone.lost(two, after), [("cmds", "\\endfoo")])
        self.assertFalse(gone.closes(("cmds", "\\endfoo"), after), "two definitions on a line are no environment")

    def test_a_name_past_those_a_row_shows_is_not_gone(self):
        names = [f"\\m{i:02}" for i in range(package_pages.CREATED)]
        row = lambda fx: {"cmds": [{"n": "\\x", "fx": fx}]}
        path = lambda name: ("cmds", "\\x", "fx", name)
        self.assertTrue(gone.crowded(path("\\z"), row(names)))
        self.assertFalse(gone.crowded(path("\\a"), row(names)), "it would be shown, so it is not created")
        self.assertFalse(gone.crowded(path("\\z"), row(names[1:])), "all are shown")

    def test_what_a_load_that_stopped_told_is_not_gone_with_one_that_loads(self):
        failed, loads = {"engines": {"pdflatex": "error: no font"}}, {"engines": {"lualatex": "ok"}}
        path = ("effects", "catcode of _")
        self.assertTrue(gone.loads_first(path, failed, loads))
        self.assertTrue(gone.loads_first(("own", "a.sty", *path), {"own": {"a.sty": failed}}, {"own": {"a.sty": loads}}))
        for was, now in (loads, loads), (failed, failed), ({}, loads):
            self.assertFalse(gone.loads_first(path, was, now))
        self.assertFalse(gone.loads_first(("engines", "pdflatex"), failed, loads))
        # an error that a run of pdfTeX no longer raises takes no command with it
        was = {"engines": {"pdflatex": "error: x"}, "cmds": [{"n": "\\a"}, {"n": "\\b"}]}
        now = {"engines": {"pdflatex": "ok"}, "cmds": []}
        for lost in gone.lost(was, now):
            self.assertFalse(gone.loads_first(lost, was, now), lost)
        self.assertTrue(gone.loads_first(("loads", "package CJK"), failed, loads | {"runsin": ["lualatex"]}))
        own = ("own", "a.sty", "loads", "package CJK")
        now = {"own": {"a.sty": loads}, "runsin": ["lualatex"]}
        self.assertTrue(gone.loads_first(own, {"own": {"a.sty": failed}}, now))

    def test_a_load_that_fails_with_a_shell_too_says_what_the_shell_run_did(self):
        stops = lambda why: {"occurrences": [{"kind": "error", "detail": why}]}
        runner = mock.Mock()
        runner.ask.side_effect = [(stops("needs a shell"), "", 1), (None, "stopped after 90 s", 90)]
        with mock.patch.object(one_run, "raised", lambda got, sure=False: [(got["occurrences"][0]["detail"], "a", 1)]):
            with mock.patch.object(one_run, "doubt", lambda got: ""):
                _, _, settings, said = one_run.tried(runner, None, "a.sty", "plain", [], 90)
        self.assertEqual((settings, said["pdftex"]["shell"]["error"]), ({}, "stopped after 90 s"))

    def test_text_satex_could_not_tell_never_was_a_name(self):
        self.assertTrue(gone.unread(("loads", "package \\\x02unknown name\x0412")))
        self.assertFalse(gone.unread(("effects", "catcode of \t")))

    def test_a_place_that_sets_only_known_names_asks_no_explain(self):
        walk, asked = inside.Inside.__new__(inside.Inside), []
        walk.found = {"docs": {}}
        walk.ask = lambda lines, queries, probe: asked.extend(q["type"] for q in queries) or (
            {"occurrences": [], "docs": []}, "", "d.tex")
        self.assertEqual(walk.standing([], 3, set(), False), ({}, ""))
        self.assertEqual(asked, ["occurrences", "docs"])

    def test_a_step_reaches_as_far_as_the_file_with_a_release_not_run(self):
        step = lambda to, *new: (2022, {"to": to, "gone": [], "sig": [], "new": list(new)})
        of = {"a": [step(2023)], "b": [step(2024, "\\x")]}
        with mock.patch.object(package_pages, "changes_of", lambda _, __, f: of[f]):
            found = package_pages.changes(mock.Mock(loaded=of, main="a"), {})
        self.assertEqual(found["2022"]["to"], 2024)

    def test_a_shared_model_goes_with_any_revision_it_stands_for(self):
        was = {"revs": {"2024": 1, "2026": 1}}
        path = ("models", "a.sty", "in", "2024")
        self.assertTrue(gone.explained(path, was, {"revs": {"2024": 1, "2026": 2}}))
        self.assertFalse(gone.explained(path, was, {"revs": {"2024": 1, "2026": 1}}))

    def test_the_package_s_own_style_and_a_class_are_no_parts(self):
        files = [f"tex/latex/p/{f}" for f in ("p.sty", "c.cls", "q.cbx")]
        rec = lambda files, *errors: {"files": files, "errors": list(errors)}
        loads = [rec(files[:1], ["no", ""]), rec(files[1:2], ["no", ""]), rec(files)]
        got = package_pages.PackageRuns("p", {(f, 2026, "load"): r for f, r in zip(files, loads)}, [2026])
        self.assertEqual((got.parts, got.main), (set(), files[0]))

    def test_a_plain_file_does_not_stand_for_a_font_description(self):
        of = lambda *files: tree.starts({"run": [f"texmf-dist/tex/{f}" for f in files]})
        self.assertEqual(of("latex/p/p.fd", "plain/p/p.tex"), ["tex/latex/p/p.fd", "tex/plain/p/p.tex"])
        self.assertEqual(of("latex/p/p.fd", "latex/p/q.tex"), ["tex/latex/p/q.tex"])

    def test_a_load_made_anew_keeps_the_whole_model_of_the_same_files(self):
        task = collection.Task(2026, "a", "tex/latex/a/a.sty", "load", frozenset(), depth=collection.Depth.LOADED)
        old = {"key": "k", "satex": "0", "defs": {}, "depth": 1, "errors": [], "model": {"rows": [1]}}
        c = collection.Collection(Path("o"), mock.Mock(version="1", setup={}), {2026: None}, 9, collection.Part.ALL)
        c.digest = lambda *_: "k"
        with (
            mock.patch.object(collection, "read_kept", return_value=old),
            mock.patch.object(collection, "load_run", return_value={"defs": {}, "depth": 1, "engine": "pdftex"}),
            mock.patch.object(collection, "set_up"),
            mock.patch.object(collection, "confirm"),
            mock.patch.object(collection.models, "asked", return_value=("a.sty", "a")),
            mock.patch.object(collection.models, "feature_model", return_value={"open": "stopped after 9 s"}),
        ):
            model = c.record(task, 9)["model"]
        self.assertEqual((model["rows"], model["again"]), ([1], "stopped after 9 s"))

    def test_the_main_file_is_the_one_the_others_load_then_the_most_like_name(self):
        files = ["a/p-lib-x-debug.sty", "a/p-lib-x.sty", "a/p-lib-utils.sty"]
        self.assertEqual(tree.main_file("p-ext", files[:2]), files[1])
        self.assertEqual(tree.main_file("p-ext", files, {files[2]: 2}), files[2])

    def test_records_of_the_recipe_before_stay_valid(self):
        """Only a load that refused, or missed a file unnoticed, or has another preamble now is made again."""
        with tempfile.TemporaryDirectory() as tmp:
            c = collection.Collection(Path(tmp), mock.Mock(), {}, 9, collection.Part.ALL)
            c.digest = lambda *_: "k"
            task = collection.Task(2026, "a", "tex/latex/a/a.sty", "load", frozenset(), modeled=False)
            kept = {"key": "k", "limit": 9, "defs": {}, "depth": 2, "checked": one_run.CHECKED, "errors": [], "said": {}}
            self.assertFalse(c.missing(task, kept, 9))
            for stage, record in ("lint", {}), ("inside", {"recipe": inside.RECIPE}):
                self.assertFalse(c.missing(dataclasses.replace(task, stage=stage), {"key": "k"} | record, 9))
            refused = kept | {"errors": [["Class a Error: no", "a.sty", 1]]}
            gone = kept | {"loads": [["package", "b", "a", "", "not-found", 0, 1]]}
            for of in refused, gone:
                self.assertTrue(c.missing(task, of, 9))
                self.assertFalse(c.missing(task, of | {"met": True, "asked": one_run.ASKED}, 9))
            # one that failed before the runs asked what they ask now
            self.assertTrue(c.missing(task, refused | {"met": True}, 9))
            c.hosted = {"a.sty": "\\usepackage{h}"}
            self.assertTrue(c.missing(task, kept, 9))
            self.assertFalse(c.missing(task, kept | {"via": "\\usepackage{h}"}, 9))

    def test_the_programs_a_load_launches_are_told_for_each_shell(self):
        said = {"full": ["'ink' -V", "rm x"], "restricted": ["ink -V"], "none": []}
        line = lambda of: {"occurrences": [{"kind": "shell-escape", "key": k} for k in said[of]]}
        ask = lambda *_, more, **__: (line(more["shell_escape"]), "", 0)
        runner = mock.Mock(start=lambda *_: "x", setup={}, ask=ask)
        with mock.patch.object(programs, "allowed_by", lambda *_: frozenset({"ink"})):
            got = programs.launched(runner, None, "a.sty", "pdftex", 1)["programs"]
        self.assertEqual(got, {"run": ["ink", "rm"], "restricted": ["ink"], "asks": True, "allowed": False})
        self.assertEqual(programs.merged([{"programs": got}, {"programs": {"run": []}}])["run"], ["ink", "rm"])
        self.assertIsNone(programs.merged([{"programs": {"run": []}}]))
        entered = {"run": {"minted": {"run": ["ink"], "allowed": True}}}
        self.assertEqual(programs.merged([], [entered])["inside"], {"minted": ["ink"]})

    def test_a_program_run_inside_an_environment_is_kept_with_its_place(self):
        walk = inside.Inside.__new__(inside.Inside)
        walk.preamble, walk.runner, walk.tree, walk.found = "a\nb", None, None, {"run": {}}
        said = lambda key, line: {"kind": "shell-escape", "key": key, "expanded": {"file": "d.tex", "line": line}}
        with mock.patch.object(inside, "allowed_by", lambda *_: frozenset({"ink"})):
            place = mock.Mock(label="pic", lines=lambda: ["o", "x", "c"])
            walk.launched(place, [said("rm a", 3), said("ink -V", 5), said("rm b", 8)], "d.tex")
        self.assertEqual(walk.found["run"], {"pic": {"run": ["ink"], "allowed": True}})

    def test_each_program_of_a_line_is_named_and_allowed_as_tex_does_it(self):
        listed = frozenset({"kpsewhich", "ink"})
        for line, names, allowed in (
            ("kpsewhich a.cls", ["kpsewhich"], True),
            (" kpsewhich a.cls", ["kpsewhich"], True),
            ('kpsewhich "a b.cls"', ["kpsewhich"], True),
            ('kpsewhich "a;b|c"', ["kpsewhich"], True),
            ("cd x && ink -V", ["cd", "ink"], False),
            ("ink a | tee b", ["ink", "tee"], False),
            ("ink; rm a", ["ink", "rm"], False),
            ("ink & rm a", ["ink", "rm"], False),
            ("ink a\nrm b", ["ink", "rm"], False),
            ("A=1 ink a", ["ink"], False),
            ("ink a > out 2>&1", ["ink"], True),
            ("'ink' -V", ["ink"], False),
            ('"ink" -V', ["ink"], False),
            ("/usr/bin/ink -V", ["ink"], False),
            ("kpsewhich 'a.cls'", ["kpsewhich"], False),
            ('kpsewhich "a"x', ["kpsewhich"], False),
            ("ink \x02", ["ink", "?"], None),
            ("\x02 a", ["?", "?"], None),
            ("ink $(rm a)", ["ink", "rm", "?"], None),
            ('ink "a', ["?"], None),
        ):
            with self.subTest(line=line):
                got = programs.programs_of(line)
                self.assertEqual(sorted(set(got) - {"$"}), sorted(set(names)))
                self.assertEqual(programs.allows(line, listed), allowed)

    def test_a_sample_of_verdicts_is_compared_with_an_engine(self):
        page = lambda said: {"main": "a.sty", "own": {"a.sty": {"engines": {"pdflatex": said}}}}
        found = list(verdicts.verdicts({"a": page("ok"), "b": page("error: x"), "c": page("open: y")}))
        self.assertEqual([v[3] for v in found], [True, False])
        compared, differences = verdicts.compare(verdicts.sample(found, 9, 1), 60, lambda *_: (True, ""))
        self.assertEqual((compared, [v[0] for v, _ in differences]), (2, ["b"]))

    def test_a_file_that_fails_only_by_itself_counts_as_loading(self):
        ask = lambda tree, at, queries, engine, limit, more: ({"occurrences": []}, "", 0)
        runner = mock.Mock(written=lambda *_: "d.tex", ask=ask)
        said = {"pdftex": {"answer": "error", "error": "x"}, "xetex": {"answer": "open"}}
        got = one_run.by_a_document(runner, None, "a/b.sty", said, {}, 1)
        self.assertEqual(got, {"pdftex": {"answer": "ok"}, "xetex": {"answer": "open"}})

    def test_too_little_agreement_warns_and_does_not_fail(self):
        with tempfile.TemporaryDirectory() as tmp:
            at = Path(tmp, "pages.json")
            at.write_text("{}")
            found = (("a", "a.sty", "pdflatex", True, None), ("x", ""))
            out, err = io.StringIO(), io.StringIO()
            with mock.patch.object(verdicts, "compare", lambda *_: (2, [found])):
                with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
                    verdicts.main([str(at)])
        self.assertIn("1 of 2 verdicts agree", out.getvalue())
        self.assertIn("::warning::only 50%", err.getvalue())


class Stopped(unittest.TestCase):
    """What a load that ends in an error is said to be."""

    def said(self, errors, engine="pdftex", **engines):
        return {"errors": [[errors, "a.sty", 1]] if errors else [], "engine": engine,
                "said": {k: {"answer": v} for k, v in engines.items()}}  # fmt: skip

    def test_one_that_refuses_beside_an_engine_that_could_not_be_followed_is_not_settled(self):
        refused = "Package a Error: LuaTeX is required"
        unsettled, open_, error = package_pages.unsettled, schema.Answer.OPEN, schema.Answer.ERROR
        self.assertTrue(unsettled(self.said(refused, pdftex=error, luatex=open_)))
        self.assertFalse(unsettled(self.said(refused, pdftex=error, luatex=error)))
        self.assertFalse(unsettled(self.said(refused, pdftex=error, xetex=schema.Answer.LOADS, luatex=open_)))
        self.assertFalse(unsettled(self.said("Undefined control sequence \\x", pdftex=error, luatex=open_)))
        undefined = self.said("Undefined control sequence \\x", pdftex=error, luatex=open_)
        self.assertTrue(unsettled(undefined | {"tex": "error"}))
        self.assertFalse(unsettled(undefined | {"tex": "ok"}))
        self.assertFalse(unsettled(self.said("", pdftex=schema.Answer.LOADS, luatex=open_)))

    def test_a_refusal_of_the_package_itself_is_settled_where_tex_says_it_too(self):
        def stops(message, at="a.cls", loads=(), tex="error", luatex=schema.Answer.OPEN):
            record = self.said(message, pdftex=schema.Answer.ERROR, luatex=luatex)
            record |= {"errors": [[message, at, 1]], "files": ["tex/latex/a/a.cls"], "tex": tex}
            return not package_pages.unsettled(record | {"loads": [["package", n, "a.cls"] for n in loads]})

        journal = "Class Springer-SVJour Error: No valid journal specified in option list."
        self.assertTrue(stops(journal))
        self.assertTrue(stops("Package em Error: OT1 encoding not useable with em.sty.", loads=["fontenc"]))
        self.assertFalse(stops(journal, tex="ok"))
        self.assertFalse(stops(journal, tex=None))
        # another file raises it, or the message is that of another package
        self.assertFalse(stops("Package web Error: The web package is required for this package.", at="web.sty"))
        self.assertFalse(stops("Package etoolbox Error: Boolean '\\ifcbx:omiteditor' undefined.", loads=["etoolbox"]))
        for engine in (
            "Package a Error: This package requires Lua(HB)(La)TeX.",
            "Fatal Package fontspec Error: The fontspec package requires either XeTeX or (fontspec) LuaTeX.",
            "Package unicode-math Error: Cannot be run with pdftex!",
            "Package a Error: runs only with xelatex and lualatex!.",
        ):
            self.assertFalse(stops(engine), engine)
        self.assertFalse(stops("LaTeX Error: File `styles/joufonts.sty' not found."))
        self.assertFalse(stops("Undefined control sequence \\defversion"))

    def test_one_that_refuses_is_asked_in_the_engines_of_japanese_too(self):
        engines = one_run.engines_of
        ask = lambda engine: ({"occurrences": [], "diagnostics": []}, "", 0)
        refused = {"answer": schema.Answer.ERROR, "error": "LaTeX Error: This file needs format `pLaTeX2e'"}
        broken = {"answer": schema.Answer.ERROR, "error": "Undefined control sequence \\x"}
        failing = lambda engine: (None, "no", 0)
        self.assertIn("eptex", one_run.elsewhere(failing, ["xetex", "eptex"], refused))
        self.assertNotIn("eptex", one_run.elsewhere(failing, ["xetex", "eptex"], broken))

    def test_what_a_message_names_is_loaded_first(self):
        runner = argparse.Namespace(
            users={"hyperref.sty": 40, "datetime2.sty": 9, "here.sty": 1, "a.sty": 3},
            definers={"\\ProvidesDateTimeModule": {"datetime2.sty"}},
        )
        first = lambda path, message: loaders.preceded(runner, path, message)
        said = first("x/a.sty", "Package a Error: hyperref must be loaded here before a")
        self.assertIn("\\usepackage{hyperref}\n\\usepackage{a}\n", said)
        said = first("x/datetime2-bg.ldf", "Undefined control sequence \\ProvidesDateTimeModule")
        self.assertIn("\\usepackage{datetime2}\n\\makeatletter\n\\input{datetime2-bg.ldf}", said)
        self.assertIn("\\RequirePackage{hyperref}\n\\documentclass{a}", first("x/a.cls", "Class a Error: load hyperref"))
        # a message that is no refusal names nothing, nor does one that names the file itself
        self.assertIsNone(first("x/b.sty", "Missing number near hyperref"))
        self.assertIsNone(first("x/a.sty", "Package a Error: a is broken"))

    def test_a_file_that_only_initex_reads(self):
        def format_file(loads):
            at = lambda *_: "x"
            ask = lambda *_, more, **__: ({"occurrences": [] if loads[more["kernel"]] else [RAISED]}, "", 0)
            runner = argparse.Namespace(written=at, ask=ask)
            return loaders.format_file(runner, None, "tex/plain/a.tex", {}, 9)

        RAISED = {"kind": "message", "detail": "errmessage", "key": "no"}
        self.assertTrue(format_file({"none": True, "plain": False}))
        self.assertFalse(format_file({"none": True, "plain": True}))  # loads anywhere: no file of a format
        self.assertFalse(format_file({"none": False, "plain": False}))

    def test_a_run_asks_a_system_without_fonts(self):
        """No answer at all left aalok and focus undecided: fontspec's search for a missing font went on to the limit."""
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp).resolve()
            (out / "satex").write_text("")
            runner = running.Runner(out / "satex", out, work.Room(out, load=1e9))
            path = runner.env(argparse.Namespace(bin=out / "bin", clock="2026-03-01"))["PATH"]
            fonts = shutil.which("fc-list", path=path)
            self.assertEqual(subprocess.run([fonts, ":", "family"], capture_output=True, check=True).stdout, b"")

    def test_the_engine_of_the_release_says_the_same_or_not(self):
        with tempfile.TemporaryDirectory() as tmp:
            bin = Path(tmp, "bin")
            bin.mkdir()
            (bin / "pdflatex").write_text('#!/bin/sh\ncase "$(cat v.tex)" in *bad*) echo "! no" > v.log;; *) echo fine > v.log;; esac\n')
            (bin / "pdflatex").chmod(0o755)
            runner = argparse.Namespace(cache=Path(tmp), env=lambda tree: {"PATH": "/usr/bin:/bin"})
            tree_ = argparse.Namespace(bin=bin)
            says = lambda text, engine="pdftex": loaders.tex_says(runner, tree_, text, engine, "latex2e", 9)
            with mock.patch.object(loaders, "confined", lambda args, *writes: args):
                self.assertEqual((says("bad"), says("good"), says("good", "luatex")), ("error", "ok", None))
            with mock.patch.object(loaders.shutil, "which", lambda name, path=None: path and f"{path}/{name}"):
                self.assertIsNone(says("bad"))  # no sandbox, no run


class CheckPack(unittest.TestCase):
    def test_a_release_the_main_file_has_no_run_in_keeps_the_one_that_ran(self):
        """The newest release has a main file, `a.sty`, that 2019 does not have: 2019 keeps what `old.sty` says."""
        runs = {
            ("tex/latex/a/a.sty", 2020, "load"): load({}),
            ("tex/latex/a/old.sty", 2019, "load"): load({}),
            ("tex/latex/a/old.sty", 2020, "load"): load({}),
        }
        page = package_pages.package_page("a", runs, [2019, 2020], {})
        self.assertEqual((page["main"], page["works"], page["ran"]), ("a.sty", {"2019": "ok", "2020": "ok"}, [2019, 2020]))

    def checked(self, pages, was, errors={}):
        """`(exit message, printed, step summary, step outputs)` of the check of `pages` after a pack with `was`."""
        page = lambda works, revs: {"works": dict.fromkeys(works, "ok"), "revs": dict.fromkeys(revs, 1), "ran": []}
        with tempfile.TemporaryDirectory() as tmp:
            for folder, of in (("now", pages), ("was", was)):
                got = {
                    "pages": {name: page(*years) for name, years in of.items()},
                    "meta": {"schema": schema.SCHEMA, "releases": {"2019": {}, "2020": {}}},
                    "catalogue": pack.NO_CATALOGUE,
                    "timing": {"costs": {}},
                    "git": [],
                    "news": None,
                }
                got |= {k: {} for k in ("ctan", "open", "dates", "manuals", "containers")} | {"kernel": []}
                for name, error in errors.items():
                    got["pages"].setdefault(name, page((), ()))["why"] = {"2020": [error, ""]}
                    got["open"].setdefault("2020", {})[name] = {"load": pack.UNSETTLED}
                pack.pack(got, Path(tmp, folder))
            env = {"GITHUB_STEP_SUMMARY": f"{tmp}/summary", "GITHUB_OUTPUT": f"{tmp}/output"}
            said, failed = io.StringIO(), ""
            with mock.patch.dict(os.environ, env), contextlib.redirect_stdout(said):
                try:
                    pack.check(argparse.Namespace(folder=Path(tmp, "now"), was=Path(tmp, "was")))
                except SystemExit as why:
                    failed = str(why)
            read = lambda name: Path(tmp, name).read_text() if Path(tmp, name).exists() else ""
            return failed, said.getvalue(), read("summary"), read("output")

    def test_a_release_with_no_file_to_run_is_no_fault_and_says_so(self):
        both, one = ("2019", "2020"), ("2020",)
        kept = {"c": (both, both)}
        failed, said, summary, output = self.checked({"a": (one, one)} | kept, {"a": (both, both)} | kept)
        self.assertEqual((failed, output), ("", "whole=true\n"))
        self.assertIn("::notice::a: nothing to run in 2019", said)
        self.assertIn("nothing to run in 2019", summary)

    def test_a_lost_release_is_a_fault_and_the_pack_is_still_published(self):
        both, one = ("2019", "2020"), ("2020",)
        now = {"a": (one, both), "b": (one, both), "c": (both, both)}
        failed, said, summary, output = self.checked(now, {n: (both, both) for n in now})
        self.assertEqual((failed, output), ("2 faults", "whole=true\n"))
        self.assertIn("::error::b, release 2019: no finished run", said)
        self.assertIn("| a | 2019 | no finished run", summary)

    def lost_2020(self, was, said, *events, ran=18_260):
        """`(reasons, notes)` of a package whose page `was` had a result of 2020 and now has the error `said`. Its last run was
        on the day `ran` after 1970, and `events` are `(package, date)` of what TeX Live changed."""
        news = {"events": [{"at": "texlive", "name": name, "date": date} for name, date in events]}
        got = {"meta": {"releases": {"2019": {}, "2020": {}}}, "news": news, "open": {}}
        now = {"revs": {"2020": 1}, "ran": [2020], "why": {"2020": [said, "", "error"]}}
        faults, notes = pack.lost_releases(got, "a", now, ["2020"], was, pack.changed_since(got, ran))
        return [f.reason for f in faults], notes

    def test_an_error_that_is_as_it_was_is_no_lost_release(self):
        said = "Class a Error: a mode is asked for"
        reasons, notes = self.lost_2020({"works": {"2020": f"{said}, one of: x"}}, said)
        self.assertEqual(reasons, [])
        self.assertIn("a: 2020 ends with the error it had", notes[0])
        for before in ("ok", "Class a Error: another one"):
            reasons, _ = self.lost_2020({"works": {"2020": before}}, said)
            self.assertEqual(reasons, [f"its error is not settled: {said}"])

    def test_a_loaded_package_that_changed_since_says_why_a_release_is_lost(self):
        """`langsci` loads `authorindex`, whose style file TeX Live lost on 2026-12-31."""
        was = {"works": {"2020": "ok"}, "loads": [["package", "b", "a", "", "read"]]}
        said = "LaTeX Error: File `b.sty' not found."
        reasons, notes = self.lost_2020(was, said, ("b", "2020-01-01"))  # day 18262
        self.assertEqual(reasons, [])
        self.assertIn("since b changed", notes[0])
        for other in (("b", "2019-12-01"), ("c", "2020-01-01")):
            reasons, _ = self.lost_2020(was, said, other)
            self.assertEqual(len(reasons), 1, other)

    def test_what_was_not_settled_before_is_a_warning_with_counts(self):
        of = {"a": (("2020",), ("2020",))}
        errors = {
            "nexus": "Package unicode-math Error: Cannot be run with pdftex!",
            "jou": "LaTeX Error: File `styles/joufonts.sty' not found.",
            "bardi": "Package babel Error: You have used an old interface to call babel",
            "gb": "Undefined control sequence \\defversion",
            "hy": "Patterns can be loaded only by INITEX",
        }
        failed, said, summary, _ = self.checked(of, of, errors)
        self.assertEqual(failed, "")
        self.assertIn("::warning::5 packages not settled: 2 may be satex's own fault; ", said)
        for part in ("1 asks for another engine", "1 a file is missing", "1 a package or class refuses"):
            self.assertIn(part, said)
        self.assertIn("| gb | 2020 | may be satex's own fault | Undefined control sequence", summary)

    def test_a_release_that_is_newly_not_settled_is_a_fault(self):
        kept = {"c": (("2019", "2020"), ("2019", "2020"))}
        both = {"a": (("2019", "2020"), ("2019", "2020"))} | kept
        now = {"a": (("2019",), ("2019", "2020"))} | kept
        failed, _, summary, _ = self.checked(now, both, {})
        self.assertEqual(failed, "1 faults")

    def test_a_lost_page_is_listed_by_name_and_no_page_at_all_is_not_published(self):
        of = (("2020",), ("2020",))
        failed, said, _, output = self.checked({"a": of}, {"a": of, "b": of})
        self.assertEqual((failed, output), ("1 faults", "whole=true\n"))
        self.assertIn("::error::b, release 2020: had a page, has none", said)
        failed, said, _, output = self.checked({}, {"a": of})
        self.assertEqual(output, "")
        self.assertIn("pages: nothing has `works/2020` any more", said)

    def test_each_name_that_is_gone_while_its_source_is_the_same_is_named(self):
        def held(rev=1, man=True, engines=("pdflatex", "xelatex"), keys=("draw", "fill")):
            command = {"n": "\\a", "doc": "What it does."} if man else {"n": "\\a"}
            page = {"cmds": [command], "keys": [{"n": k, "kind": "code"} for k in keys], "revs": {"2020": rev}}
            page |= {"engines": dict.fromkeys(engines, "ok"), "dates": {"2020": "2020-01-01"}}
            got = {"pages": {"p": page}, "ctan": {}, "git": [], "manuals": {}, "catalogue": pack.NO_CATALOGUE}
            return got | {"news": None, "kernel": [], "dates": {}, "meta": {"releases": {"2020": {}}}}

        self.assertEqual(gone.compared(held(), held()), {})
        self.assertEqual(gone.compared(held(), held(man=False)), {"pages: cmds": ["p \\a/doc"]})
        self.assertEqual(gone.compared(held(), held(keys=("draw",))), {"pages: keys": ["p fill"]})
        self.assertEqual(gone.compared(held(), held(engines=("pdflatex",))), {"pages: engines": ["p xelatex"]})
        # one that another page has now has moved
        moved = held(keys=("draw",))
        moved["pages"]["q"] = {"keys": [{"n": "fill", "kind": "code"}], "revs": {"2020": 1}}
        self.assertEqual(gone.compared(held(), moved), {})
        self.assertEqual(gone.compared(held(), held(keys=())), {"pages: keys": ["p draw", "p fill"]})
        # the package is another one now
        self.assertEqual(gone.compared(held(), held(rev=2, man=False, keys=())), {})
        self.assertEqual(gone.vanished(held(), held(rev=2, man=False)), [])
        self.assertEqual(gone.vanished(held(), held(man=False)), [("pages", "cmds/doc")])
        # git's two packages may lose a field by being right: the step that gives it still does where TeX Live has it
        def with_git(pages, git):
            return pages | {"git": [{"name": "o/r", "page": git["pages"]["p"]}]}

        self.assertEqual(gone.vanished(with_git(held(), held()), with_git(held(), held(man=False))), [])
        lost = gone.vanished(with_git(held(), held()), with_git(held(man=False), held(man=False)))
        self.assertEqual(lost, [("pages", "cmds/doc"), ("git", "cmds/doc")])

    def test_a_cut_off_pack_names_its_file(self):
        with tempfile.TemporaryDirectory() as tmp:
            Path(tmp, "meta.json").write_text(json.dumps({"schema": schema.SCHEMA}))
            Path(tmp, "rest.json.xz").write_bytes(lzma.compress(b"{}")[:10])
            with self.assertRaisesRegex(RuntimeError, "rest.json.xz: damaged"):
                pack.unpack(tmp)

    def test_a_first_pack_without_anything_is_not_published(self):
        with tempfile.TemporaryDirectory() as tmp:
            got = {"pages": {}, "ctan": {}, "open": {}, "dates": {}, "manuals": {}, "containers": {}, "git": []}
            got |= {"kernel": [], "news": None, "catalogue": pack.NO_CATALOGUE, "timing": {"costs": {}}}
            pack.pack(got | {"meta": {"schema": schema.SCHEMA, "releases": {"2020": {}}}}, Path(tmp, "now"))
            args = argparse.Namespace(folder=Path(tmp, "now"), was=Path(tmp, "no"))
            with contextlib.redirect_stdout(io.StringIO()) as said, self.assertRaises(SystemExit):
                pack.check(args)
            self.assertIn("no manuals at all", said.getvalue())


if __name__ == "__main__":
    unittest.main()
