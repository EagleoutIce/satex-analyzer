#!/usr/bin/env python3
"""Tests of ci-ran.py and ci-live.py, and that no test file of the tree is left out."""

import functools
import http.server
import importlib.util
import re
import tempfile
import threading
import unittest
from pathlib import Path

ROOT = Path(__file__).parent.parent


def load(name):
    spec = importlib.util.spec_from_file_location(name, Path(__file__).with_name(f"{name}.py"))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


ran, live = load("ci-ran"), load("ci-live")


class Ran(unittest.TestCase):
    def test_an_ignored_or_filtered_test_did_not_run(self):
        with tempfile.TemporaryDirectory() as d:
            log = Path(d, "a.log")
            log.write_text("test a::x ... ok\ntest a::y ... FAILED\ntest a::z ... ignored\ntest a::p - should panic ... ok\n")
            self.assertEqual(ran.ran(log), {"a::x", "a::y", "a::p"})
            results = Path(d, "results.json")
            results.write_text('[{"name": "draw-rank"}]')
            self.assertEqual(ran.ran(results), {"draw-rank"})


class Live(unittest.TestCase):
    def test_what_a_deployment_changed_is_compared(self):
        with tempfile.TemporaryDirectory() as d:
            Path(d, "a").write_text("one")
            Path(d, "b").write_text("two")
            Path(d, "files.sha256").write_text("".join(f"{line}\n" for line in live.digests(d)))
            tested = Path(d, "files.sha256").read_text().splitlines()
            self.assertEqual([t.split("  ")[1] for t in tested], ["a", "b"])
            handler = functools.partial(http.server.SimpleHTTPRequestHandler, directory=d)
            handler.func.log_message = lambda *a: None
            with http.server.ThreadingHTTPServer(("127.0.0.1", 0), handler) as server:
                threading.Thread(target=server.serve_forever, daemon=True).start()
                url = f"http://127.0.0.1:{server.server_port}"
                self.assertEqual(live.check(tested, [], url, (0,))[:2], ([], 3))
                Path(d, "a").write_text("other")
                Path(d, "b").unlink()
                # `b` was live before with this digest: not fetched again
                said, count, _ = live.check(tested, tested[1:], url, (0,))
                self.assertEqual((count, len(said)), (2, 1))
                self.assertIn("a: not the tested file", said[0])
                self.assertIn("files.sha256: not the tested", live.check(tested[:1], tested, url, (0,))[0][0])
                server.shutdown()
        self.assertEqual(live.check([], [], "")[0], ["the list of the tested files is empty"])

    def test_a_broken_internal_link_is_named(self):
        with tempfile.TemporaryDirectory() as d:
            Path(d, "db").mkdir()
            Path(d, "db/index.html").write_text('<a href="../index.html">x</a><a href="https://example.org/no">y</a>')
            Path(d, "index.html").write_text(f'<a href="db/">x</a><a href="{live.SITE}db/#a">y</a><img src="gone.svg"><a href="../up">z</a>'
                                              '<a href="/satex-analyzer/db/index.html">by the host</a><a href="/other/">z</a>')
            self.assertEqual(list(live.broken(d)), ["index.html: gone.svg", "index.html: ../up", "index.html: /other/"])


class Tree(unittest.TestCase):
    def test_every_python_test_file_is_run(self):
        flows = "".join(p.read_text() for p in (ROOT / ".github/workflows").glob("*.yml"))
        globs = [g.replace("*", ".*") for g in re.findall(r"-p '(test_[\w*]*\.py)'", flows)]
        left = [p.name for p in (ROOT / "scripts").glob("test_*.py")
                if not re.search(rf"\b{p.stem}\b", flows) and not any(re.fullmatch(g, p.name) for g in globs)]
        self.assertEqual(left, [])

    def test_every_node_test_file_is_run(self):
        flows = "".join(p.read_text() for p in (ROOT / ".github/workflows").glob("*.yml"))
        left = [p.name for p in (ROOT / "doc/site").glob("*.test.mjs") if f"doc/site/{p.name}" not in flows]
        # `npm test` of the extension takes src/test/*.test.ts, and one without a test would pass
        code = ROOT / "editors/vscode/src"
        left += [str(p.relative_to(ROOT)) for p in code.rglob("*.test.*")
                 if p.parent != code / "test" or p.suffix != ".ts" or not re.search(r"^\s*(test|it)\(", p.read_text(), re.M)]
        self.assertEqual(left, [])

    def test_the_parts_of_a_matrix_cover_the_whole(self):
        for flow in (ROOT / ".github/workflows").glob("*.yml"):
            for found in re.findall(r"(?:shard|part|share): \[([^\]]*)\]", flow.read_text()):
                if parts := [(int(k), int(n)) for k, n in re.findall(r"(\d+)/(\d+)", found)]:
                    self.assertEqual(parts, [(k, parts[0][1]) for k in range(1, parts[0][1] + 1)], flow.name)

    def test_every_download_is_tried_again(self):
        # a mirror that is down for a minute cost a release two hours: each download has its own retries
        kept = {
            "apt-get": r"Acquire::Retries=",
            "curl": r"--retry\b|127\.0\.0\.1",
            "npm install": None,  # npm's own: fetch-retries
            "tlmgr": r"for \w+ in 1 2 3",
            "git clone": r"for \w+ in 1 2 3|--shared",
        }
        commands = re.compile(r"(?<![\w./-])(apt-get|curl|npm install|tlmgr|git clone)(?= (?!-- |ca-certificates|python3|poppler|ffmpeg))")
        flows = [*(ROOT / ".github").rglob("*.yml"), *(ROOT / "scripts").glob("*-ci.sh"), *(ROOT / "scripts").glob("ci-*.sh")]
        left = []
        for p in flows:
            for line in p.read_text().replace("\\\n", " ").splitlines():
                code = re.sub(r"(^|\s)#.*", "", line)
                for found in commands.finditer(code):
                    if (again := kept[found[1]]) and not re.search(again, code):
                        left.append(f"{p.relative_to(ROOT)}: {line.strip()[:120]}")
        # the database's and the site's own requests go through pkgdb/web.py, which asks again
        for p in [*(ROOT / "scripts/pkgdb").glob("*.py"), ROOT / "doc/site/build.py"]:
            asks = re.findall(r".*(?:urlopen|build_opener|urlretrieve)\(.*", p.read_text()) if p.name != "web.py" else []
            left += [f"{p.relative_to(ROOT)}: {a.strip()}" for a in asks if "127.0.0.1" not in a]
        self.assertEqual(left, [])

    def test_every_rust_test_target_is_run(self):
        script = (ROOT / "scripts/ci-test.sh").read_text()
        for top in [ROOT, *ROOT.glob("crates/*")]:
            for p in [*top.glob("tests/*.rs"), *top.glob("tests/*/main.rs")]:
                name = p.parent.name if p.name == "main.rs" else p.stem
                self.assertRegex(script, rf"--test {name}\b", str(p))

    def test_every_rust_file_is_a_module(self):
        # rustc says nothing of a file no `mod` names: its tests would not exist
        for top in [ROOT / "tests/it", *ROOT.glob("crates/*/src"), ROOT / "src"]:
            if not top.is_dir():
                continue
            files = list(top.rglob("*.rs"))
            code = "".join(p.read_text(errors="replace") for p in files)
            named = set(re.findall(r"\bmod\s+(?:r#)?(\w+)\s*;", code))
            paths = {Path(p).name for p in re.findall(r'(?:path\s*=|include!\()\s*"([^"]+\.rs)"', code)}
            left = []
            for p in files:
                stem = p.parent.name if p.name == "mod.rs" else p.stem
                if p.name not in ("main.rs", "lib.rs", *paths) and "bin" not in p.parts and stem not in named:
                    left.append(str(p.relative_to(ROOT)))
            self.assertEqual(left, [])


if __name__ == "__main__":
    unittest.main()
