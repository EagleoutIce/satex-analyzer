"""What comes from elsewhere: CTAN's catalogue, archives, repositories and the kept pack."""

import hashlib
import http.client
import io
import json
import os
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request
import zipfile

from .machine import keep, read_kept
from .pack import unpack
from .tlpdb import fetch_lists

AGENT = "tex-database"
PACK = "texdb-pack"  # the artifact with the pack
MOST_FETCHED, MOST_SIZE, MOST_FILES, MOST_FILE = (
    64 << 20,
    512 << 20,
    20_000,
    128 << 20,
)  # the last three as `archive:` in satex.yaml


def extra_list(text):
    """`(url, folder, [(tag, pin)])` of each line of packages-extra.txt."""
    out = []
    for line in text.splitlines():
        url, *rest = line.split("#")[0].split() or [""]
        if not url:
            continue
        pins = [tuple(x.split("=", 1)) for x in rest if re.fullmatch(r"[\w.+-]+=(?:[0-9a-f]{40}|[0-9a-f]{64})", x)]
        folders = [x for x in rest if "=" not in x]
        if (
            not re.fullmatch(r"https://[\w.-]+(?:/[\w.~+-]+)+", url)
            or len(pins) + len(folders) != len(rest)
            or not pins
            or len(folders) > 1
            or ".." in "".join(folders)
        ):
            raise ValueError(f"not a pinned package: {line}")
        out.append((url, folders[0].strip("/") if folders else "", pins))
    return out


def extra_name(url, folder=""):
    """`owner/repo[/folder]`, the name a package from outside has on its page."""
    return "/".join([*url.split("/")[-2:], *([folder] if folder else [])])


def at_commit(url, pin):
    """(archive, page of a file) addresses of a commit: GitLab's own, else the form GitHub, Codeberg and Gitea share."""
    if "gitlab" in url.split("/")[2]:
        return f"{url}/-/archive/{pin}/{url.rsplit('/', 1)[1]}-{pin}.tar.gz", f"{url}/-/blob/{pin}"
    return f"{url}/archive/{pin}.tar.gz", (
        f"{url}/blob/{pin}" if url.split("/")[2] == "github.com" else f"{url}/src/commit/{pin}"
    )


def fetched(url, pin, at):
    """The archive of one pin, kept in `at`. A commit names its bytes to the host, a SHA-256 is checked here."""
    if not at.exists():
        commit = len(pin) == 40
        data = fetch(at_commit(url, pin)[0] if commit else url, MOST_FETCHED)
        if not commit and hashlib.sha256(data).hexdigest() != pin:
            raise ValueError(f"{url}: not the pinned archive")
        at.parent.mkdir(parents=True, exist_ok=True)
        at.write_bytes(data)
    return at.read_bytes()


def unpacked(data, to):
    """Writes an archive's plain files below `to`: no link, no path that leaves it, within the limits. Nothing of it
    runs."""
    if data[:2] == b"PK":
        z = zipfile.ZipFile(io.BytesIO(data))
        entries = [(i.filename, i.file_size, lambda i=i: z.open(i)) for i in z.infolist() if not i.is_dir()]
    else:
        t = tarfile.open(fileobj=io.BytesIO(data))
        entries = []
        for m in t:
            if m.isfile():
                entries.append((m.name, m.size, lambda m=m: t.extractfile(m)))
            if len(entries) > MOST_FILES:
                break
    if (
        len(entries) > MOST_FILES
        or sum(s for _, s, _ in entries) > MOST_SIZE
        or any(s > MOST_FILE for _, s, _ in entries)
    ):
        raise ValueError("the archive is too large")
    shutil.rmtree(to, ignore_errors=True)
    for name, size, content in entries:
        parts = name.split("/")
        if name.startswith("/") or ".." in parts or "\\" in name or ":" in name or "\0" in name:
            raise ValueError(f"the archive holds the path {name!r}")
        path = to.joinpath(*[x for x in parts if x not in ("", ".")])
        path.parent.mkdir(parents=True, exist_ok=True)
        with content() as f:
            path.write_bytes(f.read(size))


CTAN = "https://ctan.org/json/2.0"
FAILURES = 20  # requests in a row after which it is taken to be away


def record_of(key):
    """CTAN's own record of a package, not more than one a second."""
    time.sleep(1)
    record = json.loads(fetch(f"{CTAN}/pkg/{urllib.parse.quote(key)}", 1 << 20))
    return {k: v for k, v in record.items() if v and k not in ("id", "key")}


def ask_records(keys, packages, until=float("inf")):
    """Puts the records of `keys` at the end of `packages`. One that cannot be had is named and stays as it was. At the
    time `until` of the monotonic clock it gives up with a `TimeoutError`, and `packages` keeps what there is."""
    wrong = 0
    for i, key in enumerate(keys):
        if time.monotonic() >= until:
            raise TimeoutError(f"no time for {len(keys) - i} records of CTAN, the next run asks them")
        try:
            record = record_of(key)
            packages.pop(key, None)
            packages[key] = record
            wrong = 0
        except (OSError, ValueError) as why:
            print(f"{key}: {why}", file=sys.stderr, flush=True)
            wrong += 1
        if wrong > FAILURES:
            raise ConnectionError("CTAN does not answer")


def catalogue(args):
    """CTAN's record of every package and the people's names, in OUT/catalogue.json.gz as `{"packages": {key: record},
    "people": {id: name}}`. First what is missing, then the `--again` ones asked longest ago: the packages stand in the
    order they were asked in."""
    at = args.out.resolve() / "catalogue.json.gz"
    packages = (read_kept(at) or {}).get("packages", {})
    parts = ("givenname", "von", "familyname", "junior")
    authors = json.loads(fetch(f"{CTAN}/authors", 16 << 20))
    people = {a["key"]: " ".join(a[k] for k in parts if a.get(k)) for a in authors}
    keys = [e["key"] for e in json.loads(fetch(f"{CTAN}/packages", 16 << 20))]
    todo = [k for k in keys if k not in packages] + [k for k in packages if k in set(keys)][: args.again]
    for i in range(0, len(todo), 200):
        ask_records(todo[i : i + 200], packages)
        keep(at, {"packages": packages, "people": people})
        print(min(i + 200, len(todo)), "of", len(todo), flush=True)


def lists(args):
    """The package list of each release of `--years`, as YEAR.gz into `--to`. A year without one is named and left
    open: the pack keeps the pages it had of it."""
    for year in fetch_lists(args.to, f"https://github.com/{args.repo}", args.kept, args.years):
        print(f"::warning::TeX Live {year}: no package list")


class TooLarge(ValueError):
    """More bytes than are fetched of one address."""


def fetch(url, most):
    """The bytes behind an https address, `most` at most."""
    with urllib.request.urlopen(urllib.request.Request(url, headers={"User-Agent": AGENT}), timeout=60) as r:
        if not r.url.startswith("https://"):
            raise ValueError(f"{url} leads to {r.url}")
        data = r.read(most + 1)
    if len(data) > most:
        raise TooLarge(f"the archive is larger than {most >> 20} MiB")
    return data


def pins(args):
    """The line of a repository on any git host for packages-extra.txt, with its last release tags (`--tags`)."""
    url = args.url.rstrip("/").removesuffix(".git")
    if not url.startswith("https://"):
        sys.exit("only https")
    out = subprocess.run(
        ["git", "ls-remote", "--tags", "--sort=v:refname", "--", url],
        capture_output=True,
        text=True,
        timeout=60,
        check=True,
        env=os.environ | {"GIT_TERMINAL_PROMPT": "0"},
    ).stdout
    print(url, *(f"{t}={c}" for t, c in tagged(out)[-args.tags :]))


def tagged(listing):
    """`[(tag, commit)]` of `git ls-remote --tags`, oldest first: an annotated tag's commit is on its `^{}` line."""
    tags = {}
    for line in listing.splitlines():
        commit, _, ref = line.partition("\t")
        tags[ref.removeprefix("refs/tags/").removesuffix("^{}")] = commit
    return [(t, c) for t, c in tags.items() if re.fullmatch(r"[\w.+-]+", t)]


def is_ours(artifact):
    """Whether a run on this repository's `main` made it: a pull request from the `main` of a fork has that branch
    too."""
    run = artifact["workflow_run"]
    own = run["head_repository_id"] == run["repository_id"]
    return own and run["head_branch"] == "main" and not artifact["expired"]


def latest(args):
    """Puts the artifact NAME of the last run of texdb.yml on the default branch that made one into `--to`. Where there
    is none, or a pack that this program does not read, `--to` gets what `--or` has, and the reason is printed. An
    artifact that is there but does not come ends the program: a run that went on without it would start anew, and what
    it makes would take the place of all that was found."""
    shutil.rmtree(args.to, ignore_errors=True)
    try:
        listing = json.loads(patiently(lambda: asked(args.repo, f"actions/artifacts?name={args.name}&per_page=30").read()))
        found = next(filter(is_ours, listing["artifacts"]), None)
        if not found:
            raise LookupError("no run made one")
        with tempfile.TemporaryFile() as archive:
            patiently(lambda: artifact_into(args.repo, found["id"], archive))
            zipfile.ZipFile(archive).extractall(args.to)
        if args.name == PACK:
            unpack(args.to)
    except (LookupError, ValueError, SystemExit) as why:
        shutil.rmtree(args.to, ignore_errors=True)
        if args.fallback:
            shutil.copytree(args.fallback, args.to)
        return print(f"::warning::no {args.name} of texdb.yml ({type(why).__name__}: {why}), {args.fallback or 'nothing'} instead")
    print(f"the {args.name} of {found['created_at']}")


def patiently(ask, waits=(5, 30, 120)):
    """What `ask` gives, asked again after each of the `waits` where the network fails."""
    for wait in waits:
        try:
            return ask()
        except (OSError, http.client.HTTPException) as why:
            print(f"{type(why).__name__}: {why}, again in {wait} s", file=sys.stderr)
            time.sleep(wait)
    return ask()


def artifact_into(repo, number, archive):
    """Writes the artifact of that number into the file `archive`, from its start."""
    archive.seek(0)
    archive.truncate()
    with asked(repo, f"actions/artifacts/{number}/zip") as answer:
        shutil.copyfileobj(answer, archive)


def asked(repo, path):
    """GitHub's open answer. An archive is in a storage elsewhere, which must not get the token."""
    headers = {"Accept": "application/vnd.github+json", "Authorization": f"Bearer {os.environ['GITHUB_TOKEN']}"}
    request = urllib.request.Request(f"https://api.github.com/repos/{repo}/{path}", headers=headers)
    request.add_header("User-Agent", AGENT)
    try:
        return urllib.request.build_opener(NoRedirect).open(request, timeout=60)
    except urllib.error.HTTPError as moved:
        if moved.code not in (301, 302, 307, 308):
            raise
        return urllib.request.urlopen(moved.headers["Location"], timeout=60)


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *_):
        return None
