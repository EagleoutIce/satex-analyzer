#!/usr/bin/env bash
# Edit-compile-test loop: builds under the build lock, runs the tests without it.
#   scripts/t.sh [libtest args: filter, --skip x, --exact, ...]
# Without arguments it runs a tier (TIER): fast (the default) every test but those of
# tests/slow.txt and tests/known-red.txt, as scripts/test-tier.sh fast; all every test but
# the known reds (some run for hours: scripts/test-tier.sh reds bounds each); full every test.
# PROFILE=edit: an edit rebuilds in a sixth of the CPU time, tests run half as long again.
# Whole tiers (scripts/test-tier.sh) use fast. SATEX_REQUIRE_TEX=0 lets tests skip without TeX.
# Env: PROFILE (edit), THREADS (12), JOBS (12), BUILD_LOCK ($CARGO_TARGET_DIR/.build.lock),
#      CARGO_TARGET_DIR, CAP=0 to skip the systemd-run memory/CPU cap,
#      BUILD_ONLY=1 to only build and print the test binaries (BUILD_ONLY=it: the integration one only),
#      TIMES=1 to print every test's seconds (libtest --report-time),
#      TEXLIVE=<year|dir> to run against that TeX Live (tests/texlive.yaml; its skips apply).
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/one-path.sh
one_path "$@"
source scripts/texlive.sh
texlive_use
# A missing TeX fails the tests that need it rather than skipping them green.
export SATEX_REQUIRE_TEX=${SATEX_REQUIRE_TEX:-1}
# As on CI: no terminal named, and no packages from the user's own TeX folder.
unset TERM
export TEXMFHOME=/nonexistent
# The binary runs without cargo, so it takes cargo's [env] itself: test threads
# with less stack give up deep nesting (xint) that the CLI follows.
export RUST_MIN_STACK=${RUST_MIN_STACK:-$(sed -n 's/^RUST_MIN_STACK *= *"\([0-9]*\)"/\1/p' .cargo/config.toml)}
export CARGO_BUILD_JOBS=${JOBS:-12} RUST_TEST_THREADS=${THREADS:-${RUST_TEST_THREADS:-12}}
# Temporary files go to the disk: /tmp is memory on many systems, and killed runs leave theirs.
# Outside the repository, whose git tree and settings a test's project would be in. Those older
# than two hours go first.
export TMPDIR=${SATEX_TEST_TMP:-${XDG_CACHE_HOME:-$HOME/.cache}/satex-test-tmp}
mkdir -p "$TMPDIR"
find "$TMPDIR" -mindepth 1 -maxdepth 1 -mmin +120 -exec rm -rf {} +
cap=()
# In a lock2.sh slot (cap.sh sets SATEX_SLOT) the slot's cap applies.
[ "${CAP:-1}" = 0 ] || [ -n "${SATEX_SLOT:-}" ] || cap=(systemd-run --user --scope -q -p MemoryMax=20G -p MemorySwapMax=0 -p CPUQuota=1200% nice -n 10)
# one lock per build folder: builds into different target dirs never wait on each other
lock=${BUILD_LOCK:-${CARGO_TARGET_DIR:-target}/.build.lock}
mkdir -p "$(dirname "$lock")"
seed_target "${PROFILE:-edit}"
# Only the build holds the lock: it is gone when this pipeline ends.
# BUILD_ONLY=1 builds the unit tests too and prints every binary's path.
lib=(); [ "${BUILD_ONLY:-}" != 1 ] || lib=(--workspace --lib --bins --test library --test apart --test pages)
bins=$(flock "$lock" "${cap[@]}" cargo test --profile "${PROFILE:-edit}" --test it "${lib[@]}" --no-run --message-format=json-render-diagnostics |
    sed -n '/"overflow_checks":[a-z]*,"test":true/s/.*"executable":"\([^"]*\)".*/\1/p')
bin=$(grep '/it-' <<<"$bins" | tail -1)
[ -n "$bin" ] || { echo "no test binary built" >&2; exit 1; }
[ -z "${SATEX_AT:-}" ] || touch "${CARGO_TARGET_DIR:-target}/${PROFILE:-edit}/.one-path"
[ -z "${BUILD_ONLY:-}" ] || { echo "$bins"; exit; }
if [ $# = 0 ]; then
    case ${TIER:-fast} in
        fast) out=(tests/slow.txt tests/known-red.txt) ;;
        all) out=(tests/known-red.txt) ;;
        full) out=() ;;
        *) echo "TIER is fast, all or full" >&2; exit 2 ;;
    esac
    set -- --exact
    while read -r t; do set -- "$@" --skip "$t"; done < <(cat "${out[@]}" /dev/null | grep -v '^\s*\(#\|$\)')
    echo "${TIER:-fast} tier: $(($# / 2)) tests of ${out[*]:-no list} left out" >&2
fi
# The bootstrap variable would rebuild everything, so only the binary sees it.
[ -z "${TIMES:-}" ] || set -- -Z unstable-options --report-time "$@"
while IFS=$'\t' read -r t why; do echo "not on TeX Live $(texlive_year): $t ($why)" >&2; set -- "$@" --skip "$t"; done < <(texlive_skips "$(texlive_year)")
case " $* " in *" --list "*) ;; *)
    [ -n "$(env ${TIMES:+RUSTC_BOOTSTRAP=1} "$bin" --list "$@" 2>/dev/null | sed -n '/: test$/p' | head -1)" ] ||
        { echo "t.sh: no test matches: $*" >&2; exit 1; } ;;
esac
exec "${cap[@]}" env ${TIMES:+RUSTC_BOOTSTRAP=1} "$bin" "$@"
