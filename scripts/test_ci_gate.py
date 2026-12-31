#!/usr/bin/env python3
"""Tests of ci-gate.py with made-up results."""

import contextlib
import gzip
import importlib.util
import io
import json
import tempfile
import unittest
from pathlib import Path
from unittest import mock

spec = importlib.util.spec_from_file_location("ci_gate", Path(__file__).with_name("ci-gate.py"))
gate = importlib.util.module_from_spec(spec)
spec.loader.exec_module(gate)

WANT = [("alive", True), ("a", False), ("b", False)]
GREEN = {"alive": "pass", "a": "pass", "b": "pass"}


def judged(before, **now):
    _, blocks, red = gate.judge(WANT, before, {"alive": "pass", "a": "pass", "b": "pass"} | now)
    return [b.split(":")[0] for b in blocks], red


class Gate(unittest.TestCase):
    def test_better(self):
        self.assertEqual(judged(GREEN | {"a": "fail"}), ([], []))

    def test_worse_blocks_by_name(self):
        self.assertEqual(judged(GREEN, a="fail"), (["a"], ["a"]))
        self.assertEqual(judged(GREEN | {"a": "flaky"}, a="known"), (["a"], []))

    def test_red_on_both_deploys_and_stays_red(self):
        self.assertEqual(judged(GREEN | {"a": "fail"}, a="fail"), ([], ["a"]))

    def test_new_or_renamed_without_an_earlier_result_does_not_block(self):
        self.assertEqual(judged({"alive": "pass", "old-a": "pass", "b": "pass"}, a="fail"), ([], ["a"]))

    def test_missing_file_blocks_only_a_broken_site(self):
        self.assertEqual(judged({}, a="fail"), ([], ["a"]))
        self.assertEqual(judged({}, alive="fail"), (["alive"], ["alive"]))

    def test_did_not_run_is_failed(self):
        _, blocks, red = gate.judge(WANT, GREEN, {"alive": "pass", "a": "pass"})
        self.assertEqual((blocks, red), (["b: passes on the live site, now: did not run"], ["b"]))
        self.assertEqual(len(gate.judge(WANT, {}, {})[1]), 1)
        self.assertEqual(gate.judge([("a", False)], {}, {"a": "pass"})[1], ["no scenario says whether the site works"])

    def test_results_of_a_run(self):
        with tempfile.TemporaryDirectory() as d:
            path = Path(d, "results.json")
            path.write_text(json.dumps([{"name": n, "status": s} for n, s in
                                        [("p", "pass"), ("f", "FAIL"), ("y", "FLAKY"), ("k", "known-red"), ("g", "green-known")]]))
            self.assertEqual(gate.statuses([path]), {"p": "pass", "f": "fail", "y": "flaky", "k": "known", "g": "pass"})

    def test_one_decision_of_scenarios_and_names(self):
        with tempfile.TemporaryDirectory() as d:
            before, site = Path(d, "before"), Path(d, "site")
            before.mkdir()
            site.mkdir()
            Path(d, "want").write_text("alive alive\n")
            Path(d, "results.json").write_text('[{"name": "alive", "status": "pass"}]')
            argv = ["", f"{d}/want", str(before), str(site), f"{d}/results.json"]

            def decide(new, live, **env):
                gate.site_names.write(site, {})
                (site / "names.json.gz").write_bytes(gzip.compress(json.dumps(new).encode()))
                if live is not None:
                    (before / "names.json.gz").write_bytes(gzip.compress(json.dumps(live).encode()))
                with mock.patch.object(gate.sys, "argv", argv), mock.patch.dict(gate.os.environ, env, clear=True), \
                        contextlib.redirect_stdout(io.StringIO()) as said, self.assertRaises(SystemExit) as end:
                    gate.main()
                return end.exception.code, said.getvalue()

            self.assertEqual(decide({"pages": []}, None)[0], 0)  # no names live: nothing to lose
            self.assertEqual(decide({"pages": ["a", "b"]}, {"pages": ["a"]})[0], 0)
            code, said = decide({"pages": ["a"]}, {"pages": ["a", "gone.html"]})
            self.assertEqual(code, 1)
            self.assertIn("| blocked by | 1 | pages: 1 names of the live site are gone, gone.html |", said)
            # only what is named may go, and it is said
            code, said = decide({"pages": ["a"]}, {"pages": ["a", "gone.html"]}, REMOVED="gone.html, never.html")
            self.assertEqual(code, 0)
            self.assertIn("| removed on purpose | 1 | gone.html |", said)
            self.assertEqual(decide({"pages": ["a"]}, {"pages": ["a", "gone.html", "x"]}, REMOVED="gone.html")[0], 1)


if __name__ == "__main__":
    unittest.main()
