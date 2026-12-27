#!/usr/bin/env python3
"""The Database's text index: which packages' README, manual, descriptions and commands hold a word.

    texwords.py --tree 2026=/usr/local/texlive/2026 --lists FOLDER --out FOLDER

keeps the text of the READMEs and main manuals in `FOLDER/words-YEAR.json.gz` (resumable, `pdftotext` for PDFs);
[`index`] makes words.json, w-N.json and t/NAME.json of it. The browser stems a query as [`stem`] does.
"""
import argparse, collections, concurrent.futures, gzip, heapq, json, re, subprocess, unicodedata
from pathlib import Path

import tlpdb_site

SHARDS, ROWS, COMMON, PASSAGES, PASSAGE = 64, 400, 2000, 60, 300
PAGES, SECONDS, READMES = 60, 20, 2  # of a manual, for a manual, per package
STOP = frozenset("the and for with this that from are can not you use package latex tex file command".split())


def stem(w):
    """A lower-case word of a-z cut to its stem: the first rule that leaves three letters, then a final `e`."""
    rules = (("ies", "y", True), ("sses", "ss", True), ("ing", "", True), ("ed", "", True),
             ("es", "", w[:-2].endswith(("s", "x", "z", "ch", "sh"))), ("s", "", not w.endswith(("ss", "us", "is"))))
    for ending, new, holds in rules:
        cut = w[:len(w) - len(ending)] + new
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


def chosen(found, indexed):
    """At most [`PASSAGES`] of the (source, where, text), greedily those with most stems no earlier one has."""
    sets = [set(words(t)) & indexed for _, _, t in found]
    heap, seen, take = [(-len(s), i) for i, s in enumerate(sets)], set(), []
    heapq.heapify(heap)
    while heap and len(take) < PASSAGES:
        n, i = heapq.heappop(heap)
        new = len(sets[i] - seen)
        if not new:
            continue
        if new < -n:
            heapq.heappush(heap, (-new, i))
            continue
        take.append(i)
        seen |= sets[i]
    return [list(found[i]) for i in sorted(take)]


def index(rows, texts, topic_names):
    """`rows` [(name, short, topics)], `texts` {name: {"readme": [[file, text]], "manual": [[file, page, text]],
    "long": text, "commands": [[name, text]]}}. The files of the index, by name."""
    packages = collections.defaultdict(dict)  # stem -> {row: weight}
    firm, found = set(), {}  # stems a text other than a manual has
    for i, (name, short, topics) in enumerate(rows):
        t = texts.get(name, {})
        weights = {}
        manual = collections.Counter(s for _, _, text in t.get("manual", []) for s in words(text))
        weights |= {s: 1 + (n > 2) + (n > 9) + (n > 29) for s, n in manual.items()}
        weights |= {s: max(5, weights.get(s, 0)) for _, text in t.get("commands", []) for s in words(text)}
        sure = {s for _, text in t.get("readme", []) for s in words(text)} | set(words(t.get("long", "")))
        weights |= dict.fromkeys(sure, 6)
        best = set(words(f"{name} {short} " + " ".join(topic_names.get(x, x) for x in topics)))
        weights |= dict.fromkeys(best, 9)
        firm |= best | sure | {s for _, text in t.get("commands", []) for s in words(text)}
        for s, w in weights.items():
            packages[s][i] = w
        found[name] = ([("readme", f, p) for f, text in t.get("readme", []) for p in passages(text)] + [("readme", "description", p) for p in passages(t.get("long", ""))]
                       + [("command", c, p) for c, text in t.get("commands", []) for p in passages(text)]
                       + [("manual", f"{f}, page {page}", p) for f, page, text in t.get("manual", []) for p in passages(text)])
    kept = {s: at for s, at in packages.items() if len(at) <= COMMON and (len(at) > 1 or s in firm)}
    shards = [{} for _ in range(SHARDS)]
    for s in sorted(kept):
        best = sorted(kept[s].items(), key=lambda x: (-x[1], x[0]))[:ROWS]
        shards[tlpdb_site.shard(s, SHARDS)][s] = [n for pair in best for n in pair]
    files = {"words.json": " ".join(sorted(kept))} | {f"w-{i}.json": shard for i, shard in enumerate(shards)}
    indexed = set(kept)
    for name, all_of in found.items():
        if take := chosen(all_of, indexed):
            files[f"t/{name.replace('/', '~')}.json"] = take
    return files


def texts_of(tree, p):
    """The READMEs and the main manual's first pages of a package."""
    out = {"readme": [], "manual": []}
    docs = [(d, label) for d, label in p["docs"] if (tree / "texmf-dist" / d.removeprefix("RELOC/").removeprefix("texmf-dist/")).is_file()]
    at = lambda d: tree / "texmf-dist" / d.removeprefix("RELOC/").removeprefix("texmf-dist/")
    readmes = sorted((d for d, _ in docs if re.fullmatch(r"readme(\.(md|txt|en|english))?", Path(d).name.lower())), key=lambda d: (d.count("/"), d))
    for d in readmes[:READMES]:
        out["readme"].append([Path(d).name, at(d).read_text(errors="replace")[:40_000]])
    pdfs = [f for f, _ in tlpdb_site.doc_files(p) if f.endswith(".pdf")]
    path = next((at(d) for f in pdfs[:1] for d, _ in docs if Path(d).name == f), None)
    if path:
        try:
            got = subprocess.run(["pdftotext", "-q", "-l", str(PAGES), "-enc", "UTF-8", str(path), "-"], capture_output=True, timeout=SECONDS)
            # the PDF's hyphens at line ends, its ligatures by NFKC
            text = re.sub(r"(?<=[a-z])-\n(?=[a-z])", "", unicodedata.normalize("NFKC", got.stdout.decode(errors="replace")))
            out["manual"] = [[path.name, i + 1, page] for i, page in enumerate(text.split("\f")) if page.strip()]
        except subprocess.TimeoutExpired:
            pass
    return out


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--tree", required=True, help="YEAR=ROOT of an installation with documentation")
    ap.add_argument("--lists", type=Path, required=True)
    ap.add_argument("--out", type=Path, required=True)
    ap.add_argument("--jobs", type=int, default=2)
    args = ap.parse_args()
    year, root = args.tree.split("=", 1)
    packages = tlpdb_site.read(tlpdb_site.releases_in(args.lists)[int(year)])
    kept = args.out / f"words-{year}.json.gz"
    have = json.loads(gzip.decompress(kept.read_bytes())) if kept.exists() else {}
    todo = [n for n, p in packages.items() if have.get(n, {}).get("rev") != p.get("rev")]

    def keep():
        part = kept.with_suffix(".part")
        part.write_bytes(gzip.compress(json.dumps(have, ensure_ascii=False).encode(), 6, mtime=0))
        part.replace(kept)

    with concurrent.futures.ThreadPoolExecutor(args.jobs) as pool:
        for i, (n, t) in enumerate(zip(todo, pool.map(lambda n: texts_of(Path(root), packages[n]), todo))):
            have[n] = t | {"rev": packages[n].get("rev")}
            if i % 500 == 499:
                keep()
                print(i + 1, "of", len(todo), flush=True)
    keep()
    print(len(todo), "packages read,", sum(bool(t["manual"]) for t in have.values()), "with a manual,", sum(bool(t["readme"]) for t in have.values()), "with a README")


if __name__ == "__main__":
    main()
