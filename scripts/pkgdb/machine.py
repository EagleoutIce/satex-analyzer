"""Child processes, and files that are kept whole or not at all."""

import contextlib
import fcntl
import gzip
import json
import os
import re
import signal
import subprocess
import sys
import tempfile
import time
import typing
from pathlib import Path


# a child ends with the thread that waits for it, however that ends
ENDS = ["/usr/bin/setpriv", "--pdeathsig", "KILL"] if Path("/usr/bin/setpriv").exists() else []


def said_by(args, limit, env):
    """What a short call prints, "" where it does not end within `limit` seconds. Nothing of it stays behind."""
    p = subprocess.Popen(
        [*ENDS, *args],
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
        stdin=subprocess.DEVNULL,
        env=env,
        start_new_session=True,
    )
    try:
        return p.communicate(timeout=limit)[0].decode("utf-8", "replace")
    except subprocess.TimeoutExpired:
        return ""
    finally:
        with contextlib.suppress(ProcessLookupError):
            os.killpg(p.pid, signal.SIGKILL)
        p.stdout.close()
        p.wait()


class Ended(typing.NamedTuple):
    """How a program ended: its exit code, what it printed, its seconds of computing, and whether its time was up."""

    code: int
    out: bytes
    said: str
    computing: float
    late: bool
    shed: bool  # ended for others on the machine


WAIT = 10  # wall seconds a run may take per second of computing it may use
OUT_OF_TIME = {-signal.SIGXCPU, 128 + signal.SIGXCPU}  # a program that ran in another one gives the second


def limited(args, limit, env, folder, live, shed=lambda: False):
    """Runs a program for at most `limit` seconds of computing. On a busy machine it may wait [`WAIT`] times as long.
    `live` holds its process group meanwhile. It is ended when `shed` says so, asked once a second."""
    with tempfile.TemporaryFile(dir=folder) as out, tempfile.TemporaryFile(dir=folder) as err:
        p = subprocess.Popen(
            [*ENDS, "/bin/sh", "-c", 'ulimit -S -t "$0"; exec "$@"', str(limit), *args],
            env=env,
            cwd=folder,
            stdin=subprocess.DEVNULL,
            stdout=out,
            stderr=err,
            start_new_session=True,
        )
        live.add(p.pid)
        end, late, dropped, asked = time.monotonic() + limit * WAIT, False, False, time.monotonic()
        while True:
            pid, status, used = os.wait4(p.pid, os.WNOHANG)
            if pid:
                break
            if time.monotonic() > end and not late:
                os.killpg(p.pid, signal.SIGKILL)
                late = True
            if not dropped and time.monotonic() - asked > 1:
                asked, dropped = time.monotonic(), shed()
                if dropped:
                    os.killpg(p.pid, signal.SIGKILL)
            time.sleep(0.02)
        live.discard(p.pid)
        p.returncode = os.waitstatus_to_exitcode(status)
        out.seek(0), err.seek(0)
        late = late or p.returncode in OUT_OF_TIME
        said = err.read().decode("utf-8", "replace")
        return Ended(p.returncode, out.read(), said, used.ru_utime + used.ru_stime, late, dropped)


@contextlib.contextmanager
def alone(path):
    """Holds the lock file `path`, which names this process. Ends the program where another one has it."""
    with open(path, "a+", encoding="utf-8") as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except OSError:
            sys.exit(f"another run writes to {path.parent}")
        lock.truncate(0)
        lock.write(f"{os.getpid()}\n")
        lock.flush()
        yield


def processor():
    """The processor's name without its marks, "" where the system does not tell."""
    info = Path("/proc/cpuinfo")
    model = re.search(r"model name\s*: (.*)", info.read_text()) if info.exists() else None
    name = re.sub(r"\s*(\(R\)|\(TM\)|@.*|\d+-Core Processor.*|with .*)", "", model[1]).strip() if model else ""
    return f"{name}, one core" if name else ""


class Cut(Exception):
    """A run that a limit of time or memory ended: what it would have said is unknown, and asked again another time."""


def keep(at, record):
    at.parent.mkdir(parents=True, exist_ok=True)
    part = at.with_suffix(".part")
    part.write_bytes(gzip.compress(json.dumps(record, ensure_ascii=False).encode(), 6, mtime=0))
    part.replace(at)


def size_below(folder):
    """Bytes of the files below it, those that go meanwhile left out."""
    total = 0
    for at, _, names in os.walk(folder):
        for name in names:
            with contextlib.suppress(FileNotFoundError):
                total += os.stat(os.path.join(at, name)).st_size
    return total


def read_kept(path):
    try:
        return json.loads(gzip.decompress(path.read_bytes()))
    except (OSError, EOFError, ValueError):
        return None


def today():
    """The day by UTC, in days since 1970: when a record was made. A record that is used again keeps its own."""
    return int(time.time() // 86400)
