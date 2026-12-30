"""What CTAN and TeX Live have now that the last pack did not know: new, updated, renamed and withdrawn packages."""

import copy
import dataclasses
import datetime
import json
import subprocess
import sys
import time
import urllib.error
import urllib.request

from .begin import satex_of
from .jobs import BY_HAND, NIGHT, jobs_of
from .machine import keep, read_kept
from .pack import unpack
from .remote import AGENT, CTAN, ask_records
from .tlpdb import parse

MIRROR = "https://mirrors.ctan.org"
TEXLIVE = "systems/texlive/tlnet/tlpkg/texlive.tlpdb.xz"
LEAST = 0.9  # a list with less than this part of the last one's packages is damaged
WEEK = 7  # days that FILES.last07days covers
SHOWN = 92  # days an event stays in the pack
FIRST = {"modified": {}, "ctan": {}, "texlive": {}, "events": [], "failed": {}}


class Damaged(ValueError):
    """A list that cannot be the whole one. Nothing is concluded from it."""


@dataclasses.dataclass(frozen=True)
class Event:
    """`what` is `new`, `updated`, `renamed` or `withdrawn`, `before` the name a renamed package had."""

    date: str
    at: str  # `ctan` or `texlive`
    what: str
    name: str
    before: str = ""


def whole(now, before):
    """The names a list has now. Raises [`Damaged`] where it lost too many of those it had `before`."""
    if len(now) < LEAST * len(before):
        raise Damaged(f"{len(now)} packages where there were {len(before)}")
    return now


def last_changes(listing, paths, today):
    """`{key: date}` of the last change below each package's CTAN path, from CTAN's own listing `date | size | file`.
    `paths` is `{key: path}`. What changed today counts tomorrow, when the day is over."""
    keys = {}
    for key, path in paths.items():
        if path:
            keys.setdefault(path.strip("/"), []).append(key)
    changes = {}
    for line in listing.splitlines():
        date, _, file = (part.strip() for part in line.split("|", 2))
        date, at = date.replace("/", "-"), file.removesuffix(".zip")
        while at and date < today:
            for key in keys.get(at, ()):
                changes[key] = max(changes.get(key, ""), date)
            at = at.rpartition("/")[0]
    return changes


def ctan_events(known, paths, changes, through, today):
    """What happened at CTAN since the day `through`. `known` and `paths` are `{key: path}` of the last check and of
    now, `changes` is what [`last_changes`] says."""
    gone = known.keys() - whole(paths, known).keys()
    at = {known[key]: key for key in sorted(gone) if known[key]}
    before = {key: at.pop(path) for key, path in sorted(paths.items()) if key not in known and path in at}
    events = []
    for key in sorted(paths):
        if key in before:
            events.append(Event(today, "ctan", "renamed", key, before[key]))
        elif key not in known:
            events.append(Event(today, "ctan", "new", key))
        elif changes.get(key, "") > through:
            events.append(Event(changes[key], "ctan", "updated", key))
    return events + [Event(today, "ctan", "withdrawn", key) for key in sorted(gone - set(before.values()))]


def texlive_events(known, revisions, today):
    """What happened to TeX Live's packages, `{name: revision}` of the last check and of now."""
    gone = known.keys() - whole(revisions, known).keys()
    events = [
        Event(today, "texlive", "updated" if name in known else "new", name)
        for name, revision in sorted(revisions.items())
        if known.get(name) != revision
    ]
    return events + [Event(today, "texlive", "withdrawn", name) for name in sorted(gone)]


def changed_since(url, since=""):
    """`(content, the time it is of)`, the content None where it is still the one of the time `since`."""
    headers = {"User-Agent": AGENT} | ({"If-Modified-Since": since} if since else {})
    try:
        with urllib.request.urlopen(urllib.request.Request(url, headers=headers), timeout=120) as answer:
            return answer.read(), answer.headers.get("Last-Modified", "")
    except urllib.error.HTTPError as e:
        if e.code != 304:
            raise
        return None, since


def day_before(date, days=1):
    return str(datetime.date.fromisoformat(date) - datetime.timedelta(days))


def check_ctan(state, packages, today, until=float("inf")):
    """Brings `state` up to date with CTAN and gives the events. The records of new and changed packages are asked for
    and put into `packages`."""
    keys = whole([e["key"] for e in json.loads(changed_since(f"{CTAN}/packages")[0])], state["ctan"])
    listing = "FILES.byname" if state["through"] < day_before(today, WEEK) else "FILES.last07days"
    files, modified = changed_since(f"{MIRROR}/{listing}", state["modified"].get("ctan", ""))
    ask_records([key for key in keys if key not in packages], packages, until)
    # one without a record is new again the next time
    paths = {key: (packages[key].get("ctan") or {}).get("path", "") for key in keys if key in packages}
    changes = last_changes(files.decode("utf-8", "replace"), paths, today) if files else {}
    events = ctan_events(state["ctan"], paths, changes, state["through"], today)
    ask_records([event.name for event in events if event.what == "updated"], packages, until)
    state["modified"]["ctan"] = modified
    state["ctan"], state["through"] = paths, day_before(today)
    return events


def check_texlive(satex, state, today):
    """Brings `state` up to date with TeX Live's network archive and gives the events."""
    data, modified = changed_since(f"{MIRROR}/{TEXLIVE}", state["modified"].get("texlive", ""))
    if data is None:
        return []
    release = parse(satex, data)
    # at times the archive's list lacks the catalogue's words: names and revisions are all that counts here
    revisions = {name: package["rev"] for name, package in release.items()}
    events = texlive_events(state["texlive"], revisions, today)
    state["modified"]["texlive"], state["texlive"] = modified, revisions
    return events


def checked(satex, last, today, packages, until=float("inf")):
    """The state after a check: the `last` one with the new events, and in `asked` the packages to be run. One that
    failed is among them for a week, then it waits for another satex or revision. A source that does not answer, or whose
    list is damaged, leaves its part as it was. The first check of a source only learns what is there."""
    state = copy.deepcopy(last) if last else FIRST | {"through": day_before(today), "modified": {}}
    fresh = []
    for name, at, check in (
        ("CTAN", "ctan", lambda: check_ctan(state, packages, today, until)),
        ("TeX Live", "texlive", lambda: check_texlive(satex, state, today)),
    ):
        first = not state[at]
        try:
            found = check()
            fresh += [] if first else found
        except (OSError, ValueError, KeyError, subprocess.CalledProcessError) as why:
            print(f"::warning::{name} was not checked: {why}", file=sys.stderr)
    shown = [e for e in state["events"] if e["date"] >= day_before(today, SHOWN)]
    asked = {(e.at, e.name) for e in fresh if e.what != "withdrawn"}
    asked |= {
        (e["at"], e["name"])
        for e in shown
        if e["name"] in state["failed"].get(e["at"], ()) and e["date"] >= day_before(today, WEEK)
    }
    return state | {
        "checked": today,
        "events": shown + [dataclasses.asdict(e) for e in fresh],
        "asked": {at: sorted(name for where, name in asked if where == at) for at in ("ctan", "texlive")},
    }


def waiting_at_ctan(state, packages, run):
    """`{package: runs}` of about those that only CTAN has and that no job has `run`: no list here tells the ones that
    TeX Live has under another name."""
    if state["parts"].get("ctan", {}).get("missing") == 0:
        return {}
    return {name: ("load", "lint") for name in packages if name not in state["texlive"] and name not in run}


def news(args):
    """Asks CTAN and TeX Live what changed since the last pack, for the runs in OUT/news.json.gz. Says as
    `changed=true|false` whether there is anything to do, as `jobs=[…]` which [`Job`]s are to run, and `at_once` how many
    of them."""
    pack = unpack(args.pack)
    last, packages = pack.get("news"), pack["catalogue"]["packages"]
    had, until = len(packages), time.monotonic() + args.seconds
    today = str(datetime.datetime.now(datetime.timezone.utc).date())
    state = {"parts": {}} | checked(satex_of(args.satex), last, today, packages, until) | {"satex": args.sources}
    waiting = pack["open"] | {"ctan": waiting_at_ctan(state, packages, pack["ctan"])}
    jobs = jobs_of(args.years, state, args.full, waiting, args.minutes)
    state["jobs"] = jobs
    # new records are kept by the pack alone
    changed = bool(jobs) or len(packages) != had or not last or state["events"][-1:] != last["events"][-1:]
    args.out.mkdir(parents=True, exist_ok=True)
    keep(args.out / "news.json.gz", state)
    keep(args.out / "catalogue.json.gz", pack["catalogue"])
    print(f"changed={'true' if changed else 'false'}")
    print(f"at_once={(BY_HAND if args.full else NIGHT).at_once}")
    print(f"jobs={json.dumps([job._asdict() for job in jobs], separators=(',', ':'))}")


def asked(out, at):
    """The packages at `at`, `ctan` or `texlive`, that the check kept in OUT/news.json.gz wants to have run."""
    return set((read_kept(out / "news.json.gz") or {}).get("asked", {}).get(at, ()))
