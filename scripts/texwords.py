#!/usr/bin/env python3
"""The Database's text index: which packages' README, manual, descriptions and commands hold a word.

    texwords.py --tree 2026=/usr/local/texlive/2026 --lists FOLDER --out FOLDER

reads the READMEs and manuals (`pdftotext` for PDFs) and keeps [`noted`] of them in `FOLDER/manuals-YEAR.json.gz`; a
second call goes on. [`index`] makes the files `w/` ([`letters`]) and t/NAME.json of it. The browser stems a query as
[`stem`] does.
"""

import argparse
import collections
import concurrent.futures
import gzip
import json
import re
import subprocess
import sys
import unicodedata
from pathlib import Path

from pkgdb import letters, tlpdb
from pkgdb.begin import satex_of, satex_option

ROWS, COMMON, PASSAGE = 400, 2000, 300
NAMED, DESCRIBED, README, COMMAND = 9, 7, 6, 5
OFTEN = (3, 10, 30)
PAGES, SECONDS, READMES = 60, 60, 2  # of a manual, for a manual, per package
PDFS = 6  # of a package, of which one is its manual
TOLD = 100  # commands of a package
STOP = frozenset("the and for with this that from are can not you use package latex tex file command".split())


def stem(w):
    """A lower-case word of a-z cut to its stem: the first rule that leaves three letters, then a final `e`."""
    rules = (
        ("ies", "y", True),
        ("sses", "ss", True),
        ("ing", "", True),
        ("ed", "", True),
        ("es", "", w[:-2].endswith(("s", "x", "z", "ch", "sh"))),
        ("s", "", not w.endswith(("ss", "us", "is"))),
    )
    for ending, new, holds in rules:
        cut = w[: len(w) - len(ending)] + new
        if holds and w.endswith(ending) and len(cut) >= 3:
            if ending in ("ing", "ed") and cut[-1] == cut[-2] and cut[-1] not in "aeioulsz" and len(cut) > 3:
                cut = cut[:-1]
            w = cut
            break
    return w[:-1] if w.endswith("e") and len(w) > 3 else w


def words(text):
    text = "".join(c for c in unicodedata.normalize("NFKD", text) if not unicodedata.combining(c))
    return [s for w in re.findall(r"[a-z]{3,}", text.lower()) if w not in STOP and (s := stem(w)) not in STOP]


def passages(text):
    """`text` in pieces of at most [`PASSAGE`] characters, cut at paragraphs, sentences, then words."""
    out = []
    for paragraph in re.split(r"\n\s*\n", text):
        paragraph = re.sub(r"\s+", " ", re.sub(r"https?://\S+", "", paragraph)).strip(" #*=-_~`|>")
        now = ""
        for piece in re.split(r"(?<=[.!?:;]) ", paragraph):
            while len(piece) > PASSAGE:
                at = piece.rfind(" ", 0, PASSAGE)
                at = at if at > 0 else PASSAGE
                out += [now, piece[:at]]
                now, piece = "", piece[at:].strip()
            if len(now) + len(piece) + 1 > PASSAGE:
                out.append(now)
                now = piece
            else:
                now = f"{now} {piece}".strip()
        out.append(now)
    # tables of numbers and code samples say nothing
    return [p for p in out if len(p) > 20 and sum(c.isalpha() or c == " " for c in p) > 0.7 * len(p)]


def index(rows, manuals, texts, topic_names):
    """`rows` [(name, short, topics)], `manuals` {name: [`noted`]}, `texts` {name: {"long": text, "commands": [[name,
    text]]}}. The files of the index, by name."""
    packages = collections.defaultdict(dict)  # stem -> {row: weight}
    firm, files = set(), {}  # stems a text other than a manual has
    for i, (name, short, topics) in enumerate(rows):
        noted_, of = manuals.get(name, {}), texts.get(name, {})
        long, commands = of.get("long", ""), of.get("commands", [])
        weights = {s: int(weight) for weight, stems in noted_.get("stems", {}).items() for s in stems.split()}
        for weight, text in (
            (COMMAND, " ".join(text for _, text in commands)),
            (DESCRIBED, long),
            (NAMED, f"{name} {short} " + " ".join(topic_names.get(t, t) for t in topics)),
        ):
            weights |= {s: max(weight, weights.get(s, 0)) for s in words(text)}
        firm |= {s for s, weight in weights.items() if weight >= COMMAND}
        for s, weight in weights.items():
            packages[s][i] = weight
        said = [("description", "", p) for p in passages(long)]
        said += [("command", command, p) for command, text in commands for p in passages(text)]
        # what only the manual says is not quoted, it is named
        said += [("manual", noted_["manual"], "")] if noted_.get("manual") else []
        if said:
            files[f"t/{name.replace('/', '~')}.json"] = said
    kept = {s: at for s, at in packages.items() if len(at) <= COMMON and (len(at) > 1 or s in firm)}
    first = lambda at: sorted(at.items(), key=lambda x: (-x[1], x[0]))[:ROWS]
    posts = {s: [n for pair in first(at) for n in pair] for s, at in kept.items()}
    return files | letters.split("w", posts, lambda s: -len(kept[s]))


def commands_in(text):
    return collections.Counter(re.findall(r"\\[A-Za-z]+", text))


def noted(readme, manual, file):
    """What is kept of the texts of a package: `stems` `{weight: stems}`, `told` the commands they name, the most named
    first, and `manual`, its file."""
    count = collections.Counter(words(manual))
    weights = {s: 1 + sum(n >= often for often in OFTEN) for s, n in count.items()} | dict.fromkeys(
        words(readme), README
    )
    by_weight = collections.defaultdict(list)
    for s in sorted(weights):
        by_weight[str(weights[s])].append(s)
    told = [name for name, _ in commands_in(f"{readme} {manual}").most_common(3 * TOLD)]
    return {"stems": {weight: " ".join(stems) for weight, stems in by_weight.items()}, "told": told, "manual": file}


def shared(manuals):
    """`manuals` without the words of a single manual, which are mostly a formula or two words in one."""
    count = collections.Counter(s for of in manuals.values() for text in of["stems"].values() for s in text.split())
    keep = lambda weight, text: " ".join(s for s in text.split() if count[s] > 1 or int(weight) == README)
    return {
        name: of | {"stems": {w: kept for w, text in of["stems"].items() if (kept := keep(w, text))}}
        for name, of in manuals.items()
        if of["stems"]
    }


def text_of(pdf):
    """The first pages of a PDF, "" where they take too long."""
    call = ["pdftotext", "-q", "-l", str(PAGES), "-enc", "UTF-8", str(pdf), "-"]
    try:
        got = subprocess.run(call, capture_output=True, timeout=SECONDS, check=False)
    except subprocess.TimeoutExpired:
        return ""
    # the PDF's hyphens at line ends, its ligatures by NFKC
    text = unicodedata.normalize("NFKC", got.stdout.decode(errors="replace"))
    return re.sub(r"(?<=[a-z])-\n(?=[a-z])", "", text)


def manual_of(paths, described):
    """`(file name, text)` of the manual among the PDFs: the first where the catalogue describes it, else the one that
    names the most commands."""
    texts = [(path.name, text_of(path)) for path in paths[: 1 if described else PDFS]]
    return max(texts, key=lambda of: len(commands_in(of[1])), default=("", ""))


def read(tree, p):
    """[`noted`] of the package `p` of the release installed at `tree`."""
    place = {}
    for path, _ in p["docs"]:
        at = tree / "texmf-dist" / path.removeprefix("texmf-dist/")
        if at.is_file():
            place.setdefault(at.name, at)
    readmes = [at for name, at in place.items() if re.fullmatch(r"readme(\.(md|txt|en|english))?", name.lower())]
    readmes = sorted(readmes, key=lambda at: (len(at.parts), at))[:READMES]
    pdfs = [(place[name], label) for name, label in tlpdb.doc_files(p) if name.endswith(".pdf") and name in place]
    file, manual = manual_of([at for at, _ in pdfs], any(label for _, label in pdfs[:1]))
    return noted("\n".join(at.read_text(errors="replace")[:40_000] for at in readmes), manual, file)


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    satex_option(ap)
    ap.add_argument("--tree", required=True, help="YEAR=ROOT of an installation with documentation")
    ap.add_argument("--lists", type=Path, required=True)
    ap.add_argument("--out", type=Path, required=True)
    ap.add_argument("--jobs", type=int, default=2)
    args = ap.parse_args()
    year, root = args.tree.split("=", 1)
    packages = tlpdb.read(satex_of(args.satex), tlpdb.releases_in(args.lists)[int(year)])
    kept = args.out / f"manuals-{year}.json.gz"
    have = json.loads(gzip.decompress(kept.read_bytes())) if kept.exists() else {}
    todo = [n for n, p in packages.items() if have.get(n, {}).get("rev") != p.get("rev")]

    def keep():
        part = kept.with_suffix(".part")
        part.write_bytes(gzip.compress(json.dumps(have, ensure_ascii=False).encode(), 6, mtime=0))
        part.replace(kept)

    with concurrent.futures.ThreadPoolExecutor(args.jobs) as pool:
        for i, (name, of) in enumerate(zip(todo, pool.map(lambda n: read(Path(root), packages[n]), todo))):
            have[name] = of | {"rev": packages[name].get("rev")}
            if i % 500 == 499:
                keep()
                print(i + 1, "of", len(todo), flush=True)
    keep()
    found = sum(bool(of["manual"]) for of in have.values())
    print(len(todo), "packages read,", found, "with a manual")
    if packages and not found:
        sys.exit(f"no manual of {len(packages)} packages below {root}: an installation without documentation?")


if __name__ == "__main__":
    main()
