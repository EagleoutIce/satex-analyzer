"""What a kept record of a run says of the run itself, the same for every package wherever it comes from."""

import threading

from .machine import today
from .running import KILLED, tidied
from .schema import FORMAT, NOT_RUN
from .tree import places, sums


def settled(old, key, limit):
    """Whether the kept record `old` answers a run of files with this `key` and `limit` seconds."""
    if not old or old["key"] != key:
        return False
    failed = old.get("failed", "")
    return not failed.startswith((NOT_RUN, KILLED)) and ("stopped after" not in failed or old["limit"] >= limit)


def finished(runner, tree, record, root, key, limit, spent):
    """A record as it is kept: without places of this machine, with what made it. `root` holds the package's files,
    `spent` is what the thread had computed before. One that goes on from a kept record stays of its day and satex."""
    if "key" not in record:
        record |= {"satex": runner.version, "program": runner.program, "day": today()}
    computing = runner.spent[threading.get_ident()] - spent
    record |= {"key": key, "format": FORMAT, "clock": tree.clock, "limit": limit}
    record["s"] = round(record.get("s", 0) + computing, 3)
    command = runner.last.get(threading.get_ident())
    if "failed" in record and command:
        record["command"] = command.replace(f"{tree.dist}/", "TEXMFDIST/")
    if "files" in record:
        record["sums"] = sums(root, record["files"])
    return tidied(record, places(root, tree, runner))
