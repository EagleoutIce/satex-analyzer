"""What a kept record of a run says of the run itself, the same for every package wherever it comes from."""

import threading

from .machine import today
from .running import KILLED, tidied
from .schema import FORMAT, NOT_RUN
from .tree import places, sums


def settled(old, key, limit):
    """Whether the kept record `old` answers a run of files with this `key` and `limit` seconds."""
    if not old or old["key"] != key or retried(old):
        return False
    failed = old.get("failed", "")
    return not failed.startswith((NOT_RUN, KILLED)) and ("stopped after" not in failed or old["limit"] >= limit)


def unfinished(record, limit):
    """Whether another run of `limit` seconds may explain more commands: time ended the last one, which still found
    some."""
    return bool(record.get("unexplained")) and (not record.get("ended") or record["limit"] < limit)


TRIES = 3  # runs that time may cut before a kept record stands for its files


def retried(record):
    """Whether the kept `record` stands for a run that time cut, which is tried again."""
    return "again" in record and record.get("tries", TRIES) < TRIES


def cut_off(record):
    """Why an engine a load was tried in did not come to its end in the time it had, "" where all did."""
    errors = (said.get("error", "") for said in record.get("said", {}).values())
    return next((error for error in errors if "stopped after" in error), "")


def whole(record, old):
    """`record`, or the `old` one of the same files where time cut this one and not that: a slow machine takes nothing
    away. The next runs try again, [`TRIES`] times with the same satex."""
    cut = record.get("failed", "") if "stopped after" in record.get("failed", "") else cut_off(record)
    same = old and all(old.get(k) == record.get(k) for k in ("key", "format"))
    if not (cut and same) or "failed" in old or cut_off(old):
        return record
    tries = old.get("tries", 0) + 1 if old.get("satex") == record.get("satex") else 1
    of = {k: record[k] for k in ("satex", "limit") if k in record}
    return old | of | {"again": cut, "tries": tries}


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
