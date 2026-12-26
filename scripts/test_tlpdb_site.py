"""python3 -m unittest discover -s scripts -p 'test_tlpdb_site.py'"""

import gzip, json, tempfile, unittest
from pathlib import Path

import tlpdb_site as site


def entry(name, rev=1, version="1.0", short="A package", extra="", run=None, docs=True):
    lines = [f"name {name}", "category Package", f"revision {rev}", f"shortdesc {short}", "longdesc Long text", "longdesc of two lines.",
             "containersize 100", f"catalogue-version {version}", "catalogue-ctan /macros/latex/contrib/x", "catalogue-license lppl",
             "catalogue-topics maths table"]
    if extra:
        lines.append(extra)
    if docs:
        lines += ["docfiles size=1", f' texmf-dist/doc/latex/{name}/README.md details="Readme"', f' texmf-dist/doc/latex/{name}/{name}.pdf details="Package documentation"']
    lines.append("runfiles size=1")
    lines += [f" texmf-dist/tex/latex/{name}/{f}" for f in (run or [f"{name}.sty"])]
    return "\n".join(lines)


ODD = 'quotes " <script>x</script> & ümlaut \\ back'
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
        self.assertEqual(self.index["releases"][1], {"year": 2020, "total": 4, "added": 2, "removed": 2, "updated": 1, "kernel": "2020-10-01"})
        self.assertEqual({n: (r[2], r[3]) for n, r in self.rows.items()},
                         {"changed": (3, 2), "gone": (1, 0), "kept": (3, 0), "newname": (2, 0), "odd": (2, 0), "oldname": (1, 0)})
        self.assertEqual(self.detail("changed")["v"], ["1.0", "2.0"])
        self.assertEqual(self.detail("changed")["fc"], {"1": [["new.sty"], ["old.sty"]]})
        self.assertEqual(self.detail("gone")["v"], ["1.0", None])

    def test_docs(self):
        self.assertEqual(self.detail("kept")["docs"], [["kept.pdf", "Package documentation"], ["README.md", "Readme"]])
        self.assertEqual(self.detail("odd")["docs"], [])

    def test_odd_text_and_links(self):
        self.assertEqual(self.rows["odd"][1], ODD)
        self.assertEqual(self.detail("odd")["contact"], {"repository": "https://x.org/r"})
        self.assertEqual(json.loads(self.files["text.json"])["odd"], "Long text of two lines.")

    def test_same_bytes(self):
        self.assertEqual(site.write(self.tmp, Path(self.tmp, "again"), {2020: "2020-10-01"}), self.files)

    def test_no_lists(self):
        with tempfile.TemporaryDirectory() as empty, self.assertRaises(FileNotFoundError):
            site.write(empty, Path(empty, "out"))


if __name__ == "__main__":
    unittest.main()
