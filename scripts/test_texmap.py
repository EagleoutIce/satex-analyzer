import unittest

import texmap


class Map(unittest.TestCase):
    used = {"base": 90, "color": 80, "draw": 60, "plots": 50, "alone": 40, "rare": 1}
    loads = {"draw": ["color", "base"], "plots": ["draw", "color"], "color": ["base"], "base": ["draw"], "alone": ["elsewhere"]}

    def test_a_package_stands_above_what_it_loads(self):
        m = texmap.place(self.used, self.loads, most=5)
        self.assertEqual(m["nodes"], ["base", "color", "draw", "plots"], "nothing on the map touches the fifth")
        for columns, rows, at in m["at"]:
            y = {n: p[1] for n, p in zip(m["nodes"], at)}
            self.assertTrue(y["plots"] < y["draw"] < y["color"], (columns, y))
            self.assertTrue(all(0 < x < columns and 0 <= r < rows for x, r in at))

    def test_an_edge_others_say_already_is_kept_apart(self):
        m = texmap.place(self.used, self.loads, most=5)
        at = m["nodes"].index
        self.assertIn([at("plots"), at("draw")], m["edges"])
        self.assertIn([at("plots"), at("color")], m["more"])

    def test_no_two_packages_in_one_place_and_no_row_too_long(self):
        used = {f"p{i}": 100 - i for i in range(60)}
        loads = {f"p{i}": [f"p{j}" for j in range(0, i, 7)] for i in range(60)}
        m = texmap.place(used, loads)
        for columns, rows, at in m["at"]:
            spots = [tuple(p) for p in at if p]
            self.assertEqual(len(spots), len(set(spots)))
            for r in range(rows):
                xs = sorted(x for x, y in spots if y == r)
                self.assertTrue(0 < len(xs) <= columns and all(b - a >= .99 for a, b in zip(xs, xs[1:])), (columns, r, xs))
        self.assertEqual(m, texmap.place(used, loads))


if __name__ == "__main__":
    unittest.main()
