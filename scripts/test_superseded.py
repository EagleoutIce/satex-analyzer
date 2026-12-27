"""python3 -m unittest discover -s scripts -p 'test_superseded.py'"""

import unittest

from pkgdb import superseded

NAMES = {
    n.lower(): n
    for n in (
        "caption",
        "caption2",
        "datetime",
        "datetime2",
        "ocgx2",
        "fixocgx",
        "mdwlist",
        "enumerate",
        "enumitem",
        "a1",
        "b1",
        "c1",
        "tgheros",
        "qswiss",
    )
}


class Superseded(unittest.TestCase):
    def test_descriptions(self):
        said = lambda n, t: superseded.described(n, t, NAMES)
        self.assertEqual(
            said("caption", "It does much. The package supersedes caption2."),
            [("caption2", "caption", "the description of caption", "")],
        )
        self.assertEqual(
            said("datetime", "This package is now obsolete and has been replaced by datetime2."),
            [("datetime", "datetime2", "its description", "")],
        )
        self.assertEqual(
            [e[0] for e in said("enumitem", "It supersedes both enumerate and mdwlist (providing more).")],
            ["enumerate", "mdwlist"],
        )
        self.assertEqual(
            said("a1", "As of May 2017, this has been superseded by its official successor b1.")[0][:4],
            ("a1", "b1", "its description", "2017"),
        )
        self.assertEqual(said("a1", "The package aims to supersede b1. Use it instead of c1."), [])

    def test_a_true_contradiction_has_no_direction(self):
        self.assertEqual(
            superseded.settled(
                [
                    ("a1", "b1", "its description", ""),
                    ("b1", "a1", "its description", ""),
                    ("c1", "a1", "the description of a1", ""),
                ],
            ),
            ({"c1": ("a1", "", ["the description of a1"])}, ["a1", "b1"]),
        )

    def test_a_chain_leads_to_its_end(self):
        got, _ = superseded.settled([("a1", "b1", "its description", ""), ("b1", "c1", "its description", "2017")])
        self.assertEqual({k: v[:2] for k, v in got.items()}, {"a1": ("c1", "2017"), "b1": ("c1", "2017")})


if __name__ == "__main__":
    unittest.main()
