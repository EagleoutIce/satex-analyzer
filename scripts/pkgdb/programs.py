"""The programs a package launches as it loads, as satex records them for each setting of the shell."""

import functools
import re
import shlex

from .machine import said_by

UNKNOWN = "\x02"  # stands in a line for what satex could not tell
ASSIGNMENT = re.compile(r"[A-Za-z_]\w*=")
# the characters between the programs of a line, and those of a redirection, whose next word is a file
SEPARATORS, REDIRECTIONS = set(";&|()"), set("<>")
ASKED = [{"type": "occurrences"}]


@functools.lru_cache(maxsize=None)
def allowed_by(runner, tree):
    """The programs the restricted shell of a release runs, None where its TeX does not say."""
    said = said_by([str(tree.bin / "kpsewhich"), "-var-value", "shell_escape_commands"], 20, runner.env(tree))
    return frozenset(said.strip().strip(",").split(",")) if said.strip() else None


def programs_of(line):
    """The programs a shell runs for a command line, without folders, `?` where the line does not say."""
    found = []
    for part in line.split("\n"):
        words = shlex.shlex(part, posix=True, punctuation_chars=True)
        words.whitespace_split = True
        try:
            words = list(words)
        except ValueError:  # a quote without its end
            return [*found, "?"]
        start, target = True, False
        for word in words:
            if set(word) <= SEPARATORS | REDIRECTIONS:
                target = bool(set(word) & REDIRECTIONS)
                start = start or not target
            elif target:
                target = False
            elif start and not ASSIGNMENT.match(word):
                name = word.rsplit("/", 1)[-1]
                found.append("?" if not name or {UNKNOWN, "\\", "$", "`"} & set(name) else name)
                start = False
    return found + ["?"] if {UNKNOWN, "`"} & set(line) or "$(" in line else found


def quoted_well(line):
    """Whether TeX's restricted shell can quote the arguments of a line: no `'`, and after a closing `"` a blank or
    the end."""
    return "'" not in line and re.fullmatch(r'(?:[^"]|"[^"]*"(?=\s|$))*', line) is not None


def allows(line, allowed):
    """Whether a line is one program of the release's list, as `shell_cmd_is_allowed` in TeX Live's texmfmp.c takes
    it: the name is the text up to the first blank. A line of several programs never is, though TeX would hand the
    rest to the first one as words. None: not known."""
    found = programs_of(line)
    if "?" in found or allowed is None:
        return None
    words = line.split()
    return len(found) == 1 and words[0] in allowed and quoted_well(line)


def launched(runner, tree, path, engine, limit):
    """`{run, restricted, asks, allowed}` of a load of `path`: the programs under the full shell, those it also asks
    the restricted one for, whether it asks for the shell's state first, and whether all are on the release's list.
    Nothing to run says `{run: []}`."""
    full = runner.start(tree, path)

    def under(shell):
        more = runner.setup.get(str(full), {}) | {"shell_escape": shell}
        got, why, _ = runner.ask(tree, full, ASKED, engine, limit, more=more)
        if got is None:
            return why
        return sorted({r["key"] for r in got["occurrences"] if r["kind"] == "shell-escape"})

    lines = {"run": under("full")}
    if lines["run"] and isinstance(lines["run"], list):
        lines |= {"restricted": under("restricted"), "none": under("none")}
    if why := next((of for of in lines.values() if isinstance(of, str)), None):
        return {"failed": why[:300]}
    said = {shell: sorted({p for line in of for p in programs_of(line)}) for shell, of in lines.items()}
    if not said["run"]:
        return {"programs": said}
    said["asks"] = said.pop("none") != said["run"]
    said["allowed"] = together(allows(line, allowed_by(runner, tree)) for line in lines["run"])
    return {"programs": said}


def together(answers):
    """False where one is, else None where one is not known."""
    answers = set(answers)
    return False if False in answers else None if None in answers else True


def merged(records, inside=()):
    """What [`launched`] found of all files of a package and what runs `inside` their environments and arguments, by
    the records of that step. None where nothing is launched."""
    found = [r["programs"] for r in records if r.get("programs", {}).get("run")]
    places = {}
    for r in inside:
        for place, of in r.get("run", {}).items():
            places[place] = sorted({*places.get(place, ()), *of["run"]})
            found.append(of)
    if not found:
        return None
    union = lambda key: sorted({p for of in found for p in of.get(key, ())})
    said = {
        "run": union("run"),
        "restricted": union("restricted"),
        "asks": any(of.get("asks") for of in found),
        "allowed": together(of["allowed"] for of in found),
    }
    return said | ({"inside": places} if places else {})
