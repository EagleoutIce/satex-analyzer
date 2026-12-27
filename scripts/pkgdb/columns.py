"""The feature models of a package, small: each text, each list and each row once, the rows by column.

`{texts, lists, columns, files}`. A cell of a column of `texts` or `lists` is one more than the place of its value
there, 0 where a row lacks the field. Places in `lists` and in a model are differences to the one before."""

import itertools

OWN = "overrides"  # options that override each other all have one list, once each counts itself


class Once:
    """Values by the order they came in."""

    def __init__(self, values=()):
        self.places = {value: i for i, value in enumerate(values)}

    def at(self, value):
        return self.places.setdefault(value, len(self.places))


def differences(numbers):
    return [b - a for a, b in itertools.pairwise([0, *numbers])]


def texts_of(row):
    return {text for value in row.values() for text in (value if isinstance(value, list) else [value])}


def packed(files):
    """The value of `{file: {"models": {place: rows}, …}}`, whose other fields stay as they are."""
    every = [row for of in files.values() for rows in of["models"].values() for row in rows]
    texts = Once(sorted({text for row in every for text in texts_of(row) if isinstance(text, str)}))
    lists, rows = Once(), Once()

    def cell(row, field):
        value = row[field]
        if isinstance(value, str):
            return "texts", texts.at(value) + 1
        if isinstance(value, list):
            value = sorted({*value, row["feature"]}) if field == OWN else value
            return "lists", lists.at(tuple(map(texts.at, value))) + 1
        return "plain", value

    place = lambda row: rows.at(tuple((field, *cell(row, field)) for field in sorted(row)))
    small = {
        file: of | {"models": {at: differences(map(place, model)) for at, model in of["models"].items()}}
        for file, of in files.items()
    }
    columns = {"texts": {}, "lists": {}, "plain": {}}
    for i, row in enumerate(rows.places):
        for field, kind, value in row:
            empty = [None if kind == "plain" else 0] * len(rows.places)
            columns[kind].setdefault(field, empty)[i] = value
    return {
        "texts": list(texts.places),
        "lists": [differences(numbers) for numbers in lists.places],
        "columns": columns,
        "files": small,
    }
