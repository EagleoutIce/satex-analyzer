"""The programs a package launches as it loads, as satex records them for each setting of the shell."""

import functools
import re

from .machine import said_by

# the first word of a command line, without quotes and folders
PROGRAM = re.compile(r"""\s*["']?(?:[^\s"'<>|;&]*/)?([^\s"'<>|;&/]+)""")
ASKED = [{"type": "occurrences"}]


@functools.lru_cache(maxsize=None)
def allowed_by(runner, tree):
    """The programs the restricted shell of a release runs, None where its TeX does not say."""
    said = said_by([str(tree.bin / "kpsewhich"), "-var-value", "shell_escape_commands"], 20, runner.env(tree))
    return frozenset(said.strip().strip(",").split(",")) if said.strip() else None


def program(line):
    """`?` for a command line whose program satex could not tell."""
    m = PROGRAM.match(line)
    return m[1] if m and not {"\x02", "\\"} & set(m[1]) else "?"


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
        return sorted({program(r["key"]) for r in got["occurrences"] if r["kind"] == "shell-escape"})

    said = {"run": under("full")}
    if said["run"] and isinstance(said["run"], list):
        said |= {"restricted": under("restricted"), "none": under("none")}
    if why := next((of for of in said.values() if isinstance(of, str)), None):
        return {"failed": why[:300]}
    if not said["run"]:
        return {"programs": said}
    allowed, unasked = allowed_by(runner, tree), said.pop("none")
    said["asks"] = unasked != said["run"]
    beyond = allowed is not None and set(said["run"]) - allowed - {"?"}
    said["allowed"] = False if beyond else None if allowed is None or "?" in said["run"] else True
    return {"programs": said}


def merged(records):
    """What [`launched`] found of all files of a package, None where none launches any."""
    found = [r["programs"] for r in records if r.get("programs", {}).get("run")]
    if not found:
        return None
    union = lambda key: sorted({p for of in found for p in of.get(key, ())})
    allowed = [of["allowed"] for of in found]
    return {
        "run": union("run"),
        "restricted": union("restricted"),
        "asks": any(of["asks"] for of in found),
        "allowed": False if False in allowed else None if None in allowed else True,
    }
