#!/usr/bin/env bash
# Runs one shard of the integration suite (`tests/it`, one binary).
#   scripts/ci-test.sh K/N      shard K of N (1-based)
#   scripts/ci-test.sh compliance [K/N]   part K of N of the engines' cases (default: all)
#   scripts/ci-test.sh lib      the unit tests; SATEX_PAGES=0 leaves out that the generated pages are up to date
#   scripts/ci-test.sh reds     the known-red tests, at most ${REDS_SECONDS:-1200} s
#   scripts/ci-test.sh quick <filters>   the given modules, without the doc feature
# Shards and `quick` leave out tests/slow.txt, which the nightly and release tier run with SATEX_ALL_TESTS=1.
# Tests are dealt longest first onto the least loaded shard by the seconds in tests/times.txt, over which
# those of the last run on main (target/ci/times.txt, handed over by CI) stand, so the shards end together.
# A shard writes its own to ${CI_LOG_DIR:-target}/times-shard-K.txt. `compliance` asks the installed
# engines every case of compliance_matrix.
# A shard fails on any failing test; the ones tests/known-red.txt lists run
# only in `reds` (non-blocking, time-boxed: an open one may hang), where one
# that passes is named so the list shrinks.  A red that ends the test binary (stack overflow,
# abort) is a crash: `reds` then exits 2, which the workflow does not forgive, and no
# `crash::` test may be listed at all.
# tests/known-red-tl<year>.txt lists reds of one TeX Live only; they count as known there.
# Logs go to ${CI_LOG_DIR:-target}.
set -euo pipefail
cd "$(dirname "$0")/.."
# TEXLIVE=<year|dir> picks the TeX Live; tests/texlive.yaml names the tests that do not apply to it.
source scripts/texlive.sh
texlive_use
tl=$(texlive_year)
skipped=$(texlive_skips "$tl")
while IFS=$'\t' read -r t why; do [[ -z "$t" ]] || echo "not on TeX Live $tl (tests/texlive.yaml): $t: $why" >&2; done <<<"$skipped"
skipped=$(cut -f1 <<<"$skipped" | sed '/^$/d')
slow=$([[ -n "${SATEX_ALL_TESTS-}" ]] || grep -v '^#' tests/slow.txt || true)

profile="${CARGO_PROFILE:-ci}"
# The integration test binary and the folder of unit test binaries, one a crate: prebuilt ones when
# CI's build job handed them over ($IT_BIN, $LIB_BINS), else built here.
# A prebuilt binary runs without cargo, so without .cargo/config.toml's [env]: take its test-thread stack from
# there (a kernel build nests deeper than the 2 MiB default holds).
export RUST_MIN_STACK="${RUST_MIN_STACK:-$(sed -n 's/^RUST_MIN_STACK = "\(.*\)"/\1/p' .cargo/config.toml)}"
# `--workspace` as `lib` below: another set of packages is another set of features, and all is built again.
if [[ -n "${IT_BIN-}" ]]; then IT=("$IT_BIN"); else IT=(cargo test --locked --workspace --profile "$profile" --no-fail-fast --test it --); fi
it() { "${IT[@]}" "$@"; }
lib() {
    local pages='--test pages'
    [[ "${SATEX_PAGES-}" != 0 ]] || pages=
    if [[ -z "${LIB_BINS-}" ]]; then
        cargo test --locked --workspace --profile "$profile" --no-fail-fast --lib --bins --test library --test apart $pages -- "$@"
        return
    fi
    local bin failed=0
    for bin in "$LIB_BINS"/*; do echo "== ${bin##*/}"; "$bin" "$@" || failed=1; done
    return "$failed"
}

awk '
    FNR == 1 { kind = "" }
    /^# == / { kind = $3; if (kind !~ /^(soundness|ux|precision|speed|flaky)$/) { print FILENAME ": no kind of red: " kind; bad = 1 } next }
    /^[^#]/ { if (kind == "") { print FILENAME ": no kind given for " $0; bad = 1 } else n[kind]++ }
    END { for (k in n) printf "known reds, %s: %d\n", k, n[k]; exit bad }
' tests/known-red*.txt >&2

# `seconds name` of each test that ended, from the arrival of libtest's lines: it starts the tests in name
# order, RUST_TEST_THREADS at once, so the k-th starts when the (k - threads)-th to end does.
took() {
    local start ends
    start=$(awk '$2 == "running" { print $1; exit }' "$1")
    ends=$(sed -nE 's/^(\S+) test (\S+)( - should panic)? \.\.\. (ok|FAILED)$/\1 \2/p' "$1")
    awk -v threads="$RUST_TEST_THREADS" -v start="$start" '
        NR == FNR { end[FNR] = $1; next }
        { printf "%.3f %s\n", $1 - (FNR > threads ? end[FNR - threads] : start), $2 }
    ' <(echo "$ends") <(LC_ALL=C sort -k2,2 <<<"$ends")
}

# What was to run did, by name (scripts/ci-ran.py).
byname() { "$(command -v python3 || command -v python)" scripts/ci-ran.py "$1" "$2"; }

stamped() {
    local line LC_ALL=C
    while IFS= read -r line; do
        printf '%s\n' "$line"
        [[ $line != running\ * && $line != test\ * ]] || printf '%s %s\n' "$EPOCHREALTIME" "$line" >>"$1"
    done
}

gated() {
    local logs=${CI_LOG_DIR:-target} name=$1; shift
    local log=$logs/ci-test-$name.log
    mkdir -p "$logs"
    # macOS runs this with a bash that has no $EPOCHREALTIME, and only a shard's times are kept
    local shown=(cat)
    if [[ $name == shard-* ]]; then : >"$log.times"; shown=(stamped "$log.times"); fi
    set +e
    (set -x; "$@") 2>&1 | "${shown[@]}" | tee "$log"
    set -e
    local failed known new
    failed=$(sed -n 's/^test \(.*\) \.\.\. FAILED$/\1/p' "$log" | LC_ALL=C sort -u)
    known=$(cat tests/known-red.txt ${tl:+$(ls tests/known-red-tl"$tl".txt 2>/dev/null)} | grep -v '^#' | LC_ALL=C sort -u)
    new=$(LC_ALL=C comm -23 <(printf '%s\n' "$failed" | sed '/^$/d') <(printf '%s\n' "$known"))
    LC_ALL=C comm -12 <(sed -n 's/^test \(.*\) \.\.\. ok$/\1/p' "$log" | LC_ALL=C sort -u) <(printf '%s\n' "$known") |
        sed 's/^/known red passes now, drop it from tests\/known-red.txt: /'
    [[ -z "$failed" ]] || echo "known red: $(LC_ALL=C comm -12 <(printf '%s\n' "$failed") <(printf '%s\n' "$known") | tr '\n' ' ')"
    # A crash is never a known red: the crash tests are not listed, and a binary that died
    # (stack overflow, abort, out of memory) fails the job whatever it was running.
    if grep -q '^crash::' <<<"$known"; then echo "$0: tests/known-red.txt lists a crash:: test: fix the crash" >&2; return 1; fi
    if grep -qE 'has overflowed its stack|\(signal: (4|6|7|8|11),|memory allocation of [0-9]+ bytes failed' "$log"; then
        echo "$0: CRASH: the test binary died (see $log): the test it ran last is a crash, not a red" >&2
        return 2
    fi
    local begun done
    begun=$(grep -cE '^running [0-9]+ tests?$' "$log" || true) done=$(grep -c '^test result: ' "$log" || true)
    [[ $begun -gt 0 && $begun == "$done" ]] || { echo "$0: the test binary did not finish" >&2; return 1; }
    # one test binary only: the start of a second would be taken for the end of the test before it
    [[ $name != shard-* || $begun -gt 1 ]] || took "$log.times" >"$logs/times-$name.txt"
    [[ -z "$new" ]] || { echo "failing, not known red:"; printf '  %s\n' $new; return 1; }
}

if [[ "${1-}" == quick ]]; then
    shift
    # An open known red may hang, so it runs only in `reds`. By exact name, as `--skip` would take a
    # name for every test it is a part of.
    # (macOS's bash has no `mapfile`)
    tests=(); while read -r t; do tests+=("$t"); done < <(LC_ALL=C comm -23 \
        <(it "$@" --list 2>/dev/null | sed -n 's/: test$//p' | LC_ALL=C sort) \
        <(printf '%s\n' "$(grep -v '^#' tests/known-red.txt)" "$skipped" "$slow" | LC_ALL=C sort -u))
    (( ${#tests[@]} )) || { echo "$0: no test matches $*" >&2; exit 1; }
    # in pieces: Windows ends a command line at 32767 characters
    pieces() {
        local i rc=0
        for ((i = 0; i < ${#tests[@]}; i += 200)); do it --exact "${tests[@]:i:200}" || rc=1; done
        return "$rc"
    }
    gated quick pieces
    printf '%s\n' "${tests[@]}" >"${CI_LOG_DIR:-target}/wanted-quick.txt"
    byname "${CI_LOG_DIR:-target}/wanted-quick.txt" "${CI_LOG_DIR:-target}/ci-test-quick.log"
    exit
fi
if [[ "${1-}" == compliance ]]; then
    set -x
    of=${2:-1/1}
    mapfile -t parts < <(it compliance_matrix::the_stored_answers_are_the_engines --list |
        sed -n 's/: test$//p' | awk -v k="${of%/*}" -v n="${of#*/}" '(NR - 1) % n == k - 1')
    (( ${#parts[@]} )) || { echo "$0: no part $of of the compliance cases" >&2; exit 2; }
    # a failure is printed as it happens: a job cancelled at its time limit keeps it
    it --exact "${parts[@]}" --nocapture
    exit
fi
if [[ "${1-}" == reds ]]; then
    mapfile -t reds < <(cat tests/known-red.txt $(ls tests/known-red-tl"$tl".txt 2>/dev/null) | grep -v '^#' | sed '/^$/d' | LC_ALL=C sort -u)
    gated reds timeout "${REDS_SECONDS:-1200}" "${IT[@]}" --exact "${reds[@]}"
    exit
fi
if [[ "${1-}" == lib ]]; then
    log=${CI_LOG_DIR:-target}/ci-test-lib.log
    mkdir -p "${log%/*}"
    lib 2>&1 | tee "$log"
    lib --list | sed -n 's/: test$//p' >"$log.wanted"
    byname "$log.wanted" "$log"
    exit
fi
[[ "${1-}" =~ ^([1-9][0-9]*)/([1-9][0-9]*)$ ]] || { echo "usage: $0 <K/N|compliance>" >&2; exit 2; }
k=${BASH_REMATCH[1]} n=${BASH_REMATCH[2]}
(( k <= n )) || { echo "$0: shard $k of $n" >&2; exit 2; }
# This TeX Live's own reds run in `reds` too, never in a shard: an open one may take an hour.
tlreds=$(grep -v '^#' tests/known-red-tl"$tl".txt 2>/dev/null || true)
export RUST_TEST_THREADS=${RUST_TEST_THREADS:-$(nproc)}
times=(tests/times.txt)
[[ ! -f target/ci/times.txt ]] || times+=(target/ci/times.txt)
# Longest first onto the least loaded shard, by those seconds (an unmeasured test counts
# 60 s if tests/slow.txt names it, else one); every shard computes the same deal.
# A test in no list is run.
mapfile -t tests < <(
    it --list 2>/dev/null | sed -n 's/: test$//p' | LC_ALL=C sort |
        awk '
            FILENAME ~ /times\.txt$/ { t[$2] = $1; next }
            FILENAME == "tests/slow.txt" { slow[$0] = 1; next }
            FILENAME == "tests/known-red.txt" || FILENAME == "/dev/fd/3" { red[$0] = 1; next }
            $0 in red { next }
            { print ($0 in t ? t[$0] : ($0 in slow ? 60 : 1)), $0 }
        ' "${times[@]}" tests/slow.txt tests/known-red.txt /dev/fd/3 - 3<<<"$skipped"$'\n'"$tlreds"$'\n'"$slow" |
        LC_ALL=C sort -k1,1gr -k2,2 |
        awk -v k="$k" -v n="$n" '
            { b = 1; for (i = 2; i <= n; i++) if (s[i] < s[b]) b = i; s[b] += $1; if (b == k) print $2 }
        '
)
(( ${#tests[@]} > 0 )) || { echo "$0: shard $k/$n is empty" >&2; exit 1; }
# What the shards together have to run: all the binary has, less the known reds (`reds`), tests/slow.txt and what this
# TeX Live leaves out.
mkdir -p "${CI_LOG_DIR:-target}"
LC_ALL=C comm -23 <(it --list 2>/dev/null | sed -n 's/: test$//p' | LC_ALL=C sort) \
    <(cat tests/known-red.txt <(printf '%s\n' "$tlreds" "$skipped" "$slow") | grep -v '^#' | LC_ALL=C sort -u) \
    >"${CI_LOG_DIR:-target}/wanted.txt"

# The full tier's tests keep so much in one process that it outgrows the runner, so it takes several, each with its
# part of the long and of the short ones.
processes=${SHARD_PROCESSES:-$([[ -n "${SATEX_ALL_TESTS-}" ]] && echo 6 || echo 1)}
parted() {
    { set +x; } 2>/dev/null
    local i j rc=0 part
    for ((i = 0; i < processes; i++)); do
        part=(); for ((j = i; j < ${#tests[@]}; j += processes)); do part+=("${tests[j]}"); done
        (( ${#part[@]} == 0 )) || it --exact "${part[@]}" || rc=1
    done
    return "$rc"
}
gated "shard-$k" parted
