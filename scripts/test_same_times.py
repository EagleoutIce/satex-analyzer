import os
import pathlib
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(__file__))
from same_times import same_times


class SameTimes(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.a, self.b = (pathlib.Path(self.tmp.name, n) for n in "ab")
        for tree, age in ((self.a, 1000), (self.b, 500)):
            for name, text in (("src/same.rs", "x"), ("src/edited.rs", tree.name), ("gone/one.rs", ""), ("target/t", "")):
                (tree / name).parent.mkdir(parents=True, exist_ok=True)
                (tree / name).write_text(text)
            for path in [*tree.rglob("*"), tree]:
                os.utime(path, (age, age))

    def time(self, name):
        return (self.b / name).stat().st_mtime

    def test_only_the_same_content_takes_the_older_time(self):
        self.assertEqual(same_times(str(self.a), str(self.b)), 1)
        self.assertEqual((self.time("src/same.rs"), self.time("src")), (1000, 1000))
        # Older than FROM's build, yet never built: it must count as new.
        self.assertGreater(self.time("src/edited.rs"), 1000)
        self.assertEqual(self.time("target/t"), 500)

    def test_a_folder_that_lists_other_names_counts_as_changed(self):
        (self.b / "gone/one.rs").unlink()
        (self.b / "src/new.rs").write_text("")
        same_times(str(self.a), str(self.b))
        for name in ("gone", "src", "src/new.rs"):
            self.assertGreater(self.time(name), 1000, name)
        self.assertEqual(self.time("src/same.rs"), 1000)


if __name__ == "__main__":
    unittest.main()
