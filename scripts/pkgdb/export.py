"""Fills the site's index and shards from a pack."""

import collections
import re
import statistics
import sys
from pathlib import Path

from . import columns, letters, models
from .package_pages import loads_of
from .schema import GIT, KERNEL, NOT_RUN, ONLY, Column, field, fill, public, shard_of
from .totals import by_engine, by_year, common, defined_on, history, listed, nature, place_of, totals

SHOWN = 50  # issues of one kind on a page


def with_times(got):
    """Gives each page the seconds its run took on the machine of the collection, which a [`pack`] keeps apart."""
    from_git = {e["name"]: e["page"] for e in got["git"] if e["page"]}
    for kind, of in (("pages", got["pages"]), ("ctan", got["ctan"]), ("git", from_git)):
        for name, ms in got["timing"]["ms"].get(kind, {}).items():
            if "run" in of.get(name, {}):
                of[name]["run"]["ms"] = ms
        for name, (day, took) in got["timing"].get("days", {}).get(kind, {}).items():
            of[name]["analyzed"] |= {"day": day, "took": took}


def shown_as_environment(command):
    """Whether satex calls it an environment or shows it between `\\begin` and `\\end`."""
    return command.get("k") == "environment" or (command.get("use") or "").startswith("\\begin{")


def with_environments(page):
    """Makes each environment of a page a row of its own, `env:NAME`. The commands `\\NAME` and `\\endNAME` it is
    made of are no further rows, except where the manual's words call one of them a command. The names of what changed
    between releases follow."""
    renamed, ends = {}, set()
    for key in ("cmds", "changed"):
        rows = []
        for command in page.get(key, []):
            name = command["n"]
            if name.startswith("\\") and shown_as_environment(command):
                bare = name[1:]
                renamed[name], ends = f"env:{bare}", ends | {f"\\end{bare}"}
                if re.search(rf"\\{re.escape(bare)}(?![A-Za-z])", command.get("doc") or ""):
                    rows.append(command)
                command = command | {"n": f"env:{bare}", "k": "environment"}
            rows.append(command)
        if key in page:
            page[key] = rows
    called = lambda c: re.search(rf"{re.escape(c['n'])}(?![A-Za-z])", c.get("doc") or "")
    for key in ("cmds", "changed"):
        if key in page:
            page[key] = [c for c in page[key] if c["n"] not in ends or called(c)]
    new = lambda names: [renamed.get(n, n) for n in names if n not in ends]
    for change in page.get("tls", {}).values():
        change["gone"], change["new"] = new(change["gone"]), new(change["new"])
        change["sig"] = [[renamed.get(n, n), *said] for n, *said in change["sig"] if n not in ends]
    return renamed.keys() | ends


class Names:
    """Who defines each command, by the runs, and which of them more than one package does."""

    def __init__(self, pages, kernel, rows, needed_by):
        self.kernel, self.needed_by, self.packages = kernel, needed_by, list(rows)
        owners = collections.defaultdict(set)
        for package, page in pages.items():
            for command in page["cmds"]:
                owners[command["n"]].add(package)
        # what stands only inside an environment does not clash where two packages are loaded
        outside = collections.defaultdict(set)
        for package, page in pages.items():
            for command in page["cmds"]:
                if "in" not in command:
                    outside[command["n"]].add(package)
        self.clash = {name: sorted(of) for name, of in outside.items() if len(of) > 1 and name not in kernel}
        self.inside = collections.defaultdict(dict)  # name: {row: the places it stands in}
        for package, page in pages.items():
            for command in page["cmds"]:
                if "in" in command:
                    self.inside[command["n"]][str(rows[package])] = command["in"]
        self.at = {name: [rows[o] for o in sorted(of, key=self.weight)] for name, of in sorted(owners.items())}
        if KERNEL in rows:
            for name in filter(public, kernel):
                self.at[name] = [rows[KERNEL], *(o for o in self.at.get(name, []) if o != rows[KERNEL])]

    def weight(self, package):
        """The most needed definer comes first."""
        return -self.needed_by(package), package

    def order(self, name, rows):
        """Names for documents before those a package keeps to itself, then by the most needed package that has them."""
        internal = bool(letters.INTERNAL.search(letters.plain(name)))
        return internal, -max(self.needed_by(self.packages[row]) for row in rows)

    def by_use(self, name):
        return sorted(self.clash[name], key=self.weight)

    def most_shared(self):
        """`[name, packages, 0, five of them]` of the thirty that most packages define."""
        # `\\file…` are the name, date and version a documented source keeps of itself
        typed = [n for n in self.clash if re.fullmatch(r"\\[A-Za-z]{2,}", n) and not n.startswith("\\file")]
        top = sorted(typed, key=lambda n: (-len(self.clash[n]), n))[:30]
        return [[n, len(self.clash[n]), 0, self.by_use(n)[:5]] for n in top]


def compared(command, page, other):
    """What two pages' runs show of a command both define: how the definitions stand, where each is, and whether the
    usage differs."""
    a, b = defined_on(page, command), defined_on(other, command)
    facts = {
        "how": nature(command, page, other),
        "at": place_of(page, a),
        "theirs": place_of(other, b),
        "args": bool(a and b and a.get("use") != b.get("use")),
    }
    return {k: v for k, v in facts.items() if v}


def clashes_of(name, page, pages, names):
    """The issues of a page's commands that other packages define, and how many of its commands those are."""
    shared = [c for c in sorted({c["n"] for c in page["cmds"] if "in" not in c}) if set(names.clash.get(c, ())) - {name}]
    issues = []
    for command in shared[:SHOWN]:
        for other in [o for o in names.by_use(command) if o != name][:5]:
            issue = {"k": "clash", "n": command, "other": other, "t": f"{command} is also defined by {other}"}
            issues.append(issue | (compared(command, page, pages[other]) if other in pages else {}))
    return issues, len(shared)


def with_numbers(row, page, tag, median):
    """Fills a row from its page."""
    fill(row, Column.NUMBERS, numbers(page, tag, median))
    fill(row, Column.ANALYZED, page["analyzed"].get("day") or 0)


def numbers(page, tag, median):
    """A page's [`Column.NUMBERS`], the page cut to what it shows."""
    if page.pop("unsure", False):
        page["changed"] = "unchecked"
    took = page["run"]["ms"] if "run" in page else 0
    if took and median:
        page["run"]["rel"] = round(took / median, 2)
    last = [t for t in page["tls"].values() if t["to"] == tag]
    return [
        len(page["cmds"]),
        page.get("lintAll"),
        sum(len(t["gone"]) + len(t["sig"]) for t in last),
        max(1, round(100 * page["run"]["rel"])) if took and median else 0,
        took,
    ]


def shown(page):
    """A page without what only other pages, the totals or the package's details need, and without what is not known."""
    for of in (page.get("cmds"), page.get("changed")):
        for command in of if isinstance(of, list) else ():
            command.pop("h", None)
    page.pop("why", None)
    page["analyzed"] = {k: v for k, v in page["analyzed"].items() if v not in (None, "")}
    return {k: v for k, v in page.items() if k not in ("engines", "models", "uses") and v not in (None, [], {})}


def compared_releases(pages, years, needed_by):
    """What [`common`] finds, with the packages behind its two plots by name, and the packages behind each number."""
    both, behind = common(pages, years)
    if "loads" in both:
        # the packages that do not load, with the run's reason and, where it recorded one, what it takes
        failing = {}
        for name in sorted(behind["loads"], key=lambda n: (-needed_by(n), n)):
            why = pages[name].get("why", {})
            in_years = {y: ["bad", *why.get(y, ["", ""])] for y, names in behind["bad"].items() if name in names}
            if in_years:
                failing[name] = in_years | {y: None for y, names in behind["open"].items() if name in names}
        both["loads"]["names"] = [[n, of] for n, of in failing.items()]
    if "changes" in both:
        # what each of the plot's packages changed: [name, from, to, gone, called otherwise, new]
        rows = []
        for pair in both["changes"]["pairs"]:
            for name in behind["changes"]:
                change = pages[name]["tls"][str(pair["from"])]
                counts = [len(change[k]) for k in ("gone", "sig", "new")]
                if any(counts):
                    rows.append([name, pair["from"], pair["to"], *counts])
        both["changes"]["rows"] = sorted(rows, key=lambda r: (-r[3] - r[4], -needed_by(r[0]), r[0], r[1]))
    return both, behind


def by_release(page, years, detail):
    """Moves what a page has of each release into the lists beside the package's other ones."""
    count = {y: c for y, (_, c) in page.pop("years").items()}
    versions, dates = page.pop("versions"), page.pop("dates")
    detail["c"] = [count.get(str(y)) for y in years]
    # the catalogue names no version of many packages, and a package newer than the lists is in none of them: what the
    # files say of themselves
    listed = detail.get("v") or [None] * len(years)
    detail["v"] = [v or versions.get(str(y), v) for y, v in zip(years, listed)]
    if dates:
        detail["d"] = [dates.get(str(y), "") for y in years]


def issues(pages, rows, year):
    """`[row, kind, text]` of every page's issues, and of what went or is called otherwise since the release before."""
    out = [[rows[n], i["k"], i["t"]] for n, page in sorted(pages.items()) for i in page["issues"]]
    for n, page in sorted(pages.items()):
        for since, t in sorted(page["tls"].items()):
            if t["to"] == year:
                out += [[rows[n], "gone", f"{c} was there in TeX Live {since} and is gone"] for c in t["gone"]]
                out += [[rows[n], "sig", f"{was} is now {now}"] for _, was, now in t["sig"]]
    return out


def commands_of(got):
    """`({package: the names of its commands}, which of the packages the search by command reads)` of a pack."""
    from_git = {e["name"]: e["page"] for e in got["git"] if e["page"]}
    found = {}
    for name, page in (from_git | got["ctan"] | got["pages"]).items():
        with_environments(page)
        found[name] = {c["n"] for c in page["cmds"]}
    return found, set(got["pages"])


def export(got, releases, index, shards, lists_):
    """The files and numbers satex's runs ([`gathered`]) add to the page: fills `index`, `shards` and `lists_`, gives
    `{file name: value}`. Only what a run showed is there. A package without a finished run stays without a page."""
    years, kernel = sorted(releases), set(got["kernel"])
    with_times(got)
    by_page = {name: with_environments(page) for name, page in got["pages"].items()}
    for page in [*got["ctan"].values(), *(e["page"] for e in got["git"] if e["page"])]:
        with_environments(page)
    # LaTeX's own environments are rows of its page, not names of commands as well
    kernel -= by_page.get(KERNEL, set())
    undated = [n for of in ("pages", "ctan") for n, page in got[of].items() if not page["analyzed"].get("day")]
    if undated:
        some = ", ".join(sorted(undated)[:5])
        print(f"texlive: the pages of {len(undated)} packages name no day of an analysis: {some}", file=sys.stderr)
    rows = {row[Column.NAME]: i for i, row in enumerate(index["packages"])}
    needed_by = lambda name: field(index["packages"][rows[name]], Column.NEEDED_BY)
    pages = {name: page for name, page in got["pages"].items() if name in rows}
    detail_of = lambda name: shards[shard_of(name)][name]
    names = Names(pages, kernel, rows, needed_by)
    index["stats"]["clashes"] = names.most_shared()
    for name, page in pages.items():
        clashing, count = clashes_of(name, page, pages, names)
        page["issues"] += clashing
        page["counts"] = {"clash": count}
    per_year, bad = by_year(pages, years)
    both, behind = compared_releases(pages, years, needed_by)
    timed = [page["run"]["ms"] for page in pages.values() if "run" in page]
    median = statistics.median(timed) if timed else 0
    for release in index["releases"]:
        release["kernel"] = release["kernel"] or got["dates"].get(str(release["year"]), "")
    files = {}
    for name, page in pages.items():
        with_numbers(index["packages"][rows[name]], page, years[-1], median)
        by_release(page, years, detail_of(name))
    with_users(pages)
    index["stats"]["classes"] = classes_of(pages)
    remodeled = with_models(pages, rows, files, names.at)
    if past := history(pages, rows):
        files |= letters.split("e", past, lambda name: names.order(name, [of[0] for of in past[name]]))
    if names.at:
        by_use = lambda name: names.order(name, names.at[name])
        files |= letters.split("n", names.at, by_use) | letters.inside(names.at, by_use)
        if names.inside:
            files |= letters.split("in", dict(names.inside), by_use)
    if pages:
        index["stats"]["sat"] = totals(pages, releases[years[-1]], names.clash, years[-1]) | {
            "releases": per_year,
            "options": list(remodeled),
            "common": both,
            "machine": got["timing"]["machine"],
            "years": {str(y): "list" if of is None else "run" for y, of in zip(years, per_year)},
            "ctan": [len(got["ctan"]), sum(field(r, Column.WHERE) == ONLY for r in index["packages"])],
        }
        as_rows = lambda found: sorted(rows[n] for n in found)
        lists_ |= listed(pages, names.clash, rows) | {"options": remodeled}
        # the packages by what they launch, for filters
        ran = {name: page["programs"] for name, page in pages.items() if page.get("programs")}
        lists_["programs"] = {
            "runs": as_rows(ran),
            "allowed": as_rows(n for n, of in ran.items() if of["allowed"]),
            "beyond": as_rows(n for n, of in ran.items() if of["allowed"] is False),
            "asks": as_rows(n for n, of in ran.items() if of["asks"]),
        }
        lists_["bad"] = {y: as_rows(of) for y, of in bad.items()}
        lists_["common"] = {
            k: {y: as_rows(names_) for y, names_ in of.items() if names_} if isinstance(of, dict) else as_rows(of)
            for k, of in behind.items()
        }
        files["issues.json"] = issues(pages, rows, years[-1])
    files |= {f"p/{name}.json": shown(page) for name, page in pages.items()}
    from_ctan = {name: page for name, page in got["ctan"].items() if name not in pages}
    files |= ctan_pages(from_ctan, index, rows, median) | git_pages(got["git"], index, shards, median)
    engines = with_engines(got, index, shards)
    lists_["engines"] = by_engine(engines, {row[Column.NAME]: i for i, row in enumerate(index["packages"])})
    lists_["redefines"] = redefining(pages | got["ctan"], {row[Column.NAME]: i for i, row in enumerate(index["packages"])})
    for name, runs in got["open"].get(str(years[-1]), {}).items():
        # without a page nothing else says that it was tried
        if name in rows and name not in pages and runs.get("load", NOT_RUN) != NOT_RUN:
            detail_of(name)["open"] = runs["load"]
    if got.get("news"):
        files["news.json"] = {k: got["news"][k] for k in ("checked", "events", "failed")}
    return files


def redefining(pages, rows):
    """`{command: [[row, file, line]]}` of the commands a package sets anew."""
    out = collections.defaultdict(list)
    for name, page in pages.items():
        changed = page.get("changed")
        for command in changed if isinstance(changed, list) else ():
            out[command["n"]].append([rows[name], Path(page["files"][command["f"]]).name, command["l"]])
    return dict(sorted(out.items()))


def with_engines(got, index, shards):
    """`{package: {program: its state}}` of every row satex loaded, also in its details."""
    of_git = {entry["name"]: entry["page"] for entry in got["git"] if entry["page"]}
    pages = got["pages"] | got["ctan"] | of_git
    found = {
        row[Column.NAME]: pages[row[Column.NAME]]["engines"] for row in index["packages"] if row[Column.NAME] in pages
    }
    for name, states in found.items():
        shards[shard_of(name)].setdefault(name, {})["engines"] = states
    return found


def with_users(pages):
    """Adds to each file of `own` the packages with a file that loads it."""
    loads = loads_of(pages)
    for name, page in pages.items():
        for file, about in page["own"].items():
            about["users"] = sorted(loads.get(file, {}).keys() - {name})


def classes_of(pages):
    """`[class file, how many packages load it]`, the most used first."""
    used = [(file, len(by)) for file, by in loads_of(pages).items() if file.endswith(".cls")]
    return sorted(used, key=lambda of: (-of[1], of[0]))


def with_models(pages, rows, files, at):
    """Adds the feature models of each page to `files` and the names of the options to `at`. Gives `{release: the
    packages whose options changed in it}`."""
    changed = {}
    for name, page in sorted(pages.items()):
        shown_ = models.shown(page["models"])
        if not shown_:
            continue
        first, later = models.parts(shown_)
        files[f"m/{name}.json"] = columns.packed(first)
        if later:
            files[f"h/{name}.json"] = columns.packed(later)
        page["modeled"] = sorted(shown_)
        for option in models.option_names(shown_):
            at.setdefault(f"key:{option}", []).append(rows[name])
        for year in {step["year"] for of in shown_.values() for step in of["steps"]}:
            changed.setdefault(year, []).append(rows[name])
    return {year: sorted(of) for year, of in sorted(changed.items())}


def ctan_pages(pages, index, rows, median):
    """The pages of the packages only CTAN has, and of those new in TeX Live until a run of it has them: one release
    each, the archive of the day of the run."""
    files = {}
    for name, page in pages.items():
        if name not in rows:
            continue
        for k in ("dates", "years", "works", "ran", "versions"):
            page.pop(k)
        with_numbers(index["packages"][rows[name]], page, None, median)
        short = index["short"][rows[name]]
        if not short[1]:
            styles = {Path(f).name for f in page["files"] if f.endswith((".sty", ".cls"))}
            short[1] = " ".join(sorted(styles | {page["main"]}))
        files[f"p/{name}.json"] = shown(page)
    return files


def with_tags(page, releases, year):
    """A repository's page with the tags in place of their numbers, and each release's date in `releases`."""
    tags, dates = [r["tag"] for r in releases], page.pop("dates")
    for k in ("versions", "years"):
        page.pop(k)
    for number, date in dates.items():
        releases[int(number)]["date"] = date
    page["ran"] = [tags[k] for k in page["ran"]]
    page["works"] = {tags[int(k)]: v for k, v in page["works"].items()}
    page["tls"] = {tags[int(a)]: t | {"to": tags[t["to"]]} for a, t in page["tls"].items()}
    page["tl"], page["commit"] = year, releases[-1].get("commit")
    return max(dates.values(), default="")


def git_pages(entries, index, shards, median):
    """Rows and pages of the packages from repositories ([`extra`]), whose tags stand for the years."""
    # the distributions have the same package where its catalogue entry names the repository
    known = {}
    for shard in shards:
        for name, d in shard.items():
            if url := d.get("contact", {}).get("repository"):
                known[url.rstrip("/").lower()] = name, d
    files = {}
    for e in entries:
        name, page, releases = e["name"], e["page"], e["releases"]
        row, short = [name, 0, 0, [], [], e["size"], GIT, GIT], ["", ""]
        fill(row, Column.SOURCE, len(index["sources"]))
        index["sources"].append({"git": e["url"]})
        detail = {"kind": "git", "url": e["url"], "releases": releases}
        if e.get("readme"):
            detail["readme"] = e["readme"]
        # one of a folder of the repository is not the repository's package
        if name.count("/") == 1 and (same := known.get(e["url"].lower())):
            detail |= {"same": same[0]} | {k: same[1][k] for k in ("ship", "ctan", "long") if k in same[1]}
        if page:
            made = with_tags(page, releases, index["years"][-1])
            with_numbers(row, page, releases[-1]["tag"], median)
            if made:
                fill(row, Column.YEAR, int(made[:4]))
            title = re.sub(r"^[\d/-]+\s*((version )?v?[\d.]+\w*\s*)?", "", page["ident"])
            short = [title, " ".join(e["styles"])]
            files[f"p/{name.replace('/', '~')}.json"] = shown(page)
        index["packages"].append(row)
        index["short"].append(short)
        shards[shard_of(name)][name] = detail
    return files
