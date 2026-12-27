"""python3 -m unittest discover -s scripts -p 'test_tlpdb_site.py'"""

import gzip, json, tempfile, unittest
from pathlib import Path

import tlpdb_site as site


def entry(name, rev=1, version="1.0", short="A package", extra="", run=None, docs=True, topics="maths table", category="Package"):
    lines = [f"name {name}", f"category {category}", f"revision {rev}", f"shortdesc {short}", "longdesc Long text", "longdesc of two lines.",
             "containersize 100", f"catalogue-version {version}", "catalogue-ctan /macros/latex/contrib/x", "catalogue-license lppl",
             f"catalogue-topics {topics}"]
    if extra:
        lines.append(extra)
    if docs:
        lines += ["docfiles size=1", f' texmf-dist/doc/latex/{name}/README.md details="Readme"', f' texmf-dist/doc/latex/{name}/{name}.pdf details="Package documentation"']
    lines.append("runfiles size=1")
    lines += [f" texmf-dist/tex/latex/{name}/{f}" for f in (run or [f"{name}.sty"])]
    return "\n".join(lines)


ODD = 'quotes " <script>x</script> & ümlaut \\ back'
CTAN = [{"key": k, "name": k, "caption": c} for k, c in (("Kept", ""), ("both", ""), ("gone", ""), ("alone", "<q>Only</q> &amp; here"), ("inner", ""))]
OLD = [entry("kept"), entry("gone"), entry("oldname", run=["both.sty"]), entry("changed", run=["changed.sty", "old.sty"]),
       entry("tool.x86_64-linux"), "name 00texlive.config\ncategory TLCore"]
NEW = [entry("kept"), entry("newname", run=["both.sty"]), entry("changed", rev=2, version="2.0", run=["changed.sty", "new.sty"]),
       entry("odd", short=ODD, docs=False, extra="catalogue-contact-home javascript:alert(1)\ncatalogue-contact-repository https://x.org/r"),
       "name a.windows\ncategory Package", "name collection-x\ncategory Collection"]


def lists(tmp, years=(("2019", OLD), ("2020", NEW))):
    for year, entries in years:
        Path(tmp, f"{year}.gz").write_bytes(gzip.compress(("\n\n".join(entries) + "\n").encode()))


class Lists(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.tmp = tmp.name
        lists(self.tmp)
        self.files = site.write(self.tmp, Path(self.tmp, "out"), {2020: "2020-10-01"})
        self.index = json.loads(self.files["index.json"])
        self.rows = {r[0]: r for r in self.index["packages"]}

    def detail(self, name):
        return json.loads(self.files[f"d-{site.shard(name)}.json"])[name]

    def test_only_packages(self):
        self.assertEqual(sorted(self.rows), ["changed", "gone", "kept", "newname", "odd", "oldname"])

    def test_changes(self):
        self.assertEqual(self.index["releases"][1], {"year": 2020, "total": 4, "added": 2, "removed": 2, "updated": 1, "size": 400, "kinds": [4, 0, 0], "kernel": "2020-10-01"})
        self.assertEqual({n: (r[1], r[2]) for n, r in self.rows.items()},
                         {"changed": (3, 2), "gone": (1, 0), "kept": (3, 0), "newname": (2, 0), "odd": (2, 0), "oldname": (1, 0)})
        self.assertEqual(self.detail("changed")["v"], ["1.0", "2.0"])
        self.assertEqual(self.detail("changed")["fc"], {"1": [["new.sty"], ["old.sty"]]})
        self.assertEqual(self.detail("gone")["v"], ["1.0", None])

    def test_docs(self):
        self.assertEqual(self.detail("kept")["docs"], [["kept.pdf", "Package documentation"], ["README.md", "Readme"]])
        self.assertEqual(self.detail("odd")["docs"], [])

    def test_odd_text_and_links(self):
        self.assertIn([ODD, "odd.sty"], json.loads(self.files["short.json"]))
        self.assertEqual(self.detail("odd")["contact"], {"repository": "https://x.org/r"})
        self.assertEqual(json.loads(self.files["text.json"])["odd"], "Long text of two lines.")

    def test_same_bytes(self):
        self.assertEqual(site.write(self.tmp, Path(self.tmp, "again"), {2020: "2020-10-01"}), self.files)

    def test_no_lists(self):
        with tempfile.TemporaryDirectory() as empty, self.assertRaises(FileNotFoundError):
            site.write(empty, Path(empty, "out"))

    def test_ctan_adds_up(self):
        files = site.write(self.tmp, Path(self.tmp, "ctan"), ctan=CTAN)
        index = json.loads(files["index.json"])
        ctan = index["ctan"]
        self.assertEqual(ctan, {"date": "", "total": 5, "tl": 1, "part": 1, "was": 1, "only": 2})
        self.assertEqual(ctan["total"], sum(ctan[k] for k in ("tl", "part", "was", "only")))
        rows = {r[0]: r for r in index["packages"]}
        self.assertEqual(rows["both"][6:8], [site.CTAN_ONLY, site.PART])
        self.assertEqual(rows["alone"][6:], [site.CTAN_ONLY, site.ONLY, 0, 0, 1])
        self.assertNotIn("Kept", rows)  # one row for the package of TeX Live and its entry
        self.assertIn(['"Only" & here', ""], json.loads(files["short.json"]))
        detail = lambda n: json.loads(files[f"d-{site.shard(n)}.json"])[n]
        self.assertEqual((detail("both")["in"], detail("kept")["key"], detail("gone")["until"]), ("newname", "Kept", 2019))

    def test_kinds_and_dependencies(self):
        with tempfile.TemporaryDirectory() as tmp:
            lists(tmp, (("2020", [entry("a", extra="depend b\ndepend b.ARCH"), entry("b", category="TLCore"), entry("c", category="ConTeXt")]),))
            files = site.write(tmp, Path(tmp, "out"))
        index = json.loads(files["index.json"])
        self.assertEqual((index["releases"][0]["kinds"], index["releases"][0]["total"]), ([1, 1, 1], 3))
        self.assertEqual(index["stats"]["needed"], [["b", 1]])

    def test_a_retagged_package_is_not_new(self):
        with tempfile.TemporaryDirectory() as tmp:
            lists(tmp, (("2019", [entry("a", topics="x")]), ("2020", [entry("a", topics="x tagged"), entry("b", topics="x")])))
            stats = json.loads(site.write(tmp, Path(tmp, "out"))["index.json"])["stats"]
        self.assertEqual(stats["topics"]["new"], [["x", 1]])
        self.assertEqual(stats["topicYears"], {"x": [1, 2]})

    def test_miktex(self):
        text = "\n".join(["[kept]", "ctanPath=/Macros/latex/contrib/kept/", "timePackaged=86400", "run[]=texmf/tex/latex/kept/kept.sty",
                          "[kept__doc]", "timePackaged=172800", "doc[]=texmf/doc/latex/kept/kept.pdf",
                          "[other-name]", "run[]=texmf/tex/latex/o/changed.sty", "run[]=texmf/tpm/packages/other-name.tpm",
                          "[alone]", "run[]=texmf/tex/latex/alone/alone.sty", "[miktex-tool]", "run[]=texmf/miktex/bin/tool.exe",
                          "[_group]", "run[]=texmf/tpm/packages/_group.tpm"])
        miktex = site.manifests(text)
        self.assertEqual(sorted(miktex), ["alone", "kept", "miktex-tool", "other-name"])
        files = site.write(self.tmp, Path(self.tmp, "mik"), ctan=CTAN, miktex=miktex, miktex_date="2020-12-20")
        index = json.loads(files["index.json"])
        self.assertEqual(index["dists"][1], {"name": "MiKTeX", "key": "miktex", "version": "2020-12-20", "packages": 4, "matched": 3, "rows": 3})
        self.assertEqual({r[0] for r in index["packages"] if len(r) > 11 and r[11]}, {"kept", "changed", "alone"})
        detail = lambda n: json.loads(files[f"d-{site.shard(n)}.json"])[n]["ship"]
        self.assertEqual(detail("kept"), {"texlive": {"name": "kept", "since": 2019}, "miktex": {"name": "kept", "date": "1970-01-03"}})
        self.assertEqual(detail("changed")["miktex"], {"name": "other-name"})
        self.assertEqual(detail("gone"), {"texlive": {"name": "gone", "since": 2019, "until": 2019}})

    def test_what_a_revision_changed(self):
        with tempfile.TemporaryDirectory() as tmp:
            old = entry("a")
            new = entry("a", rev=2).replace("docfiles size=1", "docfiles size=9")
            lists(tmp, (("2019", [old]), ("2020", [new]), ("2021", [new.replace("revision 2", "revision 3")]), ("2022", [entry("a", rev=4, version="2", topics="new")])))
            files = site.write(tmp, Path(tmp, "out"))
        self.assertEqual(json.loads(files[f"d-{site.shard('a')}.json"])["a"]["ch"], {"1": ["documentation"], "2": [], "3": ["version", "documentation", "description"]})

    def test_topics_of_the_catalogue(self):
        with tempfile.TemporaryDirectory() as tmp:
            lists(tmp, (("2019", [entry("b")]), ("2020", [entry("a", topics="x y x")])))
            index = json.loads(site.write(tmp, Path(tmp, "out"), names_of=[{"key": "x", "details": "the  x &amp; more"}])["index.json"])
        self.assertEqual((index["topics"], index["topicNames"]), (["maths", "table", "x", "y"], ["", "", "The x & more", ""]))
        self.assertEqual(index["stats"]["topics"]["new"], [["x", 1], ["y", 1]])

    def test_needed_by_counts_who_loads_it(self):
        with tempfile.TemporaryDirectory() as tmp:
            lists(tmp, (("2020", [entry("a"), entry("b", extra="depend a"), entry("c")]),))
            Path(tmp, "sat").mkdir()
            Path(tmp, "sat/sources-2020.json").write_text(json.dumps({"made": {"a": 2011}, "loads": {"a": {"a.sty": ["a.sty"]}, "b": {"b.sty": ["a.sty"]}, "c": {"c.sty": ["a.sty"]}}}))
            files = site.write(tmp, Path(tmp, "out"), sat=Path(tmp, "sat"))
        self.assertEqual(json.loads(files["index.json"])["stats"]["needed"], [["a", 2]])
        self.assertEqual(json.loads(files[f"d-{site.shard('a')}.json"])["a"]["needed"], ["b", "c"])
        self.assertEqual([r[12:] for r in json.loads(files["index.json"])["packages"]], [[2011], [], []])
        self.assertEqual(json.loads(files["index.json"])["stats"]["map"]["edges"], [[1, 0], [2, 0]])

    def test_a_date_older_than_the_version(self):
        rows = {"dated": (["1", "2", "2"], [1, 2, 3], 2025), "old": (["1", "2", "2"], [1, 2, 3], 2021), "same": (["1", "1", "1"], [1, 1, 3], 2014),
                "bare": (["", "", ""], [1, 2, 3], 0), "still": (["", "", ""], [1, 1, 3], 2014)}
        index, shards = {"years": [2020, 2021, 2025], "packages": [[n] for n in rows]}, [{} for _ in range(site.SHARDS)]
        for n, (v, r, _) in rows.items():
            shards[site.shard(n)][n] = {"v": v, "r": r, "key": n}
        site.last_versions(index, shards, {"made": dict.fromkeys(rows, 2014), "ctan": {"dated": "2025-08-29"}}, {})
        self.assertEqual({r[0]: (r + [0] * 13)[12] for r in index["packages"]}, {n: y for n, (_, _, y) in rows.items()})

    def test_the_kernels_release(self):
        self.assertEqual([site.latex_release(v) for v in ("2020-10-01-PL4", "2021-11-15 PL1", "2023-11-01", "", "pre-release 1")],
                         [("2020-10-01", 4), ("2021-11-15", 1), ("2023-11-01", 0), "", ""])


if __name__ == "__main__":
    unittest.main()
