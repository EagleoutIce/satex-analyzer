"""The queue of the runs, and when a run may start on a machine that has other work."""

import concurrent.futures
import contextlib
import os
import re
import threading
import time
from pathlib import Path

from .machine import size_below

STARTS = 5  # failed ones in a row after which satex itself is taken to be broken


class Over(Exception):
    """The time for the runs is up."""


class NoStart(Exception):
    """satex does not start: no package can be said to have failed."""


class Room:
    """What the runs leave to others. With less than `memory` bytes or `disk` bytes free, or more than `most` bytes in
    OUT, no run starts. Above a `load` only the `always` oldest pieces of work go on."""

    def __init__(self, out, always=1, load=0.0, memory=0, disk=0, most=float("inf")):
        self.out, self.always, self.load, self.memory, self.disk, self.most = out, always, load, memory, disk, most
        self.lock, self.end, self.over = threading.RLock(), float("inf"), threading.Event()
        self.turns, self.running, self.failed, self.why = [], [], 0, ""
        self.used, self.measured = 0, float("-inf")

    @contextlib.contextmanager
    def turn(self):
        """The calling thread's piece of work, which ages with those begun after it."""
        me = threading.get_ident()
        self.turns.append(me)
        try:
            yield
        finally:
            self.turns.remove(me)

    def lacks(self):
        """What the machine has not got for the calling thread's next run, "" for nothing."""
        free = os.statvfs(self.out)
        if free.f_bavail * free.f_frsize < self.disk:
            return "the disk is nearly full"
        if self.size() > self.most:
            return f"{self.out} has its {self.most >> 30} GB"
        if spare_memory() < self.memory:
            return f"{spare_memory() >> 30} GB of memory are free"
        if threading.get_ident() in self.turns[: self.always] or os.getloadavg()[0] <= self.load:
            return ""
        return f"the load is {os.getloadavg()[0]:.0f}"

    def size(self):
        if time.monotonic() - self.measured > 600:
            self.used, self.measured = size_below(self.out), time.monotonic()
        return self.used

    def wait(self):
        """Returns when the calling thread's next run may start."""
        while True:
            if self.over.is_set() or time.monotonic() > self.end:
                raise Over
            self.why = self.lacks()
            if not self.why:
                return
            self.over.wait(5)

    @contextlib.contextmanager
    def run(self):
        """A run. Gives what tells whether it has to end: the newest one, once half of the `memory` is gone."""
        me = threading.get_ident()
        self.running.append(me)
        try:
            yield lambda: self.running[-1] == me and spare_memory() < self.memory // 2
        finally:
            self.running.remove(me)

    def started(self, why=None):
        """Counts the starts that failed, `why` the reason of one."""
        with self.lock:
            self.failed = self.failed + 1 if why else 0
            if self.failed >= STARTS:
                raise NoStart(f"satex did not start {STARTS} times in a row: {why}")


def spare_memory():
    """Bytes. Without a system that says so, enough."""
    try:
        return int(re.search(r"MemAvailable:\s*(\d+)", Path("/proc/meminfo").read_text())[1]) << 10
    except OSError:
        return 1 << 62


def work_off(room, todo, make, jobs=1, most=float("inf")):
    """`make`s, `jobs` at once, what `todo` yields, at most `most`, until the time of the `room` is up. Gives what was
    made. An error of one ends all."""
    waiting, made, lock = iter(todo), [], threading.Lock()

    def work():
        while not room.over.is_set() and time.monotonic() < room.end:
            with lock:
                item = next(waiting, None) if len(made) < most else None
                if item is None:
                    return
                made.append(item)
            try:
                with room.turn():
                    make(item)
            except Over:
                made.remove(item)
            except BaseException:
                room.over.set()
                raise

    with concurrent.futures.ThreadPoolExecutor(jobs) as pool:
        for thread in [pool.submit(work) for _ in range(jobs)]:
            thread.result()
    return made
