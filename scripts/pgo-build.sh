#!/bin/bash
# pgo-build.sh TRAIN.tex...: profile-guided release build into target/pgo/release/satex.
# 1. instrumented release build, 2. train on the given documents (cold cache primed first,
# its profile discarded), 3. merge, 4. rebuild with -Cprofile-use.
# Needs llvm-profdata from the same LLVM major as rustc (rustc -vV | grep LLVM) on PATH, or
# LLVM_PROFDATA=... Output is identical to the plain release build, only faster.
set -euo pipefail
[ $# -ge 1 ] || { echo "usage: $0 TRAIN.tex..." >&2; exit 2; }
ROOT=$(cd "$(dirname "$0")/.." && pwd)
PGO=${PGO_DIR:-$ROOT/target/pgo}
PROFDATA=${LLVM_PROFDATA:-llvm-profdata}
rm -rf "$PGO/raw" "$PGO/junk" "$PGO/cache"; mkdir -p "$PGO/raw" "$PGO/cache"
cd "$ROOT"
CARGO_TARGET_DIR=$PGO/gen RUSTFLAGS="-Cprofile-generate=$PGO/raw" cargo build --release --bin satex
GEN=$PGO/gen/release/satex
export SATEX_CACHE=$PGO/cache SATEX_NO_SETUP=1
ARGS=(--no-config --set cache.document=false --set limits.build_runs=1 lint --fail-on never -f)
for doc in "$@"; do
  # first run fills the package cache; train on the warm run only
  LLVM_PROFILE_FILE=$PGO/junk/%p-%m.profraw "$GEN" "${ARGS[@]}" "$doc" >/dev/null 2>&1 || true
  LLVM_PROFILE_FILE=$PGO/raw/%p-%m.profraw "$GEN" "${ARGS[@]}" "$doc" >/dev/null 2>&1 || true
done
"$PROFDATA" merge -o "$PGO/pgo.profdata" "$PGO/raw"
CARGO_TARGET_DIR=$PGO RUSTFLAGS="-Cprofile-use=$PGO/pgo.profdata" cargo build --release --bin satex
echo "built $PGO/release/satex"
