#!/usr/bin/env bash
# A release binary optimized with a profile of its own runs (PGO): the compiler lays out and inlines the
# step loop by what the bench corpus executes. About a seventh fewer instructions per lint.
#   scripts/pgo.sh [DOC...]      documents to train on, default: the lines of benches/docs.txt
# Three steps: an instrumented release build, one lint per document with cold caches and one with warm
# ones, the release build with the merged profile. The binary is target/pgo/use/<host>/release/satex.
# Needs llvm-profdata of the LLVM rustc was built with (`rustup component add llvm-tools`, or the system's).
# Env: JOBS (cargo's jobs), PGO_DIR (target/pgo), TRAIN_SECONDS (1500, per lint).
set -euo pipefail
cd "$(dirname "$0")/.."
dir=$(realpath -m "${PGO_DIR:-target/pgo}"); host=$(rustc -vV | sed -n 's/^host: //p')
profdata=$(command -v llvm-profdata || find "$(rustc --print sysroot)" -name llvm-profdata | head -1)
[ -n "$profdata" ] || { echo "no llvm-profdata: rustup component add llvm-tools" >&2; exit 1; }
if [ $# -gt 0 ]; then docs=("$@"); else mapfile -t docs < <(sed 's/#.*//; s/ .*//' benches/docs.txt | grep .); fi
build() { RUSTFLAGS="$1" CARGO_TARGET_DIR="$dir/$2" cargo build --locked --release --target "$host" --bin satex ${JOBS:+-j "$JOBS"}; }
rm -rf "$dir/raw" "$dir/cache" "$dir/docs"; mkdir -p "$dir/raw" "$dir/docs"
build "-Cprofile-generate=$dir/raw" gen
export SATEX_CACHE="$dir/cache" SATEX_NO_SETUP=1
for pass in cold warm; do
    n=0
    for doc in "${docs[@]}"; do
        [ -f "$doc" ] || continue
        # A copy of the document's folder: a lint writes its build files beside it.
        n=$((n + 1)); copy=$dir/docs/$n; rm -rf "$copy"; cp -a "$(dirname "$doc")" "$copy"
        (cd "$copy" && timeout "${TRAIN_SECONDS:-1500}" "$dir/gen/$host/release/satex" lint -f "$(basename "$doc")" --set cache.document=false >/dev/null 2>&1) || true
        echo "trained ($pass): $doc"
    done
done
"$profdata" merge -o "$dir/satex.profdata" "$dir/raw"
build "-Cprofile-use=$dir/satex.profdata" use
echo "$dir/use/$host/release/satex"
