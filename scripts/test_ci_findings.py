#!/usr/bin/env python3
"""Tests of ci-findings.py: each form of a fault, from lines as the logs have them."""

import importlib.util
import unittest
from pathlib import Path

spec = importlib.util.spec_from_file_location("ci_findings", Path(__file__).with_name("ci-findings.py"))
ci = importlib.util.module_from_spec(spec)
spec.loader.exec_module(ci)


def found(*lines, failed=True):
    return ci.faults("\n".join(f"2026-12-30T01:02:03.1234567Z {line}" for line in lines), failed)


class Findings(unittest.TestCase):
    def test_rust_test_with_its_panic(self):
        got = found(
            "test lsp::a ... ok", "test lsp::b ... FAILED", "test lsp::known ... FAILED", "failures:", "---- lsp::b stdout ----",
            "thread 'lsp::b' (7) panicked at tests/it/lsp.rs:12:5:", "want 1, got 2", "note: run with `RUST_BACKTRACE=1`",
            "test result: FAILED.", "known red: lsp::known ", "##[error]Process completed with exit code 1.")
        self.assertEqual(got, [("test lsp::b", ["tests/it/lsp.rs:12", "want 1, got 2"])])

    def test_dead_binary(self):
        self.assertEqual(found("thread 'x' has overflowed its stack")[0][0], "the test binary died")

    def test_every_compiler_error(self):
        got = found("error[E0308]: mismatched types", "  --> src/a.rs:3:4", "error: unused import", "  --> src/b.rs:1:5", "error: could not compile `x` (lib)")
        self.assertEqual(got, [("error[E0308]: mismatched types", ["src/a.rs:3:4"]), ("error: unused import", ["src/b.rs:1:5"])])

    def test_browser_scenarios_and_their_reasons(self):
        got = found("pass        a 1.0 s", "FAIL        key-panes 15.1 s", "    step 2: no key code for F6", "    (perf: slow)", "pass        b 1.0 s")
        self.assertEqual(got, [("key-panes", ["step 2: no key code for F6"])])

    def test_python_test(self):
        got = found("=" * 70, "FAIL: test_x (test_a.B.test_x)", "-" * 70, "Traceback (most recent call last):",
                    '  File "/w/scripts/test_a.py", line 9, in test_x', "AssertionError: 1 != 2", "Ran 3 tests in 0.1s")
        self.assertEqual(got, [("test_x (test_a.B.test_x)", ["AssertionError: 1 != 2", 'File "/w/scripts/test_a.py", line 9, in test_x'])])

    def test_a_fault_of_a_green_job_counts(self):
        self.assertEqual(found("FAIL LuaTeX kernel reaches no limit", failed=False), [("LuaTeX kernel reaches no limit", [])])

    def test_colors_and_the_text_of_a_step_are_no_fault(self):
        self.assertEqual(found("##[group]Run x", "FAIL        shown 1 s", "##[endgroup]", "\x1b[32mok\x1b[0m", failed=False), [])

    def test_an_unknown_form_shows_the_end_of_the_step(self):
        got = found("doing", "it broke", "##[error]Process completed with exit code 2.", "Post job cleanup.")
        self.assertEqual(got[0][1], ["doing", "it broke"])

    def test_report_names_each_job(self):
        text = ci.report([("Lint", "failure", [("error: x", ["a.rs:1"])]), ("Checks", "success", [("y", [])])])
        self.assertIn("## 2 faults in 2 jobs", text)
        self.assertIn("| Checks | green, yet | 1 |", text)


if __name__ == "__main__":
    unittest.main()
