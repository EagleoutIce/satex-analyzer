#!/usr/bin/env python3
"""same_times.py FROM TO: gives each file of the work copy TO the times of the same file in FROM.

Cargo takes a file as built when it is older than the build. After target/ was copied from FROM to TO,
a file with FROM's content therefore gets FROM's time, and any other file the present: it may be older
than FROM's build and yet was never built. A folder counts as the same when it lists the same names.
"""
import filecmp
import os
import sys

SKIP = {".git", "target", "node_modules"}


def same_times(src: str, dst: str) -> int:
    """Returns how many files differ."""
    differ = 0
    for folder, dirs, files in os.walk(dst):
        dirs[:] = [d for d in dirs if d not in SKIP and not os.path.islink(os.path.join(folder, d))]
        there = os.path.normpath(os.path.join(src, os.path.relpath(folder, dst)))
        for name in files:
            ours, theirs = os.path.join(folder, name), os.path.join(there, name)
            if os.path.islink(ours) or not os.path.isfile(ours):
                continue
            stat = os.stat(theirs) if os.path.isfile(theirs) else None
            if stat and filecmp.cmp(ours, theirs, shallow=False) and os.stat(theirs).st_mtime_ns == stat.st_mtime_ns:
                os.utime(ours, ns=(stat.st_atime_ns, stat.st_mtime_ns))
            else:
                os.utime(ours)
                differ += 1
    # Folders last, innermost first: nothing above changes them any more.
    for folder, dirs, files in os.walk(dst, topdown=True):
        dirs[:] = [d for d in dirs if d not in SKIP and not os.path.islink(os.path.join(folder, d))]
        there = os.path.normpath(os.path.join(src, os.path.relpath(folder, dst)))
        names = {n for n in os.listdir(folder) if n not in SKIP}
        if os.path.isdir(there) and names == {n for n in os.listdir(there) if n not in SKIP}:
            stat = os.stat(there)
            os.utime(folder, ns=(stat.st_atime_ns, stat.st_mtime_ns))
        else:
            os.utime(folder)
    return differ


if __name__ == "__main__":
    print(f"{same_times(*sys.argv[1:3])} files differ from {sys.argv[1]}", file=sys.stderr)
