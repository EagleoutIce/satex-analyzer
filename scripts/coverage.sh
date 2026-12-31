#!/usr/bin/env bash
# Records which tests of the fast tier run which functions: scripts/coverage.sh MAP. Builds with coverage counters into
# target/coverage and runs each test alone, JOBS at once (default: WIDE of the slot, else 4). scripts/likely.py reads it.
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/texlive.sh
texlive_use
dir=target/coverage out=$(realpath -m "$1")
export RUST_MIN_STACK=${RUST_MIN_STACK:-$(sed -n 's/^RUST_MIN_STACK *= *"\([0-9]*\)"/\1/p' .cargo/config.toml)} TEXMFHOME=/nonexistent
export TMPDIR=${SATEX_TEST_TMP:-${XDG_CACHE_HOME:-$HOME/.cache}/satex-test-tmp} JOBS=${JOBS:-${WIDE:-4}}
unset TERM
mkdir -p "$TMPDIR"
bin=$(CARGO_INCREMENTAL=0 RUSTC_WRAPPER="" RUSTFLAGS="-C instrument-coverage" cargo test --profile edit --target-dir "$dir" --test it --no-run --message-format=json-render-diagnostics |
    sed -n '/"overflow_checks":[a-z]*,"test":true/s/.*"executable":"\([^"]*\/it-[^"]*\)".*/\1/p' | tail -1)
[ -n "$bin" ] || { echo "no test binary built" >&2; exit 1; }
"$bin" --list 2>/dev/null | sed -n 's/: test$//p' | sort | comm -23 - <(cat tests/slow.txt tests/known-red.txt | grep -v '^#' | sort -u) >"$dir/tests"
python3 scripts/likely.py record "$bin $dir/edit/satex" "$dir/tests" "$out.new"
mv "$out.new" "$out"
