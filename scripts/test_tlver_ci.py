"""`pack` and `publish` of tlver-ci.sh, with a `satex` that only writes the pack and a `gh` that takes no empty file."""

import os
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("tlver-ci.sh").resolve()
SATEX = '#!/bin/sh\necho "$*" >> calls\n[ "$3" != pack ] || ls cache/tlver/local > "$4"\n'
GH = """#!/bin/sh
echo "$*" >> gh-calls
[ "$2" != view ] || exit 1
for file; do [ ! -e "$file" ] || [ -s "$file" ] || { echo "HTTP 400: $file is empty"; exit 1; }; done
"""
HEADING = "# year and image of each finished release"


class Pack(unittest.TestCase):
    def pack(self, files, publish=False):
        with tempfile.TemporaryDirectory() as home:
            home = Path(home)
            for name, text in {"satex": SATEX, "bin/gh": GH, "last/tlver-base.ids": "2019 old\n", **files}.items():
                path = home / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(text)
            for tool in ("satex", "bin/gh"):
                (home / tool).chmod(0o755)
            (home / "cache/tlver/local").mkdir(parents=True)
            env = {"PATH": f"{home}/bin:{os.environ['PATH']}", "TAG": "tlver-5", "PUBLISHED": "false"}
            for step in ["pack", "publish"] if publish else ["pack"]:
                subprocess.run(["bash", SCRIPT, step], cwd=home, env=env, check=True, stdin=subprocess.DEVNULL, timeout=60)
            read = lambda name: (home / name).read_text().split("\n")[:-1]
            return read("tlver-base.ids"), read("tlver-base.tlp"), read("calls")

    def test_without_a_layer_the_last_base_is_packed(self):
        ids, packed, calls = self.pack({})
        self.assertEqual((ids, packed), ([HEADING, "2019 old"], []))
        self.assertEqual(calls[:2], ["cache tlver build", "cache tlver pack tlver-base.tlp"])

    def test_a_part_cut_off_counts_for_what_it_left(self):
        whole = {f"layers/layer-2020-{n}/{f}": "2020 new\n" for n in "123" for f in ("id", "blobs.2020-10-01.tlb", "2020.shard")}
        ids, packed, _ = self.pack({**whole, "layers/layer-2021-1/blobs.2021-11-15.tlb": "", "layers/layer-2022-1/tlpdb-2022.gz": ""})
        self.assertEqual(ids, [HEADING, "2019 old", "2020 new"])
        self.assertEqual(packed, ["2020.shard", *(f"layer-2020-{n}.2020-10-01.tlb" for n in "123"), "layer-2021-1.2021-11-15.tlb"])

    def test_what_is_known_is_published_before_a_release_is_done(self):
        for before in ("", HEADING + "\n"):
            ids, _, _ = self.pack({"last/tlver-base.ids": before, "layers/layer-2021-1/2021.shard": "runs"}, publish=True)
            self.assertEqual(ids, [HEADING])


if __name__ == "__main__":
    unittest.main()
