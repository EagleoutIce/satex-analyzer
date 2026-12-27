"""OUT/status.txt: how far a collection is, for who looks at it."""

import contextlib
import datetime
import threading
import time

from .machine import read_kept

EVERY, HOUR = 60, 3600  # seconds


class Progress:
    def __init__(self, out, runner, todo):
        self.out, self.runner, self.todo = out, runner, todo
        self.seen, self.counts = {}, []  # run: when its record was written, and its failure; (time, runs done)

    def read(self):
        for task in self.todo:
            at = task.kept_at(self.out)
            with contextlib.suppress(FileNotFoundError):
                written = at.stat().st_mtime
                if self.seen.get(task, (0, None))[0] != written:
                    record = read_kept(at) or {}
                    self.seen[task] = written, record.get("failed") and (record["failed"], record.get("command", ""))

    def lines(self):
        """The text. The end is that at the speed of the last hour."""
        self.read()
        done = len(self.seen)
        now, room = time.time(), self.runner.room
        self.counts = [(at, count) for at, count in self.counts if at > now - HOUR] + [(now, done)]
        since, before = self.counts[0]
        rate = (done - before) / max(now - since, 1)
        end = f"{datetime.datetime.fromtimestamp(now + (len(self.todo) - done) / rate):%F %H:%M}" if rate else "unknown"
        failed = {task: why for task, (_, why) in self.seen.items() if why}
        loads = [task for task in self.todo if task.stage == "load"]
        whole = {task.package for task in loads} - {task.package for task in loads if task not in self.seen}
        yield f"{datetime.datetime.fromtimestamp(now):%F %H:%M}"
        yield f"{done} of {len(self.todo)} runs done, {len(failed)} of them failed"
        yield f"{len(whole)} packages have all their loads"
        yield f"{HOUR * rate:.0f} runs an hour, the end at {end}"
        yield f"{len(self.runner.live)} satex run" + (f", others wait: {room.why}" if room.why else "")
        yield f"{room.used / (1 << 30):.1f} GB used"
        for task, (why, command) in failed.items():
            yield f"\nFAILED {task.year} {task.stage} {task.path}: {why}\n  {command}"

    def write(self):
        part = self.out / "status.part"
        part.write_text("\n".join(self.lines()) + "\n", encoding="utf-8")
        part.replace(self.out / "status.txt")

    @contextlib.contextmanager
    def kept_up(self):
        """Writes the file each minute and at the end."""
        over = threading.Event()

        def write():
            while not over.wait(EVERY):
                self.write()

        thread = threading.Thread(target=write, daemon=True)
        self.write()
        thread.start()
        try:
            yield
        finally:
            over.set()
            thread.join()
            self.write()
