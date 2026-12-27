"""Values by name, in files by the first letters of the names: a search reads only those on the way to what it looks for.

`KIND/.json` holds the names asked for most. Those it has no room for are in `KIND/-61.json` when they begin with an
`a`, what that has no room for in `KIND/-61-62.json`, and so on: a file is called by the code points of its letters."""

import collections
import json
import re

SIZE = 60_000  # characters of a file
FEW = SIZE // 20  # names with one letter that take less have no file of their own
MOST = 1000  # names of a group of three letters
INTERNAL = re.compile(r"[@_:]")
SORT = re.compile(r"\\|env:|fn:|key:/?")  # the start that says of which sort a name is


def plain(name):
    """The letters by which a name is found."""
    return SORT.sub("", name, count=1).lower() or name


def file_of(kind, start):
    return f"{kind}/{''.join(f'-{ord(letter):x}' for letter in start)}.json"


def found(kind, name, read):
    """The value of `name`, `read(file)` a file of [`split`] or None; None where none has it."""
    letters = plain(name)
    for end in range(len(letters) + 1):
        if name in (here := read(file_of(kind, letters[:end])) or {}):
            return here[name]
    return None


def split(kind, values, order):
    """The files of `values` `{name: value}`, those first by `order(name)` nearest to the first file."""
    size = {name: len(json.dumps([name, value])) for name, value in values.items()}
    files = {}

    def file(start, names):
        """Fills the file of `start` with `names`, as many as it has room for."""
        below = collections.defaultdict(list)
        for name in names:
            below[plain(name)[len(start) :][:1]].append(name)
        total = lambda of: sum(size[name] for name in of)
        whole = [letter for letter, of in below.items() if not letter or total(of) < FEW]
        here = [name for letter in whole for name in below.pop(letter)]
        room = SIZE - total(here)
        for name in names:
            of = below.get(plain(name)[len(start) :][:1])
            if of and room >= size[name]:
                room -= size[name]
                of.remove(name)
                here.append(name)
        files[file_of(kind, start)] = {name: values[name] for name in sorted(here)}
        for letter, of in below.items():
            if of:
                file(start + letter, of)

    file("", sorted(values, key=lambda name: (order(name), name)))
    return files


def inside(values, order):
    """The files `g/ABC.json` of the names with the three letters `ABC` in them, not at their start, where [`split`] has
    them: at most [`MOST`], the first by `order(name)`. Names a package keeps to itself are left out."""
    files = collections.defaultdict(dict)
    for name in sorted(values, key=lambda name: (order(name), name)):
        letters = plain(name)
        if INTERNAL.search(letters):
            continue
        for group in {letters[at : at + 3] for at in range(1, len(letters) - 2)}:
            of = files[f"g/{group}.json"]
            if group.isalnum() and len(of) < MOST:
                of[name] = values[name]
    return {file: of for file, of in files.items() if of}
