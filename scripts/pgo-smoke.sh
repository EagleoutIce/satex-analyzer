#!/usr/bin/env bash
# A profile changes speed, never findings: the two binaries print the same bytes for the documents of benches/pgo.txt.
#   scripts/pgo-smoke.sh PLAIN PROFILED [DOC...]
set -euo pipefail
cd "$(dirname "$0")/.."
plain=$(realpath "$1"); profiled=$(realpath "$2"); shift 2
if [ $# -gt 0 ]; then docs=("$@"); else mapfile -t docs < <(sed 's/#.*//; s/ .*//' benches/pgo.txt | grep .); fi
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
export SATEX_NO_SETUP=1 SOURCE_DATE_EPOCH=0 FORCE_SOURCE_DATE=1
# one path for both, caches and documents alike: a finding may name a file
run() { # BINARY NAME
    local n=0 doc status
    rm -rf "$work/at"; mkdir -p "$work/at" "$work/$2"
    for doc in "${docs[@]}"; do
        n=$((n + 1)); cp -a "$(dirname "$doc")" "$work/at/$n"
        status=0
        (cd "$work/at/$n" && SATEX_CACHE="$work/at/cache" XDG_CONFIG_HOME="$work/at/config" timeout 900 "$1" lint \
            -f "$(basename "$doc")" --set cache.document=false --fail-on never) >"$work/$2/$n" 2>/dev/null || status=$?
        [ "$status" = 0 ] || { echo "$2 binary: exit $status on $doc" >&2; return 1; }
    done
}
run "$plain" plain
run "$profiled" profiled
diff -r "$work/plain" "$work/profiled" || { echo "the profiled binary finds other things than the plain one" >&2; exit 1; }
echo "${#docs[@]} documents, byte-equal"
