"""Which package replaces which, by what the authors say in CTAN's catalogue: the description of the old one or that of
its successor. Nothing else is taken for a replacement."""

import collections
import re

OWN_WORD = "its description"  # which counts for more than that of another
KIND = r"(?:package|class|style|bundle)s?"
# what the text of the old one says: the name of the new one follows
BY = re.compile(
    r"(?i)\b(?:superseded|succeeded)(?:\s+\w+)?\s+by\b|\bobsolete\b[^.;]{0,60}?\b(?:replaced|superseded)\s+by\b|"
    r"\bdeprecated,?\s+in\s+favou?r\s+of\b"
)
# what the text of the new one says: names of old ones follow
OVER = re.compile(
    r"(?i)(?:\b(?:it|package|class|bundle|which)\s+(?:now\s+)?supersedes\b|"
    r"\breplaces\b(?=[^.;]{0,60}\bobsolete\b)|\b(?<!will be the )(?<!will be a )successor\s+(?:to|"
    r"of)\b(?!\s+the\s+\w+\s+program))"
)
STOP = {
    "the",
    "its",
    "it",
    "package",
    "class",
    "bundle",
    "successor",
    "official",
    "new",
    "a",
    "an",
    "latex",
    "tex",
    "and",
    "both",
    "which",
    "is",
    "of",
    "to",
    "in",
    "for",
    "or",
    "by",
    "with",
    "earlier",
    "older",
    "old",
    "original",
    "author",
    "s",
    "called",
}


def names_after(text, names, most):
    """The packages `text` begins with a list of, no word but the usual ones between them. `names` is {lower-cased
    name: name}."""
    out = []
    for m in re.finditer(r"[\w.+-]*\w|[;:.()]", text[:160]):
        word = m[0].lower().removesuffix(".sty").removesuffix(".cls")
        if word in names and word not in STOP - {"a"} and len(word) > 1:
            out.append(names[word])
            if len(out) == most:
                break
        elif word not in STOP:
            break
    return out


def year_in(sentence):
    m = re.search(r"(?i)\b(?:as of|since|in|from)\s+(?:\w+\s+)?((?:19|20)\d\d)\b", sentence)
    return m[1] if m else ""


def described(name, text, names):
    """`(old, new, source, since)` from a description in the catalogue."""
    out = []
    for sentence in re.split(r"(?<=[.!?])\s+(?=[A-Z])", re.sub(r"\s+", " ", text)):
        for m in BY.finditer(sentence):
            out += [
                (name, to, OWN_WORD, year_in(sentence))
                for to in names_after(sentence[m.end() :], names, 1)
                if to != name
            ]
        # what stands in brackets is of something else more often than not
        sentence = re.sub(r"\([^()]*\)", " ", sentence)
        for m in OVER.finditer(sentence):
            out += [
                (old, name, f"the description of {name}", year_in(sentence))
                for old in names_after(sentence[m.end() :], names, 3)
                if old != name
            ]
    return out


def settled(edges):
    """`{old: (new, since, sources)}` of the `(old, new, source, since)`, and the names whose sources contradict one
    another. The end of a chain is what counts: who follows it gets to a package that nothing replaces."""
    of = collections.defaultdict(list)
    for old, *said in sorted(set(edges)):
        of[old].append(said)
    best = {}
    for old, says in of.items():
        new = min(says, key=lambda said: (said[1] != OWN_WORD, said[0]))[0]
        agree = [said for said in says if said[0] == new]
        best[old] = new, max(since for *_, since in agree), sorted({source for _, source, _ in agree})
    torn = set()
    for old in best:
        seen, at = [old], best[old][0]
        while at in best and at not in seen:
            seen.append(at)
            at = best[at][0]
        if at in seen:
            torn |= set(seen[seen.index(at) :])
    out = {}
    for old, (new, since, sources) in best.items():
        path = [old, new]
        while path[-1] in best and path[-1] not in torn:
            path.append(best[path[-1]][0])
        if old not in torn:
            out[old] = (path[-1], since if len(path) == 2 else best[path[-2]][1], sources)
    return out, sorted(torn)
