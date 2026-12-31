import os
import pathlib
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(__file__))
import likely

SOURCE = """const SIZE: u32 = 1;

fn glue(x: u32) -> u32 {
    x + 1
}

impl Page {
    pub(crate) fn break_page(&self) {
        go(self);
    }
}
"""


class Likely(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.addCleanup(os.chdir, os.getcwd())
        os.chdir(tmp.name)
        self.git("init", "-q")
        # Three commits that change exec.rs with pages.rs, one of another file with fonts.rs.
        for n in range(3):
            self.write("crates/core/src/exec.rs", SOURCE + f"// {n}\n")
            self.write("tests/it/pages.rs", "\n".join(f"#[test]\nfn p{i}() {{\n}}\n" for i in range(n + 1)))
            self.commit()
        self.write("crates/tex/src/otf.rs", "fn read() {\n}\n")
        self.write("tests/it/fonts.rs", "#[test]\nfn f0() {\n    go();\n}\n\nfn helper() {\n    x();\n}\n")
        self.write("tests/it/support.rs", "pub fn dir() {\n}\n")
        self.commit()
        self.tests = ["fonts::f0", "fonts::glue_of_a_font", "pages::p0", "pages::p1", "pages::p2"]
        self.tests += [f"other::t{i}" for i in range(60)]

    def git(self, *args):
        subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@example.org", *args], check=True, capture_output=True)

    def write(self, name, text):
        pathlib.Path(name).parent.mkdir(parents=True, exist_ok=True)
        pathlib.Path(name).write_text(text)

    def commit(self):
        self.git("add", ".")
        self.git("commit", "-qm", "x")

    def pick(self, *changed, coverage=None, seconds={}, most=2400):
        return likely.pick("HEAD", seconds, coverage, self.tests, list(changed), most=most)

    def test_the_function_around_a_line(self):
        lines = SOURCE.splitlines()
        self.assertEqual([likely.enclosing(lines, i) for i in (0, 2, 3, 4, 5, 6, 8, 10)], ["", "glue", "glue", "glue", "", "", "break_page", ""])

    def test_modules_that_changed_with_the_file_come_first(self):
        self.write("crates/core/src/exec.rs", SOURCE.replace("go(self)", "stop(self)"))
        chosen, unknown = self.pick("crates/core/src/exec.rs")
        self.assertEqual({t.split("::")[0] for t in chosen[:3]}, {"pages"})
        self.assertEqual(unknown, [])

    def test_words_of_the_change_and_cheap_tests_come_first(self):
        self.write("crates/tex/src/otf.rs", "fn read() {\n    glue();\n}\n")
        self.assertEqual(self.pick("crates/tex/src/otf.rs")[0][0], "fonts::glue_of_a_font")
        dear = {"fonts::glue_of_a_font": 500.0}
        self.assertEqual(self.pick("crates/tex/src/otf.rs", seconds=dear)[0][0], "fonts::f0")
        self.assertNotIn("fonts::glue_of_a_font", self.pick("crates/tex/src/otf.rs", seconds=dear, most=100)[0])

    def test_a_changed_test_runs_first_and_alone(self):
        self.write("tests/it/fonts.rs", pathlib.Path("tests/it/fonts.rs").read_text().replace("go()", "stop()"))
        self.assertEqual(self.pick("tests/it/fonts.rs"), (["fonts::f0"], []))

    def test_a_changed_helper_runs_its_module_or_is_unknown(self):
        self.write("tests/it/fonts.rs", pathlib.Path("tests/it/fonts.rs").read_text().replace("x()", "y()"))
        self.assertEqual({t.split("::")[0] for t in self.pick("tests/it/fonts.rs")[0][:2]}, {"fonts"})
        self.write("tests/it/support.rs", "pub fn dir() {\n    x();\n}\n")
        self.assertEqual(self.pick("tests/it/support.rs")[1], ["tests/it/support.rs"])

    def test_a_new_source_file_is_unknown(self):
        self.write("crates/core/src/new.rs", "fn new() {\n}\n")
        self.assertEqual(self.pick("crates/core/src/new.rs")[1], ["crates/core/src/new.rs"])

    def test_a_map_puts_the_tests_that_run_the_function_first(self):
        file = "crates/core/src/exec.rs"
        likely.write("map", self.tests, {f"{file}:break_page": {4}, f"{file}:glue": set(range(60))})
        self.assertEqual(likely.read("map")[1], {f"{file}:break_page": {4}, f"{file}:glue": set(range(60))})
        self.write(file, SOURCE.replace("go(self)", "stop(self)"))
        self.assertEqual(self.pick(file, coverage="map")[0][0], "pages::p2")
        # A constant has no function: whoever runs the file.
        self.write(file, SOURCE.replace("= 1", "= 2"))
        self.assertEqual(set(self.pick(file, coverage="map")[0][-5:]), {f"other::t{i}" for i in range(55, 60)})


if __name__ == "__main__":
    unittest.main()
