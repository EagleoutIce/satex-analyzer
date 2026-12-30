"""How a run of texdb.yml is dealt over jobs, and what they left for the next one."""

import collections
import string
import typing

from .machine import keep, read_kept


class Budget(typing.NamedTuple):
    """How many jobs a run has at once, and the minutes satex has in each."""

    at_once: int
    minutes: int


# GitHub runs 20 jobs of an account at once and ends one after six hours. A run leaves some of them to the other
# workflows.
NIGHT, BY_HAND = Budget(14, 300), Budget(16, 300)
ELSEWHERE = "ctan", "extra"  # the parts that are no release of TeX Live


def letter_of(name):
    """The letter a package is dealt by: its first one, `a` for a name that begins with none."""
    first = name[:1].lower()
    return first if first in string.ascii_lowercase else "a"


def letters(text):
    """The letters `A-C` names, from the first to the last."""
    first, _, last = text.partition("-")
    if not (len(first) == len(last) == 1 and "a" <= first <= last <= "z"):
        raise ValueError(f"{text}: not two letters, such as a-c")
    return string.ascii_lowercase[ord(first) - ord("a") : ord(last) - ord("a") + 1]


def by_letters(waiting, most):
    """At most `most` ranges of letters, `A-C`, that cover the alphabet and have about as many runs each. `waiting` is
    `{letter: runs}`."""
    total, ranges, first, done = sum(waiting.values()), [], "a", 0
    for letter in string.ascii_lowercase:
        done += waiting.get(letter, 0)
        if letter == "z" or len(ranges) + 1 < most and total and done >= total * (len(ranges) + 1) / most:
            ranges.append(f"{first}-{letter}")
            first = chr(ord(letter) + 1)
    return ranges


class Job(typing.NamedTuple):
    """A job of a run: the packages of a release whose names begin with the letters of its `shard`, `A-C`, those only
    CTAN has with `ctan-A-C`, or those of `extra`. Of them it runs what has no record, then what another satex made, or
    only those `asked` for."""

    year: int
    shard: str
    asked: bool
    minutes: int


def part_of(job):
    """The part of the collection that a [`Job`] works on."""
    place = job.shard.split("-")[0]
    return place if place in ELSEWHERE else str(job.year)


def parts_of(years):
    """The parts of the collection, soonest first: the newest release, what is not in TeX Live, the older releases."""
    newest, *older = sorted(years, reverse=True)
    return [str(newest), "ctan", "extra", *map(str, older)]


def waiting_in(open_runs, part):
    """`{letter: runs}` of a release that have no result yet, by the last pack's `{year: {package: {run: why}}}`."""
    runs = collections.Counter()
    for name, of in open_runs.get(part, {}).items():
        runs[letter_of(name)] += len(of)
    return runs


def dealt(parts, waiting, at_once):
    """`{part: jobs}`, `at_once` in all: one for each of the `parts`, as far as they go, the others where a job has the
    most runs waiting."""
    jobs = dict.fromkeys(parts[:at_once], 1)
    for _ in range(at_once - len(jobs)):
        more = [part for part in jobs if part != "extra" and jobs[part] < len(string.ascii_lowercase)]
        if not more:
            break
        jobs[max(more, key=lambda part: waiting[part].total() / jobs[part])] += 1
    return jobs


def due_in(years, state):
    """The parts with something to do, soonest first: those that lack runs, then those that failed twice or have only
    records of another satex to renew, the one whose turn was longest ago before the others."""
    found = []
    for place, part in enumerate(parts_of(years)):
        last = state["parts"].get(part)
        if not last or last["died"] < 2 and last["missing"] != 0:
            found.append((0, "", place, part))
        elif last["died"] or last["stale"] or last["satex"] != state["satex"]:
            found.append((1, last["ran"], place, part))
    return [part for *_, part in sorted(found)]


def jobs_of(years, state, everything, open_runs={}, minutes=None):
    """The [`Job`]s of a run, for all parts that are due side by side, so that no release waits for another: of
    `everything`, else of what is due. A part has the more of them the more runs `open_runs` names there. The packages
    asked for have one of their own in each place that these leave out. Each has `minutes`, else the budget's."""
    budget, newest = BY_HAND if everything else NIGHT, max(years)
    budget = budget._replace(minutes=minutes or budget.minutes)
    parts = parts_of(years) if everything else due_in(years, state)
    waiting = {part: waiting_in(open_runs, part) for part in parts}
    jobs = []
    taken = dealt(parts, waiting, budget.at_once)
    for part, most in taken.items():
        if part == "extra":
            jobs.append(Job(newest, part, False, budget.minutes))
            continue
        year, place = (newest, "ctan-") if part == "ctan" else (int(part), "")
        jobs += [Job(year, place + shard, False, budget.minutes) for shard in by_letters(waiting[part], most)]
    for at, part, shard in (("texlive", str(newest), "a-z"), ("ctan", "ctan", "ctan-a-z")):
        if state["asked"][at] and part not in taken:
            jobs.append(Job(newest, shard, True, budget.minutes))
    return jobs


def argv_of(job, newest):
    """The command line of a job on a machine it has for itself."""
    own = ["--jobs", "4", "--always", "4", "--min-disk", "3", "--for", str(60 * job.minutes)]
    own += ["--asked"] if job.asked else []
    if job.shard == "extra":
        return ["extra", *own]
    if part_of(job) == "ctan":
        return ["ctan", *own, "--shard", job.shard.removeprefix("ctan-")]
    return ["collect", *own, "--newest", str(newest), "--shard", job.shard]


def left_at(out, year, shard):
    return out / "left" / f"{year}-{shard}.json.gz"


def keep_left(out, year, shard, missing, stale=0):
    """Keeps what a [`Job`] had no time for, with the check it belongs to: runs that have no record, and records that
    another satex made."""
    of = (read_kept(out / "news.json.gz") or {}).get("checked")
    keep(left_at(out, year, shard), {"checked": of, "missing": missing, "stale": stale})


def parts_after(out, state):
    """`{part: {missing, stale, died, ran, satex}}` after the run of `state`: what it lacks, None where a job of its
    last run said nothing, how many such runs there were in a row, the day of the last one, and its satex."""
    parts, ran = dict(state["parts"]), {}
    for job in (Job(*job) for job in state["jobs"]):
        said = read_kept(left_at(out, job.year, job.shard)) or {}
        ran.setdefault((part_of(job), job.asked), []).append(said if said.get("checked") == state["checked"] else None)
    for (part, asked), said in ran.items():
        last, whole = parts.get(part), None not in said
        missing = sum(of["missing"] for of in said) if whole else None
        now = {"missing": missing, "died": 0 if whole else last["died"] + 1 if last else 1}
        if not asked:
            stale = sum(of["stale"] for of in said if of)
            parts[part] = now | {"stale": stale, "ran": state["checked"], "satex": state["satex"]}
        elif last and missing != 0:  # of a part that never ran all is missing anyway
            parts[part] = last | now
    return parts
