"""python3 -m unittest discover -s scripts -p 'test_tlpdb_site.py'"""

import gzip
import json
import os
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace

import tlpdb_site as site
from pkgdb import begin, collection, kinds, machine, schema, serve, shards, tlpdb


SATEX = begin.satex_of(os.environ.get("TEXDB_SATEX"))


def entry(
    name,
    rev=1,
    version="1.0",
    short="A package",
    extra="",
    run=None,
    docs=True,
    topics="maths table",
    category="Package",
):
    lines = [
        f"name {name}",
        f"category {category}",
        f"revision {rev}",
        f"shortdesc {short}",
        "longdesc Long text",
        "longdesc of two lines.",
        "containersize 100",
        f"catalogue-version {version}",
        "catalogue-ctan /macros/latex/contrib/x",
        "catalogue-license lppl",
        f"catalogue-topics {topics}",
    ]
    if extra:
        lines.append(extra)
    if docs:
        lines += [
            "docfiles size=1",
            f' texmf-dist/doc/latex/{name}/README.md details="Readme"',
            f' texmf-dist/doc/latex/{name}/{name}.pdf details="Package documentation"',
        ]
    lines.append("runfiles size=1")
    lines += [f" texmf-dist/tex/latex/{name}/{f}" for f in (run or [f"{name}.sty"])]
    return "\n".join(lines)


ODD = 'quotes " <script>x</script> & ümlaut \\ back'
CTAN = [
    {"key": k, "name": k, "caption": c}
    for k, c in (("Kept", ""), ("both", ""), ("gone", ""), ("alone", "<q>Only</q> &amp; here"), ("inner", ""))
]
OLD = [
    entry("kept"),
    entry("gone"),
    entry("oldname", run=["both.sty"]),
    entry("changed", run=["changed.sty", "old.sty"]),
    entry("tool.x86_64-linux"),
    "name 00texlive.config\ncategory TLCore",
]
NEW = [
    entry("kept"),
    entry("newname", run=["both.sty"]),
    entry("changed", rev=2, version="2.0", run=["changed.sty", "new.sty"]),
    entry(
        "odd",
        short=ODD,
        docs=False,
        extra="catalogue-contact-home javascript:alert(1)\ncatalogue-contact-repository https://x.org/r",
    ),
    "name a.windows\ncategory Package",
    "name collection-x\ncategory Collection",
]


def lists(tmp, years=(("2019", OLD), ("2020", NEW))):
    for year, entries in years:
        Path(tmp, f"{year}.gz").write_bytes(gzip.compress(("\n\n".join(entries) + "\n").encode()))


def load(defs, others=(), errors=(), **more):
    """A kept load of a.sty that defines `{name: how it is called}`."""
    return {
        "kernel": "2020-10-01",
        "form": "latex2e",
        "engine": "pdftex",
        "shell": False,
        "said": {"pdftex": {"answer": "error", "error": errors[0]} if errors else {"answer": "ok"}},
        "files": ["tex/latex/a/a.sty"],
        "defs": {n: {"tag": "macro", "f": 0, "l": 1, "effective": u, "certain": True} for n, u in defs.items()},
        "redefines": [],
        "others": list(others),
        "effects": [],
        "ident": {"a": "2020/01/02 v1"},
        "errors": [[e, "a.sty", 1] for e in errors],
        "loads": [],
        "catcodes": [],
        "tagging": {"a.sty": "compatible"},
        "s": 1.0,
        "key": "k",
        "satex": "x",
        **more,
    }


class Shards(unittest.TestCase):
    PAGES = {f"p/{name}.json": b"[1]\n" for name in ("a", "b", "c", "~d")}

    def written(self, folder, files):
        """The name of the manifest and the files beside it."""
        name = shards.written(files, folder)
        return name, {at.name for at in folder.iterdir()} - {name}

    def test_a_changed_file_changes_its_shard_alone(self):
        with tempfile.TemporaryDirectory() as tmp:
            first, before = self.written(Path(tmp, "1"), self.PAGES)
            self.assertEqual(self.written(Path(tmp, "2"), dict(reversed(self.PAGES.items()))), (first, before))
            second, after = self.written(Path(tmp, "3"), self.PAGES | {"p/b.json": b"[2]\n"})
            self.assertNotEqual(first, second)
            self.assertEqual((len(before - after), len(after - before)), (1, 1))

    def test_what_was_written_is_read_by_its_name(self):
        files = self.PAGES | {"index.json": b'{"a":1}\n', "p/large.json": json.dumps(os.urandom(shards.ALONE).hex()).encode()}
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp, "1")
            read = shards.reader(folder / shards.written(files, folder))
            self.assertEqual({name: read(name) for name in files}, {name: json.loads(of) for name, of in files.items()})
            self.assertEqual([read("p/none.json"), read("m/a.json"), read("none.json")], [None] * 3)

    def test_a_new_build_keeps_the_files_of_the_last_ones(self):
        with tempfile.TemporaryDirectory() as tmp:
            www, names = Path(tmp, "www"), []
            for day in range(serve.KEPT + 1):
                new = Path(tmp, "new")
                names.append(shards.written({"index.json": b"%d" % day, "p/a.json": b"[1]"}, new / "db/data"))
                serve.taken_over(new, www)
                os.utime(www / "db/data" / names[-1], (day, day))
            there = {at.name for at in Path(www, "db/data").iterdir()}
            self.assertEqual(there & set(names), set(names[1:]))
            self.assertEqual(there, set().union(*(shards.named_in(www / "db/data" / name) for name in names[1:])))


class Lists(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.tmp = tmp.name
        lists(self.tmp)
        self.files = site.write(SATEX, self.tmp, Path(self.tmp, "out"), {2020: "2020-10-01"})
        self.index = json.loads(self.files["index.json"])
        self.rows = {r[0]: r for r in self.index["packages"]}

    def detail(self, name):
        return json.loads(self.files[f"d-{schema.shard_of(name)}.json"])[name]

    def test_a_list_of_the_network_names_the_files_as_an_installed_one(self):
        installed = entry("a")
        network = installed.replace("texmf-dist/", "RELOC/") + "\nrelocated 1"
        found = tlpdb.parse(SATEX, network.encode())
        self.assertEqual(found["a"]["run"], ["texmf-dist/tex/latex/a/a.sty"])
        self.assertEqual(found, tlpdb.parse(SATEX, installed.encode()))

    def test_a_kept_list_tells_nothing_of_its_installation(self):
        kept = []
        for system, source in (("x86_64-linux", "/home/me/tlnet"), ("windows", "https://ctan.org")):
            listed = Path(self.tmp, "texlive.tlpdb")
            settings = f"name 00texlive.installation\ndepend opt_location:{source}"
            listed.write_text("\n\n".join([settings, entry("a"), entry(f"a.{system}")]) + "\n")
            collection.listed(SATEX, Path(self.tmp), SimpleNamespace(year=2021, listed=listed))
            kept.append(gzip.decompress(Path(self.tmp, "lists/2021.gz").read_bytes()).decode())
        self.assertEqual(kept, [entry("a") + "\n"] * 2)

    def test_only_packages(self):
        self.assertEqual(sorted(self.rows), ["changed", "gone", "kept", "newname", "odd", "oldname"])

    def test_changes(self):
        self.assertEqual(
            self.index["releases"][1],
            {
                "year": 2020,
                "total": 4,
                "added": 2,
                "removed": 2,
                "updated": 1,
                "size": 400,
                "kinds": [4, 0, 0],
                "kernel": "2020-10-01",
            },
        )
        self.assertEqual(
            {n: (r[1], r[2]) for n, r in self.rows.items()},
            {"changed": (3, 2), "gone": (1, 0), "kept": (3, 0), "newname": (2, 0), "odd": (2, 0), "oldname": (1, 0)},
        )
        self.assertEqual(self.detail("changed")["v"], ["1.0", "2.0"])
        self.assertEqual(self.detail("changed")["fc"], {"1": [["new.sty"], ["old.sty"]]})
        self.assertEqual(self.detail("gone")["v"], ["1.0", None])

    def test_docs(self):
        self.assertEqual(self.detail("kept")["docs"], [["kept.pdf", "Package documentation"], ["README.md", "Readme"]])
        self.assertEqual(self.detail("odd")["docs"], [])

    def test_odd_text_and_links(self):
        said, names = (json.loads(self.files[name]) for name in ("short.json", "files.json"))
        self.assertIn((ODD, "odd.sty"), list(zip(said, names)))
        self.assertEqual(self.detail("odd")["contact"], {"repository": "https://x.org/r"})
        self.assertEqual(json.loads(self.files["text.json"])["odd"], "Long text of two lines.")

    def test_same_bytes(self):
        self.assertEqual(site.write(SATEX, self.tmp, Path(self.tmp, "again"), {2020: "2020-10-01"}), self.files)

    def test_no_lists(self):
        with tempfile.TemporaryDirectory() as empty, self.assertRaises(FileNotFoundError):
            site.write(SATEX, empty, Path(empty, "out"))

    def test_ctan_adds_up(self):
        files = site.write(SATEX, self.tmp, Path(self.tmp, "ctan"), ctan=CTAN)
        index = json.loads(files["index.json"])
        ctan = index["ctan"]
        self.assertEqual(ctan, {"date": "", "total": 5, "tl": 1, "part": 1, "was": 1, "only": 2})
        self.assertEqual(ctan["total"], sum(ctan[k] for k in ("tl", "part", "was", "only")))
        rows = {r[0]: r for r in index["packages"]}
        self.assertEqual(rows["both"][6:8], [schema.CTAN_ONLY, schema.PART])
        self.assertEqual(rows["alone"][6:], [schema.CTAN_ONLY, schema.ONLY, 0, 0, 1])
        self.assertNotIn("Kept", rows)  # one row for the package of TeX Live and its entry
        self.assertIn('"Only" & here', json.loads(files["short.json"]))
        detail = lambda n: json.loads(files[f"d-{schema.shard_of(n)}.json"])[n]
        self.assertEqual(
            (detail("both")["in"], detail("kept")["key"], detail("gone")["until"]), ("newname", "Kept", 2019)
        )

    def test_a_bundle_with_as_many_styles_as_classes_is_a_package(self):
        files = lambda *names: {
            "name": "l3kernel",
            "run": [f"texmf-dist/tex/latex/l3kernel/{n}" for n in names],
            "docs": [],
        }
        self.assertEqual(kinds.kinds(files("expl3.sty", "l3doc.cls"))[0], ["package", "class"])
        self.assertEqual(kinds.kinds(files("a.sty", "a.cls", "b.cls"))[0], ["class", "package"])

    def test_a_described_manual_comes_before_other_files_named_like_the_package(self):
        docs = [
            ("doc/pgf/pgfmanual-mindmap.pdf", ""),
            ("doc/pgf/README.md", "Readme"),
            ("doc/pgf/pgfmanual.pdf", "PGF Manual"),
        ]
        found = tlpdb.doc_files({"name": "pgf", "docs": docs})
        self.assertEqual([name for name, _ in found], ["pgfmanual.pdf", "pgfmanual-mindmap.pdf", "README.md"])

    def test_a_description_mentions_commands(self):
        text = {"a": r"Redefines \Section and \foo.", "b": [r"No \foo", "here"]}
        found = site.mentions([["a"], ["b"], ["c"]], text)
        self.assertEqual(found, {r"\section": [0], r"\foo": [0, 1]})

    def test_kinds_and_dependencies(self):
        with tempfile.TemporaryDirectory() as tmp:
            lists(
                tmp,
                (
                    (
                        "2020",
                        [
                            entry("a", extra="depend b\ndepend b.ARCH"),
                            entry("b", category="TLCore"),
                            entry("c", category="ConTeXt"),
                        ],
                    ),
                ),
            )
            files = site.write(SATEX, tmp, Path(tmp, "out"))
        index = json.loads(files["index.json"])
        self.assertEqual((index["releases"][0]["kinds"], index["releases"][0]["total"]), ([1, 1, 1], 3))
        self.assertEqual(index["stats"]["needed"], [["b", 1]])

    def test_a_retagged_package_is_not_new(self):
        with tempfile.TemporaryDirectory() as tmp:
            lists(
                tmp,
                (("2019", [entry("a", topics="x")]), ("2020", [entry("a", topics="x tagged"), entry("b", topics="x")])),
            )
            stats = json.loads(site.write(SATEX, tmp, Path(tmp, "out"))["index.json"])["stats"]
        self.assertEqual(stats["topics"]["new"], [["x", 1]])
        self.assertEqual(stats["topicYears"], {"x": [1, 2]})

    def test_miktex(self):
        text = "\n".join(
            [
                "[kept]",
                "ctanPath=/Macros/latex/contrib/kept/",
                "timePackaged=86400",
                "run[]=texmf/tex/latex/kept/kept.sty",
                "[kept__doc]",
                "timePackaged=172800",
                "doc[]=texmf/doc/latex/kept/kept.pdf",
                "[other-name]",
                "run[]=texmf/tex/latex/o/changed.sty",
                "run[]=texmf/tpm/packages/other-name.tpm",
                "[alone]",
                "run[]=texmf/tex/latex/alone/alone.sty",
                "[miktex-tool]",
                "run[]=texmf/miktex/bin/tool.exe",
                "[_group]",
                "run[]=texmf/tpm/packages/_group.tpm",
            ]
        )
        miktex = tlpdb.manifests(text)
        self.assertEqual(sorted(miktex), ["alone", "kept", "miktex-tool", "other-name"])
        files = site.write(SATEX, self.tmp, Path(self.tmp, "mik"), ctan=CTAN, miktex=miktex, miktex_date="2020-12-20")
        index = json.loads(files["index.json"])
        self.assertEqual(
            index["dists"][1],
            {"name": "MiKTeX", "key": "miktex", "version": "2020-12-20", "packages": 4, "matched": 3, "rows": 3},
        )
        self.assertEqual({r[0] for r in index["packages"] if len(r) > 11 and r[11]}, {"kept", "changed", "alone"})
        detail = lambda n: json.loads(files[f"d-{schema.shard_of(n)}.json"])[n]["ship"]
        self.assertEqual(
            detail("kept"),
            {"texlive": {"name": "kept", "since": 2019}, "miktex": {"name": "kept", "date": "1970-01-03"}},
        )
        self.assertEqual(detail("changed")["miktex"], {"name": "other-name"})
        self.assertEqual(detail("gone"), {"texlive": {"name": "gone", "since": 2019, "until": 2019}})

    def test_what_a_revision_changed(self):
        with tempfile.TemporaryDirectory() as tmp:
            old = entry("a")
            new = entry("a", rev=2).replace("docfiles size=1", "docfiles size=9")
            lists(
                tmp,
                (
                    ("2019", [old]),
                    ("2020", [new]),
                    ("2021", [new.replace("revision 2", "revision 3")]),
                    ("2022", [entry("a", rev=4, version="2", topics="new")]),
                ),
            )
            files = site.write(SATEX, tmp, Path(tmp, "out"))
        self.assertEqual(
            json.loads(files[f"d-{schema.shard_of('a')}.json"])["a"]["ch"],
            {"1": ["documentation"], "2": [], "3": ["version", "documentation", "description"]},
        )

    def test_topics_of_the_catalogue(self):
        with tempfile.TemporaryDirectory() as tmp:
            lists(tmp, (("2019", [entry("b")]), ("2020", [entry("a", topics="x y x")])))
            names = [{"key": "x", "details": "the  x &amp; more"}]
            index = json.loads(site.write(SATEX, tmp, Path(tmp, "out"), names_of=names)["index.json"])
        self.assertEqual(
            (index["topics"], index["topicNames"]), (["maths", "table", "x", "y"], ["", "", "The x & more", ""])
        )
        self.assertEqual(index["stats"]["topics"]["new"], [["x", 1], ["y", 1]])

    def test_needed_by_counts_who_loads_it(self):
        with tempfile.TemporaryDirectory() as tmp:
            lists(tmp, (("2020", [entry("a"), entry("b", extra="depend a"), entry("c")]),))
            Path(tmp, "sat").mkdir()
            Path(tmp, "sat/raw").mkdir()
            for user, used in (("a", "a"), ("b", "a"), ("c", "a")):
                loads = [["package", used, user, "", "read", 1, 1]]
                record = load({}, loads=loads, ident={user: "2011/02/03 v1"}) | {
                    "files": [f"tex/latex/{user}/{user}.sty"]
                }
                machine.keep(Path(tmp, f"sat/raw/{user}/tex~latex~{user}~{user}.sty.2020.load.json.gz"), record)
            files = site.write(SATEX, tmp, Path(tmp, "out"), sat=Path(tmp, "sat"))
        self.assertEqual(json.loads(files["index.json"])["stats"]["needed"], [["a", 2]])
        self.assertEqual(json.loads(files[f"d-{schema.shard_of('a')}.json"])["a"]["needed"], ["b", "c"])
        self.assertEqual(
            [r[12:16] for r in json.loads(files["index.json"])["packages"]],
            [[2011, 1, 1, 1]] * 3,
        )
        self.assertEqual(json.loads(files["index.json"])["stats"]["map"]["edges"], [[1, 0], [2, 0]])

    def test_a_date_older_than_the_version(self):
        rows = {
            "dated": (["1", "2", "2"], [1, 2, 3], 2025),
            "old": (["1", "2", "2"], [1, 2, 3], 2021),
            "same": (["1", "1", "1"], [1, 1, 3], 2014),
            "bare": (["", "", ""], [1, 2, 3], 0),
            "still": (["", "", ""], [1, 1, 3], 2014),
        }
        index, shards = {"years": [2020, 2021, 2025], "packages": [[n] for n in rows]}, [
            {} for _ in range(schema.SHARDS)
        ]
        for n, (v, r, _) in rows.items():
            shards[schema.shard_of(n)][n] = {"v": v, "r": r, "key": n, "d": ["2014-01-01"] * 3}
        site.last_versions(index, shards, {"dated": {"version": {"date": "2025-08-29"}}})
        self.assertEqual({r[0]: (r + [0] * 13)[12] for r in index["packages"]}, {n: y for n, (_, _, y) in rows.items()})

    def test_the_newest_version_a_list_leaves_out_is_ctans(self):
        rows = {"a": ["1", ""], "b": ["1", "2"], "gone": ["1", None], "c": ["", ""]}
        index, shards = {"years": [2025, 2026], "packages": [[n] for n in rows]}, [{} for _ in range(schema.SHARDS)]
        for n, v in rows.items():
            shards[schema.shard_of(n)][n] = {"v": v, "key": n}
        site.last_versions(index, shards, {n: {"version": {"number": "3"}} for n in ("a", "b", "gone")})
        newest = {n: shards[schema.shard_of(n)][n]["v"][-1] for n in rows}
        self.assertEqual(newest, {"a": "3", "b": "2", "gone": None, "c": ""})

    def test_the_day_of_the_last_change_is_one_the_data_names(self):
        self.assertEqual(site.day_of(2025, ["2024-01-02", "2025/03/04", "2025-02-01 v2", "2025-13-01", "", None]), 20151)
        self.assertEqual(site.day_of(2023, ["2024-01-02", "2023", "2023-1-1"]), 0, "a year alone names no day")
        index = {"years": [2020, 2025], "packages": [["full"], ["year"]]}
        shards = [{} for _ in range(schema.SHARDS)]
        for name in ("full", "year"):
            shards[schema.shard_of(name)][name] = {"key": name}
        entries = {"full": {"version": {"date": "2025-03-04"}}, "year": {"version": {"date": "2025"}}}
        site.last_versions(index, shards, entries)
        self.assertEqual([schema.field(r, schema.Column.CHANGED) for r in index["packages"]], [20151, 0])

    def test_the_kernels_release(self):
        self.assertEqual(
            [site.latex_release(v) for v in ("2020-10-01-PL4", "2021-11-15 PL1", "2023-11-01", "", "pre-release 1")],
            [("2020-10-01", 4), ("2021-11-15", 1), ("2023-11-01", 0), "", ""],
        )

    def test_a_description_keeps_its_paragraphs_and_lists(self):
        markup = (
            "<p>It <q> <xref refid='a'>does</xref> </q> &amp;\n more:</p>"
            "<ul><li>\n one </li><li>two</li></ul><p>End.</p>"
        )
        self.assertEqual(
            site.description(
                {"descriptions": [{"language": "de", "text": "Nein"}, {"language": None, "text": markup}]}
            ),
            'It " does" & more:\n- one\n- two\n\nEnd.',
        )

    def test_many_files_are_a_file_of_their_own(self):
        shards = [{"a": {"tree": [["x", 0]] * (site.TREE + 1)}, "b": {"tree": [["y", 0]]}}]
        self.assertEqual({name: len(tree) for name, tree in site.shortened(shards).items()}, {"a": site.TREE + 1})
        self.assertEqual((len(shards[0]["a"]["tree"]), shards[0]["a"]["treeAll"]), (site.TREE, site.TREE + 1))
        self.assertNotIn("treeAll", shards[0]["b"])


if __name__ == "__main__":
    unittest.main()
