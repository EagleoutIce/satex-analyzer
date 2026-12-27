"""The benchmark data's bookkeeping (scripts/bench.py, bench_releases.py, bench_notes.py), without measuring."""
import argparse, json, os, tempfile, unittest
from pathlib import Path
from unittest import mock

import bench, bench_notes, bench_releases

CHANGELOG = "## Unreleased\n## v0.3.0 (2026-03-01)\n## v0.2.11 (2026-02-01)\n## v0.2.10 (2026-01-01)\n## v0.1.0 (2025-01-01)\n"


def run_of(cpu):
    return {"cpu": cpu, "wall": cpu, "peak": 10, "steps": 5, "end": True, "_items": []}


class Release(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory(dir=os.environ.get("TMPDIR"))
        self.data = Path(self.dir.name) / "data.json"
        self.addCleanup(self.dir.cleanup)

    def release(self, measure, budget=None):
        a = argparse.Namespace(data=str(self.data), satex="x", work=self.dir.name, version="0.2.11", commit="abc", date="2026-02-01",
                               kernels=["pdftex"], names={}, scenario="build", reps=3, timeout=1, baseline=str(self.data))
        env = {"GITHUB_ACTIONS": "1", **({"BENCH_BUDGET": budget} if budget else {})}
        with mock.patch.object(bench, "Slot"), mock.patch.object(bench, "measure", measure), mock.patch.dict(os.environ, env), mock.patch("builtins.print"):
            bench.release(a, [("one.tex", []), ("two.tex", [])], None)
        return json.loads(self.data.read_text())[-1]

    def test_spread_and_machine(self):
        e = self.release(lambda *a: ([[run_of(2), run_of(1), run_of(3)]], []))
        self.assertEqual(e["runs"][0]["spread"]["cpu"], [1, 3])
        self.assertEqual(e["runs"][0]["cpu"], 1)
        self.assertIn("cores", e["machine"])
        self.assertNotIn("partial", e)

    def test_a_broken_document_keeps_the_entry(self):
        def measure(slots, doc, *a):
            if doc == "one.tex":
                raise OSError("gone")
            return [[run_of(1)]], []
        e = self.release(measure)
        self.assertEqual([r["doc"] for r in e["runs"]], ["two.tex"])
        self.assertEqual(e["unmeasured"], ["one.tex (pdftex)"])

    def test_an_interrupted_run_keeps_what_it_has(self):
        def measure(slots, doc, *a):
            if doc == "two.tex":
                raise KeyboardInterrupt
            return [[run_of(1)]], []
        with self.assertRaises(KeyboardInterrupt):
            self.release(measure)
        e = json.loads(self.data.read_text())[-1]
        self.assertTrue(e["partial"])
        self.assertEqual(len(e["runs"]), 1)

    def test_a_spent_budget_names_what_is_left(self):
        e = self.release(lambda *a: ([[run_of(1)]], []), budget="-1")
        self.assertEqual(len(e["unmeasured"]), 2)

    def test_unreleased_commits_stay_apart(self):
        entry = lambda commit, version="unreleased": {"version": version, "commit": commit, "date": "1", "runs": []}
        for e in [entry("a"), entry("b"), entry("a"), entry("c", "1.0"), entry("d", "1.0")]:
            bench.merge(self.data, [e])
        self.assertEqual([e["commit"] for e in json.loads(self.data.read_text())], ["b", "a", "d"])

    def test_missing_releases(self):
        data = [{"version": "0.2.10", "date": "2026-01-01", "runs": [1]}, {"version": "0.3.0", "date": "2026-03-01", "runs": []}]
        self.assertEqual(bench_releases.missing(CHANGELOG, data), ["0.2.11", "0.3.0"])

    def test_a_release_compares_to_a_release(self):
        self.data.write_text(json.dumps([{"version": v, "date": d, "runs": []} for v, d in [("1.0", "1"), ("unreleased", "2"), ("1.1", "3")]]))
        self.assertEqual(bench_notes.entry(self.data, "1.1")[1]["version"], "1.0")


if __name__ == "__main__":
    unittest.main()
