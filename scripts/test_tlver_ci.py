"""`pack` of tlver-ci.sh, with a `satex` that only writes the pack."""

import os
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("tlver-ci.sh").resolve()
SATEX = '#!/bin/sh\necho "$*" >> calls\n[ "$3" != pack ] || ls cache/tlver/local > "$4"\n'


class Pack(unittest.TestCase):
    def pack(self, files):
        with tempfile.TemporaryDirectory() as home:
            home = Path(home)
            for name, text in {"satex": SATEX, "last/tlver-base.ids": "2019 old\n", **files}.items():
                path = home / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(text)
            (home / "satex").chmod(0o755)
            (home / "cache/tlver/local").mkdir(parents=True)
            subprocess.run(["bash", SCRIPT, "pack"], cwd=home, env={"PATH": os.environ["PATH"]}, check=True, stdin=subprocess.DEVNULL, timeout=60)
            read = lambda name: (home / name).read_text().split("\n")[:-1]
            return read("tlver-base.ids"), read("tlver-base.tlp"), read("calls")

    def test_without_a_layer_the_last_base_is_packed(self):
        ids, packed, calls = self.pack({})
        self.assertEqual((ids, packed), (["2019 old"], []))
        self.assertEqual(calls[:2], ["cache tlver build", "cache tlver pack tlver-base.tlp"])

    def test_a_part_cut_off_counts_for_what_it_left(self):
        whole = {f"layers/layer-2020-{n}/{f}": "2020 new\n" for n in "123" for f in ("id", "blobs.2020-10-01.tlb", "2020.shard")}
        ids, packed, _ = self.pack({**whole, "layers/layer-2021-1/blobs.2021-11-15.tlb": "", "layers/layer-2022-1/tlpdb-2022.gz": ""})
        self.assertEqual(ids, ["2019 old", "2020 new"])
        self.assertEqual(packed, ["2020.shard", *(f"layer-2020-{n}.2020-10-01.tlb" for n in "123"), "layer-2021-1.2021-11-15.tlb"])


if __name__ == "__main__":
    unittest.main()
