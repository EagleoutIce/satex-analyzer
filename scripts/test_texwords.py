"""The text index of a few made-up packages."""
import json, unittest

import texwords


class Words(unittest.TestCase):
    def test_stem(self):
        want = "drawing draw, trees tre, formulas formula, columns column, bibliographies bibliography, styles styl, chess chess, setting set, boxes box, analysis analysis, filling fill, agreed agr"
        for pair in want.split(", "):
            word, stem = pair.split()
            self.assertEqual(texwords.stem(word), stem, word)

    def test_index(self):
        manual = "The turtle walks along the grid of squares and draws them. Gluedwordsofapdf stand here once more."
        texts = {"a": {"readme": [["README.md", "# Turtle\n\nDraws turtles on a hexagonal grid."]], "manual": [["a.pdf", 1, manual]]},
                 "b": {"long": "A grid of boxes for the page that walks.", "commands": [["\\grid", "sets the spacing between boxes"]]}}
        files = texwords.index([("a", "turtle graphics", ["maths"]), ("b", "", [])], texts, {})
        self.assertIn("hexagonal", files["words.json"].split())
        self.assertNotIn("gluedwordsofapdf", files["words.json"])
        all_of = {s: at for n, shard in files.items() if n.startswith("w-") for s, at in shard.items()}
        self.assertEqual(all_of["turtl"], [0, 9])
        self.assertEqual(all_of["grid"], [0, 6, 1, 6])
        self.assertEqual(all_of["spac"], [1, 5])
        self.assertEqual(files["t/b.json"], [["readme", "description", "A grid of boxes for the page that walks."], ["command", "\\grid", "sets the spacing between boxes"]])
        self.assertEqual(files["t/a.json"][0], ["readme", "README.md", "Draws turtles on a hexagonal grid."])
        self.assertEqual(files["t/a.json"][-1][:2], ["manual", "a.pdf, page 1"])
        json.dumps(files)

    def test_passages(self):
        long = " ".join(f"This is sentence number {'x' * (i % 7)} of a long text." for i in range(40))
        self.assertTrue(all(len(p) <= texwords.PASSAGE for p in texwords.passages(long + "\n\n" + "word " * 200)))
        self.assertEqual(texwords.passages("1 2 3 4 5 6 7 8 9 10 11 12 13 14 15"), [])


if __name__ == "__main__":
    unittest.main()
