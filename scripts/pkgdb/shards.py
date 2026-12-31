"""The data of the site's database as files a browser caches well: `HASH.bin`, a gzip file named by what is in it.

The manifest `HASH.json` names them: `one`, `{name: hash}` of the files that stand alone, and `many`, `{kind: [hash, …]}`
of the shards that hold `KIND/NAME.json` of all the packages whose name has that number. A new analysis of a package so
changes one shard, and an open page never meets a file of another build. `size` holds the bytes of the files a page
shows the progress of: the whole lists and those too large for a shard."""

import collections
import functools
import gzip
import hashlib
import json

from .schema import shard_of

# shards of a kind: with all packages one is a few dozen KB
COUNTS = {"files": 32, "g": 512, "h": 128, "m": 256, "p": 512, "t": 512}
ALONE = 20_000  # bytes: a larger file is no part of a shard


def small(data):
    return gzip.compress(data, 9, mtime=0)


def hash_of(data):
    # of what is packed: another zlib packs the same data into other bytes
    return hashlib.sha256(data).hexdigest()[:12]


def together(parts):
    """The JSON object of `{name: JSON}`."""
    return b"{" + b",".join(json.dumps(name).encode() + b":" + parts[name].strip() for name in sorted(parts)) + b"}"


def written(files, folder):
    """Writes `{name: JSON}` below `folder`. The name of the manifest there."""
    folder.mkdir(parents=True)

    size = {}

    def put(data, of=None):
        name, packed = hash_of(data), small(data)
        (folder / f"{name}.bin").write_bytes(packed)
        if of and ("/" not in of or len(packed) > ALONE):
            size[of] = len(packed)
        return name

    one, many = {}, {kind: collections.defaultdict(dict) for kind in COUNTS}
    for name, data in sorted(files.items()):
        kind, _, of = name.partition("/")
        if kind in COUNTS and len(small(data)) <= ALONE:
            many[kind][shard_of(of, COUNTS[kind])][of] = data
        else:
            one[name] = put(data, name)
    hashes = {
        kind: [put(together(of[i])) if i in of else None for i in range(COUNTS[kind])] for kind, of in many.items()
    }
    manifest = json.dumps({"one": one, "many": hashes, "size": size}, separators=(",", ":")).encode()
    name = f"{hash_of(manifest)}.json"
    (folder / name).write_bytes(manifest)
    return name


def reader(manifest):
    """`read(name)`, the value of a file as [`written`] below the manifest at the path `manifest`, None for a name it has
    not: what `store` of texlive.ts is to a page."""
    found = json.loads(manifest.read_bytes())

    @functools.cache
    def value(name):
        return json.loads(gzip.decompress((manifest.parent / f"{name}.bin").read_bytes()))

    def read(name):
        if name in found["one"]:
            return value(found["one"][name])
        kind, _, of = name.partition("/")
        hashes = found["many"].get(kind)
        shard = hashes and hashes[shard_of(of, len(hashes))]
        return value(shard).get(of) if shard else None

    return read


def named_in(manifest):
    """The files below its folder that belong to the manifest at the path `manifest`."""
    found = json.loads(manifest.read_bytes())
    hashes = [*found["one"].values(), *(name for shards in found["many"].values() for name in shards if name)]
    return {manifest.name, *(f"{name}.bin" for name in hashes)}
