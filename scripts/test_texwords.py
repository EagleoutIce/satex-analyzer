"""The text index of a few made-up packages."""

import json
import unittest
import unittest.mock
from pathlib import Path

import texwords


class Words(unittest.TestCase):
    def test_stem(self):
        want = "drawing draw, trees tre, formulas formula, columns column, bibliographies bibliography, styles styl, chess chess, setting set, boxes box, analysis analysis, filling fill, agreed agr"
        for pair in want.split(", "):
            word, stem = pair.split()
            self.assertEqual(texwords.stem(word), stem, word)

    def test_index(self):
        manual = "The turtle walks along the grid of squares and draws them. Gluedwordsofapdf stand here once more."
        manuals = {"a": texwords.noted("# Turtle\n\nDraws turtles on a hexagonal grid.", manual, "a.pdf")}
        commands = [["\\grid", "sets the spacing between boxes"]]
        texts = {"b": {"long": "A grid of boxes for the page that walks.", "commands": commands}}
        files = texwords.index([("a", "turtle graphics", ["maths"]), ("b", "", [])], manuals, texts, {})
        all_of = files["w/.json"]
        self.assertIn("hexagonal", all_of)
        self.assertNotIn("gluedwordsofapdf", all_of)
        self.assertEqual(all_of["turtl"], [0, 9])
        self.assertEqual(all_of["grid"], [1, 7, 0, 6])
        self.assertEqual(all_of["spac"], [1, 5])
        self.assertEqual(files["t/a.json"], [("manual", "a.pdf", "")])
        self.assertEqual(
            files["t/b.json"],
            [
                ("description", "", "A grid of boxes for the page that walks."),
                ("command", "\\grid", "sets the spacing between boxes"),
            ],
        )

    def test_what_is_noted_of_a_manual(self):
        found = texwords.noted("Use \\first.", "a rule, a rule, a rule\n\\often and \\often", "a.pdf")
        self.assertEqual(found["told"], ["\\often", "\\first"])
        self.assertEqual(found["stems"], {"6": "first", "2": "rul", "1": "often"})

    def test_a_word_of_one_manual_alone_is_dropped(self):
        manuals = {name: texwords.noted("", f"grid {name * 3}", "") for name in ("x", "y")}
        manuals["z"] = texwords.noted("grid zzz", "", "")
        stems = {name: of["stems"] for name, of in texwords.shared(manuals).items()}
        self.assertEqual(stems, {"x": {"1": "grid"}, "y": {"1": "grid"}, "z": {"6": "grid zzz"}})

    def test_the_manual_is_the_described_pdf_or_the_one_with_most_commands(self):
        texts = {"map.pdf": "\\one", "guide.pdf": "\\one \\two"}
        with unittest.mock.patch("texwords.text_of", lambda path: texts[path.name]):
            paths = [Path("map.pdf"), Path("guide.pdf")]
            self.assertEqual(texwords.manual_of(paths, described=False)[0], "guide.pdf")
            self.assertEqual(texwords.manual_of(paths, described=True)[0], "map.pdf")

    def test_passages(self):
        long = " ".join(f"This is sentence number {'x' * (i % 7)} of a long text." for i in range(40))
        self.assertTrue(all(len(p) <= texwords.PASSAGE for p in texwords.passages(long + "\n\n" + "word " * 200)))
        self.assertEqual(texwords.passages("1 2 3 4 5 6 7 8 9 10 11 12 13 14 15"), [])


if __name__ == "__main__":
    unittest.main()
