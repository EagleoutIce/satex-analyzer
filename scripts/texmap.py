"""The map of TeX Live's most used packages: each one above what it loads, laid out when the data is built.

`place(used, loads)` -> {"nodes": [name], "used": [n], "edges": [[loader, loaded]], "at": [[columns, rows, [[x, y] | None]]]}:
one arrangement per number of columns, `x` in columns and `y` in rows from the top, `None` for a package left out of a
narrow one. A package without an edge to another is not on the map. Edges that follow from others (a loads b loads c, a loads c) are in "more"."""
COLUMNS, MOST, NARROW = (11, 7, 4), 40, 22


def layers(n, edges):
    """How far each node stands above the ones that load nothing; a circle of loads is cut where it closes."""
    out, height, open_ = [[] for _ in range(n)], [None] * n, set()
    for a, b in edges:
        out[a].append(b)

    def walk(a):
        if height[a] is None:
            open_.add(a)
            height[a] = max((walk(b) + 1 for b in out[a] if b not in open_), default=0)
            open_.discard(a)
        return height[a]

    for a in range(n):  # the most used first: a circle hangs below them
        walk(a)
    return height


def reduced(n, edges, height):
    """The edges no chain of others says already."""
    down = [{b for a, b in edges if a == k and height[b] < height[k]} for k in range(n)]
    under = [set() for _ in range(n)]
    for k in sorted(range(n), key=lambda k: height[k]):
        under[k] = down[k].union(*(under[b] for b in down[k]))
    return [[a, b] for a, b in edges if not any(b in under[c] for c in down[a] if c != b)]


def arrange(nodes, edges, height, columns):
    """(rows, {node: (x, y)}): the layers from top to bottom, wide ones over several rows, neighbours close to each other."""
    near = {k: [b if a == k else a for a, b in edges if k in (a, b)] for k in nodes}
    rows = []
    for h in sorted({height[k] for k in nodes}, reverse=True):
        # what nothing on the map loads stands at the bottom
        layer = sorted((k for k in nodes if height[k] == h), key=lambda k: (not near[k], k))
        count = -(-len(layer) // columns)
        rows += [layer[i * len(layer) // count:(i + 1) * len(layer) // count] for i in range(count)]
    # rows of one or two join the next one where they fit and nothing in them loads the other
    joined = []
    for row in rows:
        if joined and len(joined[-1]) + len(row) <= columns and not any(b in row for a in joined[-1] for b in near[a]):
            joined[-1] += row
        else:
            joined.append(list(row))
    x = {}
    spread = lambda row: x.update({k: columns * (i + 0.5) / len(row) for i, k in enumerate(row)})
    for row in joined:
        spread(row)
    y = {k: i for i, row in enumerate(joined) for k in row}
    length = lambda: sum(abs(x[a] - x[b]) + .2 * abs(y[a] - y[b]) for a, b in edges if a in x and b in x)
    best, kept = length(), dict(x)
    for turn in range(60):
        for row in joined if turn % 2 else reversed(joined):
            mean = {k: sum(x[m] for m in near[k] if m in x) / len(near[k]) if near[k] else x[k] for k in row}
            row.sort(key=lambda k: (mean[k], k))
            spread(row)
        if length() < best - 1e-9:
            best, kept = length(), dict(x)
    # then neighbours in a row change places as long as that shortens the edges
    x.update(kept)
    better = True
    while better:
        better = False
        for row in joined:
            for i, a in enumerate(row):
                for b in row[i + 1:]:
                    was = length()
                    x[a], x[b] = x[b], x[a]
                    if length() < was - 1e-9:
                        better = True
                    else:
                        x[a], x[b] = x[b], x[a]
    return len(joined), {k: (round(x[k], 3), y[k]) for k in x}


def linked(names, loads):
    """The names that load another one of them or are loaded by one."""
    held = set(names)
    pairs = [(a, b) for a in names for b in loads.get(a, ()) if b in held and b != a]
    return [n for n in names if any(n in p for p in pairs)]


def place(used, loads, most=MOST, narrow=NARROW):
    """`used`: {package: how many use it}; `loads`: {package: the packages it loads}."""
    names = sorted(used, key=lambda n: (-used[n], n))[:most]
    names = linked(names, loads)
    at = {n: i for i, n in enumerate(names)}
    edges = sorted({(at[a], at[b]) for a in names for b in loads.get(a, ()) if b in at and b != a})
    height = layers(len(names), edges)
    shown = reduced(len(names), edges, height)
    said = {tuple(e) for e in shown}
    result = {"nodes": names, "used": [used[n] for n in names], "edges": shown, "more": [list(e) for e in edges if e not in said], "at": []}
    for columns in COLUMNS:
        some = set(names if columns > 4 else linked(names[:narrow], loads))
        kept = [k for k, n in enumerate(names) if n in some]
        rows, spots = arrange(kept, [e for e in shown if e[0] in kept and e[1] in kept], height, columns)
        result["at"].append([columns, rows, [list(spots[k]) if k in spots else None for k in range(len(names))]])
    return result
