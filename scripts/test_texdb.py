"""python3 -m unittest discover -s scripts -p 'test_texdb.py'"""

import gzip, io, json, tarfile, tempfile, unittest
from pathlib import Path
from unittest import mock

import texdb, tlpdb_site
from test_tlpdb_site import entry, lists

OWN = {"tex/latex/a/a.sty"}


def load(defs, others=(), errors=(), **more):
    """A kept load of a.sty that defines `{name: how it is called}`."""
    return {"kernel": "2020-10-01", "files": ["tex/latex/a/a.sty"], "defs": {n: {"tag": "macro", "f": 0, "l": 1, "effective": u, "certain": True} for n, u in defs.items()},
            "redefines": [], "others": list(others), "effects": [], "ident": {"a": "2020/01/02 v1"}, "errors": [[e, "a.sty"] for e in errors],
            "loads": [], "catcodes": [], "tagging": {"a.sty": "compatible"}, "s": 1.0, "key": "k", "satex": "x", **more}


def lint(seconds, *findings):
    return {"kernel": "2020-10-01", "s": seconds, "stats": {"steps": 10, "cpu": seconds, "exhausted": False, "stopped": None}, "lint": list(findings)}


class Runs(unittest.TestCase):
    def export(self, runs, packages=("a",), index=None, years=(2019, 2020)):
        """The pages of kept `{(package, year, stage): record}`."""
        with tempfile.TemporaryDirectory() as tmp:
            old = [entry(n) for n in packages]
            lists(tmp, [(str(y), old) for y in years])
            Path(tmp, "sat").mkdir()
            for (package, year, stage), record in runs.items():
                at = texdb.kept_at(Path(tmp, "sat"), year, package, f"tex/latex/{package}/{package}.sty", stage)
                at.parent.mkdir(parents=True, exist_ok=True)
                at.write_bytes(gzip.compress(json.dumps(record).encode()))
            if index:
                Path(tmp, "sat/exports-2020.json.gz").write_bytes(gzip.compress(json.dumps(index).encode()))
            for year in years:
                Path(tmp, f"sat/kernel-{year}.json").write_text(json.dumps(["\\par"]))
            files = tlpdb_site.write(tmp, Path(tmp, "out"), sat=Path(tmp, "sat"))
        return {n: json.loads(d) for n, d in files.items()}

    def test_broken_commands(self):
        files = self.export({("a", 2019, "load"): load({"\\kept": "\\kept{1}", "\\gone": "\\gone", "\\moved": "\\moved", "\\par": "\\par", "\\args": "\\args{1}", "\\in@side": "\\in@side"}),
                             ("a", 2020, "load"): load({"\\kept": "\\kept{1}", "\\args": "\\args[x]{1}", "\\fresh": "\\fresh"}, others=["\\moved"])})
        self.assertEqual(files["p/a.json"]["tls"], {"2019": {"to": 2020, "gone": ["\\gone"], "new": ["\\fresh"], "sig": [["\\args", "\\args{1}", "\\args[x]{1}"]]}})
        self.assertEqual(files["p/a.json"]["works"], {"2019": "ok", "2020": "ok"})
        broken, = files["index.json"]["stats"]["sat"]["broken"]
        self.assertEqual(broken, {"from": 2019, "to": 2020, "gone": 1, "sig": 1, "added": 1, "packages": 1, "lost": 1, "altered": 0, "grew": 0, "top": [["a", 2]]})

    def test_a_run_that_says_too_little_breaks_nothing(self):
        old, new = load({"\\x": "\\x"}), load({})
        for bad in ({"errors": [["stop", "a.sty"]]}, {"unexplained": 3}, {"failed": "stopped after 9 s"}):
            self.assertIsNone(texdb.compared(old, new | bad, set()))
        self.assertEqual(texdb.compared(load({"\\x": "\\x{1}…"}), load({"\\x": "\\x[1]"}), set())["sig"], [])  # … is not known

    def test_findings_and_times(self):
        findings = [["warning", "real", "correctness", "a.sty", 3, "m", "n"], ["warning", "unread-document", "precision", "a.sty", 3, "m", "n"],
                    ["warning", "package-call-error", "correctness", "a.sty", 3, "`\\x` called on unknown arguments raises: Oops", "\\x"], ["info", "hint", "style", "a.sty", 3, "m", "n"]]
        runs = {(n, 2020, "load"): load({"\\x": "\\x"}) | {"files": [f"tex/latex/{n}/{n}.sty"]} for n in "abc"}
        runs |= {("a", 2020, "lint"): lint(4, *findings), ("b", 2020, "lint"): lint(2), ("c", 2020, "lint"): lint(1)}
        files = self.export(runs, "abcd")
        sat = files["index.json"]["stats"]["sat"]
        self.assertEqual((sat["cover"], sat["linted"], sat["rules"], sat["severity"]), ([3, 4], 3, [["real", 1, 1]], {"warning": 1}))
        self.assertEqual([files[f"p/{n}.json"]["run"]["rel"] for n in "abc"], [2, 1, 0.5])
        self.assertEqual(sum(n for _, n in sat["times"]["hist"]), 3)
        self.assertEqual(files["p/a.json"]["cmds"][0]["raises"], "Oops")
        self.assertNotIn("p/d.json", files)
        self.assertEqual({r[0]: r[9] for r in files["index.json"]["packages"] if len(r) > 9}, {"a": [1, 1, 0, 200, 4000], "b": [1, 0, 0, 100, 2000], "c": [1, 0, 0, 50, 1000]})

    def test_versions_clashes_and_engines(self):
        needs = {"asserts": [["format", "LaTeX2e", "2021/01/01"], ["package", "b", "2019/01/01"]], "loads": [["package", "b", "a", "2020/05/05 v2", "read", 1]],
                 "docs": {"x": ["user", "Does x."], "lost": ["user", ""], "code": ["code", ""], "hook": ["user", ""]}, "inside": {"\\hook": True}}
        files = self.export({("a", 2020, "load"): load({"\\x": "\\x"}, **needs), ("a", 2020, "xetex"): load({}, errors=["only pdfTeX"]), ("a", 2020, "luatex"): load({}),
                             ("b", 2020, "load"): load({"\\x": "\\x"}) | {"files": ["tex/latex/b/b.sty"]}}, "ab",
                            {"loads": {"a.sty": 5}, "defines": {"x": ["a.sty", "b.sty"], "y": ["a.sty"]}})
        page, sat = files["p/a.json"], files["index.json"]["stats"]["sat"]
        self.assertEqual([(a["what"], a["ok"]) for a in page["asserts"]], [("LaTeX2e", False), ("b", True)])
        self.assertEqual(sat["versions"], [1, 1])
        self.assertEqual(sat["clash"], [1, 2])
        self.assertEqual(sat["undefined"], [1, 1])
        self.assertEqual(page["yours"], ["\\hook"])
        self.assertEqual({i["k"] for i in page["issues"]}, {"version", "undefined", "clash"})
        self.assertEqual(page["engines"], {"pdflatex": "ok", "xelatex": "fails: only pdfTeX", "lualatex": "ok"})
        self.assertEqual(sat["engines"], {"pdflatex": [1, 0], "xelatex": [0, 1], "lualatex": [1, 0]})
        self.assertNotIn("engines", files["p/b.json"])  # one engine tried says nothing of the others
        listed = files["lists.json"]
        self.assertEqual(listed["engines"], {"pdflatex": {"ok": [0], "fails": []}, "xelatex": {"ok": [], "fails": [0]}, "lualatex": {"ok": [0], "fails": []}})
        self.assertEqual((listed["versions"], listed["undefined"], listed["clash"], listed["tagging"], listed["folders"]), ([0], [0], [0, 1], {"compatible": [0]}, {"latex": [0, 1]}))
        self.assertEqual({(row, kind) for row, kind, _ in files["issues.json"]}, {(0, "version"), (0, "undefined"), (0, "clash"), (1, "clash")})
        self.assertEqual(files["names.json"]["\\x"], [0, 1])

    def test_a_pack_gives_the_same_pages(self):
        with tempfile.TemporaryDirectory() as tmp:
            tlpdb_lists = Path(tmp, "lists")
            tlpdb_lists.mkdir()
            Path(tlpdb_lists, "2020.tlpdb").write_text("name a\ncategory Package\nrevision 1\nrunfiles size=1\n texmf-dist/tex/latex/a/a.sty\n\n")
            sat = Path(tmp, "sat")
            for folder, name, record in (("raw/a", "tex~latex~a~a.sty.2020.load", load({"\\x": "\\x"})),
                                         ("ctan/only", "only.sty.2020.load", load({"\\y": "\\y{1}"}) | {"files": ["only.sty"], "at": ["only.sty", "2020", "load"]})):
                Path(sat, folder).mkdir(parents=True)
                Path(sat, folder, name + ".json.gz").write_bytes(gzip.compress(json.dumps(record | {"key": "k", "satex": "s"}).encode()))
            Path(sat, "ctan.json.gz").write_bytes(gzip.compress(json.dumps({"only": {"topics": ["maths"], "license": "lppl", "ctan": {"path": "/macros/latex/contrib/only"},
                "descriptions": [{"language": None, "text": "<p>Superseded by <ref refid='newer'>newer</ref>.</p>"}], "documentation": [{"href": "ctan:/macros/latex/contrib/only/README.md"}]}}).encode()))
            releases = {2020: tlpdb_site.read(Path(tlpdb_lists, "2020.tlpdb"))}
            texdb.pack(texdb.gathered(sat, releases), Path(tmp, "packed"))
            texdb.pack(texdb.gathered(sat, releases), Path(tmp, "again"))
            self.assertEqual([p.read_bytes() for p in sorted(Path(tmp, "packed").iterdir())], [p.read_bytes() for p in sorted(Path(tmp, "again").iterdir())])
            ctan = [{"key": "only", "name": "only", "caption": "Only on CTAN"}, {"key": "newer", "name": "newer"}]
            made = [tlpdb_site.write(tlpdb_lists, Path(tmp, out), ctan=ctan, sat=Path(tmp, at)) for out, at in (("o1", "sat"), ("o2", "packed"))]
            self.assertEqual(*made)
            page, row = json.loads(made[0]["p/only.json"]), json.loads(made[0]["index.json"])["packages"][2]
            self.assertEqual((page["cmds"][0]["n"], row[0], row[7], row[9][0]), ("\\y", "only", tlpdb_site.ONLY, 1))
            detail = json.loads(made[0][f"d-{tlpdb_site.shard('only')}.json"])["only"]
            self.assertEqual((detail["instead"], detail["readme"], detail["ctan"]), ("newer", "README.md", "/macros/latex/contrib/only"))

    def test_a_repository_names_its_place(self):
        shards = [{} for _ in range(tlpdb_site.SHARDS)]
        shards[3]["r"] = {"contact": {"repository": "https://github.com/o/r"}, "ship": {"texlive": {"name": "r"}}, "ctan": "/macros/r"}
        index = {"sources": ["texlive", "ctan"], "packages": [], "short": [], "years": [2020]}
        entry = {"name": "o/r", "url": "https://github.com/o/r", "size": 1, "releases": [{"tag": "v1", "commit": "a" * 40}], "readme": "https://github.com/o/r/blob/x/README.md", "page": None, "styles": []}
        texdb.git_pages([entry], index, shards, 0)
        d = shards[tlpdb_site.shard("o/r")]["o/r"]
        self.assertEqual((d["same"], d["ship"], d["ctan"], index["packages"][0][7]), ("r", {"texlive": {"name": "r"}}, "/macros/r", tlpdb_site.GIT))

    def test_the_copy_in_the_repository(self):
        with tempfile.TemporaryDirectory() as tmp:
            self.assertIsNone(texdb.first_with_results(Path(tmp, "none")))
            Path(tmp, "copy").mkdir()
            Path(tmp, "copy/rest.json.xz").write_bytes(b"")
            self.assertEqual(texdb.first_with_results(Path(tmp, "none"), Path(tmp, "copy")), Path(tmp, "copy"))

    def test_what_a_package_asks_for(self):
        texts = {"h.sty": "\\@ifundefined{hyper@@anchor}{%\n\\PackageError{h}{x}\\@ehc}\n% \\@ifpackageloaded{no}\n\\@ifpackageloaded{far}{}{}\n\\@ifclassloaded{memoir}{}{}\\ifx\\one\\undefined\\ifx\\two\\three\\renewcommand*{\\four}{}"}
        self.assertEqual(texdb.tested(texts, ("h.sty", 2)), ["hyper@@anchor", "far.sty", "four", "memoir.cls", "one"])
        self.assertEqual(texdb.makers(["hyper@@anchor", "four"], {"a.sty": "\\def\\hyper@@anchor#1{}", "b.sty": "\\let\\hyper@@anchorx\\x\\newcommand*{\\four}", "c.sty": "\\gdef\\four{}"}, {"c.sty": 2}),
                         {"hyper@@anchor": ["a.sty"], "four": ["c.sty", "b.sty"]})

    def test_what_stood_before_is_not_loaded_by_the_package(self):
        row = lambda name, depth: ["package", name, "", "", "read", depth]
        self.assertEqual(texdb.without([row("article", 0), row("hyperref", 0), row("url", 1), row("a", 0), row("b", 1)], ["hyperref.sty"]), [row("article", 0), row("a", 0), row("b", 1)])

    def test_a_finding_that_may_not_hold_does_not_count(self):
        of = lambda end: texdb.counted(["warning", "x", "correctness", "a.sty", 1, "Extra }" + end])
        self.assertEqual([of(e) for e in ("", " (see \\x)", " (on a path the run could not decide: TeX may raise it)", " (holds if \\x (a.sty:3) holds)", " (may follow from a gap: check that first)")],
                         [True, True, False, False, False])

    def test_how_sure_an_error_is(self):
        rows = lambda *severities: [{"code": "raised-error", "severity": s} for s in severities]
        self.assertEqual([texdb.certainty(r) for r in (rows("warning", "error"), rows("info", "warning"), rows("info"), [], None)], ["error", "warning", "info", "error", "error"])

    def settled(self, works, text="\\@ifundefined{b@c}{\\PackageError{a}{no}{}}{}"):
        """What [`texdb.settle`] says of a.sty, which tests for `\\b@c` of b.sty, where `works(engine, settings)` is
        None for a run that was cut off, else its error messages."""
        said = lambda messages: {"occurrences": [{"kind": "message", "detail": "errmessage", "key": m, "file": "a.sty", "line": 1} for m in messages], "files": [{"path": "a.sty"}]}
        with tempfile.TemporaryDirectory() as tmp:
            at = Path(tmp, "tex/latex/a/a.sty")
            at.parent.mkdir(parents=True)
            at.write_text(text)
            (at.parent / "c.sty").write_text("\\input c.code.tex")
            (at.parent / "c.code.tex").write_text("\\newcommand{\\cc}{}")
            (at.parent / "b.sty").write_text("\\def\\b@c{}")
            runner = mock.Mock(setup={}, ask=lambda t, f, q, engine, limit, more: (None if (g := works(engine, more)) is None else said(g), "", 1))
            runner.run = lambda *_: ([{"code": "undefined-control-sequence", "name": "\\cc", "severity": "error"}], "", 1)
            runner.texts = lambda t: {p.name: p.read_text() for p in at.parent.iterdir()}
            with mock.patch.object(texdb, "load_counts", lambda *_: {"loads": {}}):
                return texdb.settle(runner, mock.Mock(dist=Path(tmp)), "tex/latex/a/a.sty", {"tex/latex/a/a.sty"}, said(works("pdftex", {})), [], 90)[1:]

    def test_an_error_counts_when_nothing_else_helps(self):
        self.assertEqual(self.settled(lambda e, m: [] if e == "luatex" else ["no"]), ("luatex", {"tried": 90, "only": "luatex", "engines": ["luatex"], "rejected": "no"}))
        self.assertEqual(self.settled(lambda e, m: [] if e != "pdftex" else ["no"])[1]["engines"], ["luatex", "xetex"])
        self.assertEqual(self.settled(lambda e, m: [] if e != "pdftex" or "shell_escape" in m else ["no"])[1], {"tried": 90, "shell": True})
        self.assertEqual(self.settled(lambda e, m: [] if m.get("load.expect") == ["b"] else ["no"]), ("pdftex", {"tried": 90, "needs": ["b.sty"]}))
        self.assertEqual(self.settled(lambda e, m: [] if m.get("load.expect") == ["c"] else ["Undefined control sequence \\cc"], "")[1], {"tried": 90, "needs": ["c.sty"]})
        self.assertEqual(self.settled(lambda e, m: [] if "shell_escape" in m else ["no"]), ("pdftex", {"tried": 90, "shell": True}))
        self.assertEqual(self.settled(lambda e, m: ["no"]), ("pdftex", {"tried": 90}))
        # one cut off, or one that shows a value satex does not know, leaves it open
        self.assertEqual(self.settled(lambda e, m: None if e == "xetex" else ["no"]), ("pdftex", {"tried": 90, "open": True}))
        self.assertEqual(self.settled(lambda e, m: ["\x02unknown" if e == "luatex" else "no"])[1]["open"], True)

    def test_a_name_counts_as_redefined_when_its_meaning_differs(self):
        said = lambda name, body, path: {"name": name, "tag": "macro", "args": "", "body": body, "path": f"/d/{path}"}
        after = [said("\\new", "2", "a.sty"), said("\\back", "1", "a.sty"), said("\\provided", "1", "latex.ltx"), {"name": "\\csname", "path": "/d/latex.ltx"}]
        before = {n: [texdb.meaning(said(n, "1", "latex.ltx"))] for n in ("\\new", "\\back", "\\provided")}
        names = ["\\new", "\\back", "\\provided", "\\csname"]
        runner = mock.Mock(ask=lambda *a, **k: ({"explain": after}, "", 1), meanings=lambda *a: before, setup={})
        # \\x was set in a group, \\seen was explained before
        record = {"engine": "pdftex", "redefines": [*names, "\\in@ner"], "defs": {n: {} for n in (*names, "\\x")} | {"\\seen": {"tag": "macro"}}, "others": []}
        self.assertIsNone(texdb.confirm(runner, mock.Mock(dist=Path("/d")), "a.sty", {"a.sty"}, record))
        self.assertEqual((record["redefines"], list(record["defs"]), record["others"]), (["\\new"], ["\\new", "\\seen"], sorted(names[1:])))

    def test_a_command_of_another_encoding_is_the_same(self):
        of = lambda body: texdb.meaning({"name": "\\ae", "arity": 0, "body": body})
        self.assertEqual(of("\\T1-cmd \\ae \\T1\\ae "), of("\\PU-cmd \\ae \\PU\\ae "))
        self.assertEqual(of("\\T1-cmd \\`\\T1\\` "), of("\\?-cmd \\`\\?\\` "))
        self.assertNotEqual(of("\\T1-cmd \\ae \\T1\\ae "), of("\\char 26"))

    def test_a_name_the_package_only_tests_is_the_users(self):
        self.assertEqual(texdb.yours(["\\hook", "\\run", "\\none", "\\ho"], ["\\ifx\\hook\\@undefined\\else\\hook\\fi \\run % \\none"]), {"\\hook": True, "\\run": False})

    def test_loads_behind_an_option_or_a_condition(self):
        self.assertEqual(texdb.conditions(r"""\RequirePackage{a,b}[2020/01/01] \DeclareOption{two}{\RequirePackage{c}} \ifx\x\y\RequirePackage{d}\fi
            \newif\if@t \DeclareOption{t}{\@ttrue} \ProcessOptions \if@t\RequirePackage{e}\fi \ifthenelse{x}{y}{} \LoadClass{f} table .code ={\AddToHook{x}{\RequirePackage{g}}}
            \ifpdf\RequirePackage{b}\fi \DeclareOption{three}{\RequirePackage{c}}"""),
            {"a.sty": None, "b.sty": None, "c.sty": "three, two", "d.sty": r"\ifx\x\y", "e.sty": "t", "f.cls": None, "g.sty": "table"})

    def test_names_a_package_had_all_along_are_no_change(self):
        t = {"gone": ["\\hook", "\\left", "\\old"], "sig": [], "new": ["\\enc", "\\real", "\\sometrue", "\\theHx"]}
        was = {"a.sty": {"\\left", "\\hook", "\\old"}, "enc.def": {"\\enc"}}
        now = {"a.sty": {"\\real", "\\hook", "\\ifsome"}, "enc.def": {"\\enc"}, "a-v1.sty": {"\\old"}}
        # `\\enc` is in a file only the newer run read, `\\hook` waits in the newer one, `\\old` is in a file no plain load reads
        got = texdb.told(t, {"files": ["tex/latex/a/a.sty"], "loads": [["package", "enc.def"]]}, was, now)
        self.assertEqual(got, {"gone": ["\\left", "\\old"], "sig": [], "new": ["\\real", "\\sometrue"], "had": [1, 2]})

    def test_the_packages_that_do_not_load_are_named_with_the_reason(self):
        fails = {"errors": ["no\n good"]}
        runs = {(n, y, "load"): load({}, **({} if n == "a" else fails | ({"tried": 90} if n == "b" else {"open": True}))) | {"files": [f"tex/latex/{n}/{n}.sty"]} for n in "abc" for y in (2019, 2020)}
        with mock.patch.object(texdb, "COMMON", 2):
            files = self.export(runs, "abc")
        got, behind = files["index.json"]["stats"]["sat"]["common"]["loads"], files["lists.json"]["common"]
        self.assertEqual(got["names"], [["b", {"2019": ["bad", "no good", ""], "2020": ["bad", "no good", ""]}]])
        names = [r[0] for r in files["index.json"]["packages"]]
        for y in ("2019", "2020"):
            self.assertEqual({n for n, of in got["names"] if y in of}, {names[i] for i in behind["bad"].get(y, [])})
        self.assertNotIn("why", files["p/b.json"])
        self.assertEqual([texdb.takes(t) for t in ({"shell": True}, {"only": "luatex", "engines": ["luatex", "xetex"]}, {"only": "eptex"}, {"needs": ["hyperref.sty"]}, {})],
                         ["needs -shell-escape", "LuaTeX or XeTeX only", "pTeX only", "needs hyperref first", ""])

    def test_the_rows_behind_the_changes_add_up_to_them(self):
        one = lambda n, y, names: load({x: x for x in names}) | {"files": [f"tex/latex/{n}/{n}.sty"]}
        runs = {("a", 2018, "load"): one("a", 2018, ["\\x", "\\y"]), ("a", 2019, "load"): one("a", 2019, ["\\x"]), ("a", 2020, "load"): one("a", 2020, ["\\x", "\\z"]),
                ("b", 2018, "load"): one("b", 2018, ["\\x"]), ("b", 2019, "load"): one("b", 2019, ["\\x"]), ("b", 2020, "load"): one("b", 2020, ["\\x"])}
        with mock.patch.object(texdb, "COMMON", 2):
            got = self.export(runs, "ab", years=(2018, 2019, 2020))["index.json"]["stats"]["sat"]["common"]["changes"]
        self.assertEqual(got["rows"], [["a", 2018, 2019, 1, 0, 0], ["a", 2019, 2020, 0, 0, 1]])
        for p in got["pairs"]:
            self.assertEqual([p["gone"], p["added"]], [sum(r[i] for r in got["rows"] if r[1] == p["from"]) for i in (3, 5)])

    def test_what_looks_like_an_open_condition_and_is_none(self):
        for text in (r"\newif\ifq \DeclareOption{o}{\qtrue}\ProcessOptions \RequirePackage{a}\ifq b\fi\fi", r"\def\after#1\fi{\fi#1} \RequirePackage{a} \ifx\x\y\fi",
                     r"\let\ifz\iftrue \RequirePackage{a}", r"\ifdef\x{b}{c} \RequirePackage{a} \ifpdf\fi", r"\def\x{\ifpdf} \RequirePackage{a} \fi",
                     r"\def\load{\RequirePackage{a}} \load", r"\@ifpackageloaded{a}{}{\RequirePackage{a}}",
                     r"\g@newif\ifb \RequirePackage{a} \fi", r"\ifx\ifb\relax\else\newif\ifb\fi \RequirePackage{a} \ifpdf\fi", r"\ifdefined\RequirePackage\RequirePackage{a}\fi",
                     r"\newif\ift \DeclareOption{t}{\ttrue} \ift\RequirePackage[t]{a}\else\RequirePackage{a}\fi"):
            self.assertEqual(texdb.conditions(text), {"a.sty": None}, text)

    def test_the_condition_of_a_load_is_named(self):
        for text, how in ((r"\newcommand{\more}[1][x]{\RequirePackage{a}}", r"\more"), (r"\NewTblrLibrary{b}{\RequirePackage{a}}", r"\NewTblrLibrary{b}"),
                          (r"\ifx\csname b\endcsname\relax\RequirePackage{a}\fi", r"\ifx\csname b\endcsname\relax"),
                          (r"\ifpdf\else\RequirePackage{a}\fi", r"\ifpdf \else"), (r"\ifpdf\RequirePackage{a}\else\RequirePackage[x]{a}\fi", None),
                          (r"\ifnum\x>3 \ifpdf\RequirePackage{a}\else\RequirePackage[x]{a}\fi\fi", r"\ifnum\x>3"),
                          (r"\IfFileExists{b.sty}{\RequirePackage{b}}{\RequirePackage{a}}", r"\IfFileExists{b.sty} \else"),
                          (r"\@ifpackagelater{b}{2020/01/01}{}{\RequirePackage{a}}", r"\@ifpackagelater{b}{2020/01/01} \else"),
                          (r"\newif\ift \ttrue \DeclareOption{t}{\ttrue} \ift\RequirePackage{a}\fi", r"\ift"),
                          (r"\newif\ift \DeclareOption{t}{\ttrue} \ift\else\RequirePackage{a}\fi", r"\ift \else")):
            self.assertEqual(texdb.conditions(text)["a.sty"], how, text)

    def test_a_full_disk_makes_the_collection_wait(self):
        free = iter([1, 1, texdb.FREE])
        with mock.patch.object(texdb.shutil, "disk_usage", lambda _: mock.Mock(free=next(free))), mock.patch("builtins.print") as said:
            texdb.room(".", wait=0)
        self.assertEqual([c.args[0][9:] for c in said.call_args_list], ["the disk is nearly full, waiting", "the disk has room again"])

    def test_only_findings_on_the_package_are_published(self):
        row = lambda rule, severity="warning", category="correctness": [severity, rule, category, "a.sty", 3, "text"]
        shown = lambda **l: [x[1] for x in self.export({("a", 2020, "load"): load({}, **l), ("a", 2020, "lint"): lint(1, row("write-without-open"), row("raised-error", "error"), row("undefined-control-sequence", "error"),
                                                        row("unread-document", category="precision"), row("new-redefines", "error"), row("group-local-definition", category="style"), row("expl3-type", category="style"),
                                                        row("unguarded-recursion")[:5] + ["\\x names itself. Nothing expands it, so this is read off the text"])})["p/a.json"].get("lint", [])]
        self.assertEqual(shown(), ["write-without-open"])
        # not settled: no word on the error; settled: it is the package's
        self.assertEqual(shown(errors=["no"]), ["write-without-open"])
        self.assertEqual(shown(errors=["no"], tried=90), ["write-without-open", "raised-error", "undefined-control-sequence"])

    def test_a_package_that_refuses_is_not_broken(self):
        wants = lambda text, **more: self.export({("a", 2020, "load"): load({}, errors=[text], tried=90, **more)})["p/a.json"]
        page = wants("Package a Error: Document must be compiled\n(a)  using atex.\n\nSee the a package documentation for explanation.")
        self.assertEqual((page.get("works"), page["says"]), (None, {"2020": "Package a Error: Document must be compiled (a) using atex."}))
        self.assertEqual(wants("*** (cannot \\read from terminal in nonstop modes)")["says"], {"2020": "it asks the user for an answer"})
        page = wants("Undefined control sequence \\x")
        self.assertEqual((page["works"], page.get("says")), ({"2020": "Undefined control sequence \\x"}, None))

    def test_the_engine_has_the_last_word(self):
        self.assertTrue(texdb.unsettled({"errors": [], "maybe": "no", "tried": 90}))
        with tempfile.TemporaryDirectory() as tmp:
            lists(tmp, (("2019", [entry("a")]), ("2020", [entry("a")])))
            for y in (2019, 2020):
                at = texdb.kept_at(Path(tmp, "sat"), y, "a", "tex/latex/a/a.sty", "load")
                at.parent.mkdir(parents=True, exist_ok=True)
                at.write_bytes(gzip.compress(json.dumps(load({})).encode()))
            Path(tmp, "sat/engine.json").write_text(json.dumps({"2019": {"a.sty": ["pdflatex", "Undefined control sequence."]}, "2020": {"a.sty": ["lualatex", "no"], "b.sty": ["pdflatex", "no"]}}))
            files = tlpdb_site.write(tmp, Path(tmp, "out"), sat=Path(tmp, "sat"))
        self.assertEqual(json.loads(files["p/a.json"])["works"], {"2020": "ok"})

    def test_an_error_where_a_number_was_undecided_is_doubtful(self):
        self.assertEqual(texdb.raised({"occurrences": [{"kind": "message", "detail": d, "key": d, "file": "a.sty"} for d in ("stream 16", "tex_errmessage:D")]}), [("tex_errmessage:D", "a.sty", 0)])
        run = lambda line: {"occurrences": [{"kind": "message", "detail": "errmessage", "key": "Missing number", "file": "a.sty", "line": 7}],
                            "diagnostics": [{"code": "undecided-number", "message": "not known", "file": "a.sty", "line": line}]}
        self.assertEqual([texdb.doubtful(run(7)), texdb.doubtful(run(8))], ["not known", None])

    def test_errors_of_older_runs_say_nothing(self):
        self.assertTrue(texdb.unsettled({"errors": [["no", "a.sty"]]}))
        self.assertFalse(texdb.unsettled({"errors": [["no", "a.sty"]], "tried": 90}))
        self.assertTrue(texdb.again({"errors": [["no", "a.sty"]], "tried": 90, "satex": "1"}, "2", 90))
        self.assertFalse(texdb.again({"errors": [["no", "a.sty"]], "tried": 90, "satex": "2"}, "2", 90))

    def test_every_year_counts_the_packages_run_in_it(self):
        fails = {"errors": [["stop", "a.sty"]], "tried": 90}
        named = lambda n, **more: load({}, **more) | {"files": [f"tex/latex/{n}/{n}.sty"]}
        files = self.export({("a", 2019, "load"): named("a"), ("a", 2020, "load"): named("a") | fails, ("b", 2019, "load"): named("b"), ("b", 2020, "load"): named("b"),
                             ("c", 2020, "load"): named("c") | fails | {"open": True}}, "abc")
        self.assertEqual(files["index.json"]["stats"]["sat"]["releases"], [{"ok": 2, "bad": 0, "packages": 2}, {"ok": 1, "bad": 1, "packages": 3}])
        self.assertEqual(files["lists.json"]["bad"], {"2019": [], "2020": [0]})

    def test_plots_over_releases_stand_on_the_same_packages(self):
        t = lambda to, **more: {"to": to, "gone": [], "sig": [], "new": []} | more
        page = lambda ran, works, tls: {"ran": ran, "works": works, "tls": tls}
        three = page([2019, 2022, 2025], {"2019": "ok", "2022": "ok", "2025": "ok"}, {"2019": t(2022, new=["\\n"]), "2022": t(2025, gone=["\\g"], new=["\\n"])})
        waits = page([2019, 2022, 2025], {"2019": "stop", "2022": "ok"}, {"2019": t(2022)})
        young = page([2022, 2025], {"2022": "ok", "2025": "ok"}, {"2022": t(2025)})
        pages = {"a": three, "b": three, "waits": waits, "young": young}
        with mock.patch.object(texdb, "COMMON", 2):
            got, behind = texdb.common(pages, [2019, 2020, 2022, 2025])
        self.assertEqual(got["loads"], {"packages": 3, "years": [2019, 2022, 2025], "ok": [2, 3, 2], "bad": [1, 0, 0]})
        self.assertEqual(got["changes"], {"packages": 2, "pairs": [{"from": 2019, "to": 2022, "lost": 0, "altered": 0, "grew": 2, "gone": 0, "added": 2},
                                                                    {"from": 2022, "to": 2025, "lost": 2, "altered": 0, "grew": 0, "gone": 2, "added": 2}]})
        self.assertEqual(behind, {"loads": {"a", "b", "waits"}, "bad": {"2019": ["waits"], "2022": [], "2025": []}, "open": {"2019": [], "2022": [], "2025": ["waits"]},
                                  "changes": {"a", "b"}, "changed": {k: mock.ANY for k in ("2022", "2025")}})
        self.assertEqual([len(behind["changed"][str(p["to"])]) for p in got["changes"]["pairs"]], [p["lost"] + p["altered"] + p["grew"] for p in got["changes"]["pairs"]])
        # 2019 has only just begun: three of seven
        with mock.patch.object(texdb, "COMMON", 2):
            got, _ = texdb.common(pages | {f"y{i}": young for i in range(3)} | {f"n{i}": page([2025], {"2025": "ok"}, {}) for i in range(9)}, [2019, 2022, 2025])
        self.assertEqual((got["loads"]["packages"], got["loads"]["years"]), (7, [2022, 2025]))
        with mock.patch.object(texdb, "COMMON", 4):
            got, _ = texdb.common(pages, [2019, 2022, 2025])
        self.assertEqual((got["loads"]["years"], "changes" in got), ([2022, 2025], False))

    def test_a_change_no_run_confirmed_is_unchecked(self):
        seems = load({"\\x": "\\x", "\\par": "\\par"}) | {"redefines": ["\\par"]}
        page = lambda r: self.export({("a", 2020, "load"): r})["p/a.json"]
        self.assertEqual((page(seems)["changed"], [c["n"] for c in page(seems)["cmds"]]), ("unchecked", ["\\x"]))
        self.assertEqual([c["n"] for c in page(seems | {"checked": texdb.CHECKED})["changed"]], ["\\par"])

    def test_a_page_names_what_was_never_run(self):
        runs = {("a", 2020, "load"): load({"\\x": "\\x"}) | {"depth": texdb.BASE}}
        self.assertEqual(self.export(runs)["p/a.json"]["unchecked"], ["signatures", "lint", "engines"])
        runs = {("a", 2020, s): load({"\\x": "\\x"}) for s in ("load", "xetex", "luatex")} | {("a", 2020, "lint"): lint(1)}
        self.assertNotIn("unchecked", self.export(runs)["p/a.json"])
        runs["a", 2020, "load"] |= {"depth": texdb.NAMED, "unexplained": 1, "defs": {"\\x": {"f": 0}}}
        self.assertEqual(self.export(runs)["p/a.json"]["unchecked"], ["signatures"])
        runs["a", 2020, "load"]["defs"]["\\y"] = {"f": 0, "tag": "macro"}
        self.assertNotIn("unchecked", self.export(runs)["p/a.json"])

    def test_gone_commands_are_issues(self):
        files = self.export({("a", 2019, "load"): load({"\\gone": "\\gone", "\\x": "\\x"}), ("a", 2020, "load"): load({"\\x": "\\x{1}"})})
        self.assertEqual(files["issues.json"], [[0, "gone", "\\gone was there in TeX Live 2019 and is gone"], [0, "sig", "\\x is now \\x{1}"]])
        self.assertEqual(files["lists.json"]["broken"], {"2020": [0]})

    def test_nothing_collected(self):
        index = self.export({})["index.json"]
        self.assertNotIn("sat", index["stats"])
        self.assertTrue(all(len(r) < 10 for r in index["packages"]))


class Reading(unittest.TestCase):
    def test_public(self):
        self.assertEqual([texdb.public(n) for n in ("\\ab", "\\\\", "\\'", "\\a*", "\\größe", "\\a@b", "\\a:n", "\\l_x", "\\\\ab", "\\+ab", "\\a b")],
                         [True] * 5 + [False] * 6)

    def test_usage_shape(self):
        self.assertEqual([texdb.usage_shape(u) for u in ("\\x", "\\x[\\a[b]]{2}", "\\x*(1)", None)], ["", "[]{}", "*()", ""])

    def test_definers(self):
        rows = [{"name": n, "file": f} for n, f in (("x", "whole.sty"), ("=x", "part.sty"), ("+x", "other.sty"), ("y", "part.sty"), ("a@b", "part.sty"), ("", "part.sty"))]
        self.assertEqual(texdb.definers(rows, {"whole.sty": "\\RequirePackage{part}\\xx", "part.sty": "\\def\\x{}\\newcommand{\\y}{}"}), {"x": {"part.sty"}, "y": {"part.sty"}})

    def test_written(self):
        text = "\\long\\def\\ifthenelse#1{%\n  \\def\\inner{}}\n\\newcommand*{\\two}[1]{}\n\\def\\a@b{}\n\\DeclareRobustCommand\\three{}\n%\\def\\no{}\n"
        self.assertEqual(dict(texdb.written({"f.sty": text})), {"ifthenelse": {"f.sty"}, "two": {"f.sty"}, "three": {"f.sty"}})

    def test_what_the_kernel_took_over_is_not_gone(self):
        old, new = load({"\\x": "\\x", "\\y": "\\y", "\\z": "\\z"}, next={"2020": ["\\y"]}), load({}, still={"2019": ["\\x"]})
        self.assertEqual(texdb.compared(old, new, (), (2019, 2020))["gone"], ["\\z"])

    def test_the_same_files_are_explained_once(self):
        record = {"files": ["b.sty"], "defs": {"\\x": {"f": 0, "l": 2}, "\\y": {"f": 0, "l": 3}, "\\w": {"f": 0}}}
        other = {"files": ["a.sty", "b.sty", "c.sty"], "defs": {"\\x": {"f": 0, "l": 2, "tag": "macro"}, "\\y": {"f": 1}, "\\z": {"f": 1, "tag": "macro"}, "\\w": {"f": 2, "tag": "macro"}}}
        texdb.reuse(record, other, lambda f: f != "c.sty")
        self.assertEqual(record, {"files": ["b.sty", "a.sty"], "unexplained": 2, "defs": {"\\x": {"f": 1, "l": 2, "tag": "macro"}, "\\y": {"f": 0, "l": 3}, "\\w": {"f": 0}}})

    def test_a_first_run_says_what_it_knows(self):
        run = lambda names, **more: {"errors": [], "others": [], "unexplained": 1, "defs": {n: {"f": 0, **({"l": 1} if n != "\\read" else {})} for n in names}} | more
        old, new = run(["\\a", "\\b", "\\read"]), run(["\\b", "\\c"])
        self.assertIsNone(texdb.compared(old, new, set(), (2019, 2020)))
        self.assertEqual(texdb.compared(old, new | {"still": {"2019": []}}, set(), (2019, 2020)), {"gone": ["\\a"], "sig": [], "new": ["\\c"]})

    def test_a_passing_name_does_not_go(self):
        old, new = load({"\\a": "\\a", "\\x": "\\x"}), load({"\\a": "\\a"})
        said = lambda **more: texdb.compared(old, new | more, set())
        self.assertEqual(said(checked=2, passing=["\\x"]), {"gone": [], "sig": [], "new": []})
        self.assertEqual(said(checked=2, passing=[])["gone"], ["\\x"])
        self.assertIsNone(said(checked=2))

    def test_another_program_asks_only_what_it_may_answer_otherwise(self):
        d = lambda sig: {"f": 0, "tag": "macro", "signature": sig}
        record = {"satex": "a", "depth": 1, "defs": {"\\two": d("mm"), "\\color": d("lm"), "\\star": d("sm"), "\\none": {"f": 0, "tag": "macro"}}}
        texdb.forget(record, "a")
        self.assertNotIn("unexplained", record)
        texdb.forget(record, "b")
        self.assertEqual(([n for n, x in record["defs"].items() if "tag" in x], record["unexplained"]), (["\\two", "\\none"], 2))

    def test_how_far_a_run_went(self):
        self.assertEqual([texdb.reached(r) for r in ({}, {"depth": 0}, {"depth": 1}, {"depth": 1, "unexplained": 3}, {"depth": 0, "failed": "no"}, {"depth": 0, "failed": "stopped after 9 s"})], [2, 0, 2, 1, 2, 0])

    def test_a_manuals_class_loads_nothing_for_users(self):
        loads = {"p": {"p.sty": ["x.sty", "p-in.sty"], "p-in.sty": ["y.sty"], "p-doc.cls": ["hyperref.sty"]}}
        self.assertEqual(texdb.loaders(loads, {"p.sty": 90, "p-doc.cls": 2}), {"x.sty": ["p"], "p-in.sty": ["p"], "y.sty": ["p"]})

    def test_the_year_a_file_gives_itself(self):
        made = lambda t: texdb.made_in(t, 2026)
        self.assertEqual(made("\\ProvidesPackage{a}[2006/09/08 v1]\n%\\ProvidesFile{b}[2020/01/01]"), 2006)
        self.assertEqual(made("\\def\\filedate{1999/01/02}\n\\ProvidesPackage{a}\n  [\\filedate\\space v1]"), 1999)
        self.assertEqual(made("\\ProvidesExplPackage {a} {2021-03-04} {1} {x}"), 2021)
        self.assertEqual([made("\\ProvidesPackage{a}[2099/01/01]"), made("copyright 2001/01/01")], [0, 0])

    def test_loaded_by(self):
        text = "\\RequirePackage[x]{a, b}\n%\\RequirePackage{no}\n\\LoadClass{c}[2020/01/01]\n\\usepackage{#1}\\RequirePackageWithOptions{d}\n"
        self.assertEqual(texdb.loaded_by(text), {"a.sty", "b.sty", "c.cls", "d.sty"})

    def test_asserts(self):
        text = "\\NeedsTeXFormat{LaTeX2e}[2020/10/01]\n%\\RequirePackage{no}[2020/01/01]\n\\RequirePackage[o]{a, b}[2019-02-03 v1]\n\\RequirePackage{c}\n"
        self.assertEqual(texdb.asserts(text), [["format", "LaTeX2e", "2020/10/01"], ["package", "a", "2019-02-03"], ["package", "b", "2019-02-03"]])

    def test_the_list_of_other_packages(self):
        commit, checksum = "a" * 40, "b" * 64
        text = f"# a note\nhttps://github.com/o/r sub v1={commit} v2={commit} # why\n\nhttps://x.org/p.tar.gz 1.0={checksum}\n"
        self.assertEqual(texdb.extra_list(text), [("https://github.com/o/r", "sub", [("v1", commit), ("v2", commit)]), ("https://x.org/p.tar.gz", "", [("1.0", checksum)])])
        for bad in (f"http://github.com/o/r v1={commit}", "https://github.com/o/r", "https://github.com/o/r v1=main", f"https://github.com/o/r ../x v1={commit}"):
            with self.assertRaises(ValueError):
                texdb.extra_list(bad)

    def test_addresses_of_a_commit(self):
        a = "a" * 40
        self.assertEqual(texdb.at_commit("https://github.com/o/r", a), (f"https://github.com/o/r/archive/{a}.tar.gz", f"https://github.com/o/r/blob/{a}"))
        self.assertEqual(texdb.at_commit("https://gitlab.com/o/r", a), (f"https://gitlab.com/o/r/-/archive/{a}/r-{a}.tar.gz", f"https://gitlab.com/o/r/-/blob/{a}"))
        self.assertEqual(texdb.at_commit("https://codeberg.org/o/r", a), (f"https://codeberg.org/o/r/archive/{a}.tar.gz", f"https://codeberg.org/o/r/src/commit/{a}"))
        self.assertEqual(texdb.tagged("1\trefs/tags/v1\n2\trefs/tags/v1^{}\n3\trefs/tags/v2\n4\trefs/tags/odd name\n"), [("v1", "2"), ("v2", "3")])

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
            texdb.unpacked(tar(("p/a.sty", tarfile.REGTYPE), ("p/link.sty", tarfile.SYMTYPE)), Path(tmp, "in"))
            self.assertEqual([p.name for p in Path(tmp, "in/p").iterdir()], ["a.sty"])
            for name in ("../a.sty", "/a.sty", "p/../../a.sty", "C:/a.sty"):
                with self.assertRaises(ValueError):
                    texdb.unpacked(tar((name, tarfile.REGTYPE)), Path(tmp, "bad"))

    def test_the_most_loaded_file_first(self):
        class Of:
            pass
        lists_ = {y: {n: {"run": [f"texmf-dist/tex/latex/{n}/{n}.sty"]} for n in "ab"} for y in (2019, 2020)}
        todo = texdb.tasks({2019: Of, 2020: Of}, lists_, {"b.sty": 9, "a.sty": 1})
        self.assertEqual(todo[0][1:5], (2020, "b", "tex/latex/b/b.sty", "load"))
        self.assertEqual({t[4] for t in todo if t[1] == 2019}, {"load"})
        self.assertEqual([t[1:3] for t in todo if t[6] == texdb.BASE], [(2020, "b"), (2020, "a"), (2019, "b"), (2019, "a")])
        by = texdb.users({"x": {"x.sty": ["a.sty"]}, "y": {"y.cls": ["a.sty", "b.sty"], "y.sty": ["b.sty", "y.cls"]}})
        self.assertEqual(by, {"a.sty": (2, 1), "b.sty": (1, 1)})
        self.assertEqual(texdb.tasks({2020: Of}, {2020: lists_[2020]}, {"b.sty": 9}, by)[0][2], "a")
        many = {y: {f"p{i}": {"run": [f"texmf-dist/tex/latex/p{i}/p{i}.sty"]} for i in range(texdb.BLOCK + 1)} for y in (2019, 2020)}
        years = [t[1] for t in texdb.tasks({2019: Of, 2020: Of}, many, {}) if t[6] == texdb.BASE]
        self.assertEqual(years, [2020] * (texdb.BLOCK + 1) + [2019] * (texdb.BLOCK + 1))
        self.assertEqual([t[2:3] + t[4:5] for t in todo[:4]], [("b", "load"), ("b", "lint"), ("a", "load"), ("a", "lint")])
        self.assertEqual([(t[1], t[4]) for t in todo[4:8]], [(2020, "load"), (2019, "load"), (2020, "xetex"), (2020, "luatex")])
        self.assertEqual({t[6] for t in todo[-4:]}, {texdb.FULL})
        # the second runs of the most used come after the first runs of block SOON
        with mock.patch.object(texdb, "BLOCK", 2):
            order = [(int(t[2][1:]), t[4]) for t in texdb.tasks({2020: Of}, {2020: {n: many[2020][n] for n in ("p0", "p1", "p2", "p3", "p4")}}, {}, None, 1)]
        # which also has the next block's loads of the newest release
        self.assertEqual(order[:9], [(0, "load"), (0, "lint"), (1, "load"), (1, "lint"), (2, "load"), (3, "load"), (0, "load"), (0, "xetex"), (0, "luatex")])
        self.assertLess(order.index((0, "xetex")), order.index((4, "load")))
        self.assertLess(order.index((4, "lint")), order.index((1, "xetex")))
        self.assertEqual({t[6] for t in texdb.tasks({2020: Of}, {2020: lists_[2020]}, {}, None, texdb.BLOCK, False) if t[4] == "load"}, {texdb.BASE})

    def test_a_run_has_a_limit_of_computing(self):
        with tempfile.TemporaryDirectory() as tmp:
            for name, code in (("good", "echo '[1]'; echo said >&2"), ("bad", "echo no; echo why >&2; exit 2"), ("endless", "while :; do :; done")):
                Path(tmp, name).write_text("#!/bin/sh\n" + code + "\n")
                Path(tmp, name).chmod(0o755)
            tree = type("T", (), {"bin": Path(tmp)})
            run = lambda name: texdb.Runner(Path(tmp, name), Path(tmp)).run(tree, [], 1)
            self.assertEqual(run("good")[:2], ([1], "said\n"))
            self.assertEqual(run("bad")[:2], (None, "why"))
            self.assertEqual(run("endless")[:2], (None, "stopped after 1 s"))


if __name__ == "__main__":
    unittest.main()
