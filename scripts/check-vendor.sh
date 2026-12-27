#!/usr/bin/env bash
# crates/tex/vendor is what it says: the upstream release, plus the SATEX.patch beside it, nothing else.
#   scripts/check-vendor.sh            checks (downloads the two releases, by their SHA-256)
#   scripts/check-vendor.sh --write    writes each SATEX.patch from the vendored files, after a change to them
# LPeg is built against the Lua headers, so its pristine tree has those too.
set -euo pipefail
cd "$(dirname "$0")/.."
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
fetch() { # URL SHA256
    curl -fsSL --retry 3 -o "$work/${1##*/}" "$1"
    echo "$2  $work/${1##*/}" | sha256sum -c --quiet
    tar -xzf "$work/${1##*/}" -C "$work"
}
fetch https://www.lua.org/ftp/lua-5.3.6.tar.gz fc5fd69bb8736323f026672b1b7235da613d7177e72558893a0bdcd320466d60
fetch https://www.inf.puc-rio.br/~roberto/lpeg/lpeg-1.1.0.tar.gz 4b155d67d2246c1ffa7ad7bc466c1ea899bbc40fef0257cc9c03cecbaed4352a
mkdir "$work/lua" "$work/lpeg"
cp "$work"/lua-5.3.6/src/* "$work/lua"
cp "$work"/lpeg-1.1.0/* "$work"/lua-5.3.6/src/{lauxlib,lua,luaconf,lualib}.h "$work/lpeg"
failed=0
for lib in lua lpeg; do
    vendor=crates/tex/vendor/$lib
    files=$(cd "$vendor" && find . -type f ! -name SATEX.patch ! -name LICENSE ! -name README.md | sed 's|^\./||' | LC_ALL=C sort)
    if [ "${1:-}" = --write ]; then
        for f in $files; do
            diff -u --label "a/$f" --label "b/$f" "$work/$lib/$f" "$vendor/$f" || [ $? = 1 ]
        done >"$vendor/SATEX.patch"
    else
        patch -s -p1 -d "$work/$lib" <"$vendor/SATEX.patch"
        for f in $files; do
            cmp -s "$work/$lib/$f" "$vendor/$f" || { echo "$vendor/$f: not upstream plus SATEX.patch" >&2; failed=1; }
        done
    fi
done
[ $failed = 0 ] && echo "vendor: upstream plus SATEX.patch"
exit $failed
