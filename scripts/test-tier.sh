#!/usr/bin/env bash
# The integration suite in tiers, chosen by the seconds in tests/times.txt:
#   smoke    the per-edit loop: quick with QUICK_SECONDS 0.3, QUICK_MIN 0 and
#            QUICK_NEW 0 (tests not in tests/times.txt left out: some take minutes)
#   quick    the edit loop: tests under QUICK_SECONDS (1), the QUICK_MIN (1)
#            cheapest of every module, and tests not measured yet
#   changed  the per-edit loop: the tests that most likely notice the change
#            (scripts/likely.py: git history, the changed text, recorded coverage),
#            most likely per second first, SECONDS_OF_TESTS (2400) of them, plus
#            those of tests/changed-map.txt. A first verdict comes after FIRST_SECONDS
#            (60). Changed means: differs from the pristine copy CHANGED_BASE
#            (default ../base, a helper's work copy), else from HEAD. It says how
#            many tests of the fast tier it left out: the fast tier stays the gate.
#   coverage records which tests run which functions, for changed (an hour or more)
#   fast     the gate before a commit: all but tests/slow.txt and
#            tests/known-red.txt, plus the unit tests in src/ (scripts/t.sh
#            without arguments runs its integration tests in one process)
#   slow     only tests/slow.txt
#   reds     each known red alone under RED_SECONDS (300): which turned green
#   measure  fast and slow with timings: rewrites tests/times.txt and names the
#            tests of SLOW_SECONDS (30) or more that tests/slow.txt lacks
#            (its head says which of them stay in the gate)
# Every run records what failed in target/scratch/last-failed.txt (one name per
# line); the next run starts with those tests, and FAIL_FAST=1 (always with
# changed) runs the rest in cheap-then-dear batches and stops after the first
# batch with a failure.
#   scripts/test-tier.sh TIER [filter...] [-- libtest args]
# The tests whose name contains one of the filters run; a filter that names no test fails. One build, then SHARDS
# processes (smoke, quick and changed 2, else 4) of THREADS test threads (3 to 6, by the room cap.sh found), balanced by time.
# Each shard takes its own target/scratch/lock2.sh slot when that exists and
# this script does not already run in one (cap.sh sets SATEX_SLOT); smoke, quick
# and changed take one slot for all, smoke and changed as short jobs
# (LOCK_CLASS), ahead of the tiers. These two build the
# `edit` profile (PROFILE), whose rebuild after an edit is a sixth of `fast`'s. A shard
# whose process is killed (OOM) reruns its unfinished tests, then one at a
# time; what still does not finish is reported. All shards share the
# suite's caches (target/scratch/test-cache), which lock their builds.
# Env as scripts/t.sh (PROFILE, JOBS, CARGO_TARGET_DIR, TEXLIVE), and SHARD_SECONDS
# (1800), the most one shard may run.
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/one-path.sh
one_path "$@"
export LC_ALL=C
source scripts/texlive.sh
texlive_use
args=("$@")
tier=${1:?usage: $0 smoke|quick|changed|fast|slow|reds|measure|coverage [filter...] [-- libtest args]}; shift
case $tier in smoke|changed) export LOCK_CLASS=${LOCK_CLASS:-short} PROFILE=${PROFILE:-edit} ;; *) export PROFILE=${PROFILE:-fast} ;; esac
[ "$tier" != smoke ] || { tier=quick; QUICK_SECONDS=${QUICK_SECONDS:-0.3} QUICK_MIN=${QUICK_MIN:-0} QUICK_NEW=${QUICK_NEW:-0}; }
filters=(); while [ $# -gt 0 ] && [ "$1" != -- ]; do filters+=("$1"); shift; done
[ "${1:-}" != -- ] || shift
pass=("$@")
names() { grep -v '^\s*\(#\|$\)' "$1" || true; }
# The seconds each test took: this checkout's latest (target/scratch/test-times.txt, which
# every run updates with what it timed) over tests/times.txt, sorted by name.
local_times=target/scratch/test-times.txt
# `seconds name` lines of $1, then those of $2 for the names $1 lacks, sorted by name.
newer() { { cat "$1" 2>/dev/null; join -v2 -1 2 -2 2 -o 2.1,2.2 <(sort -k2,2 "$1" 2>/dev/null) <(sort -k2,2 "$2" 2>/dev/null); } | sort -k2,2; }
times() { newer "$local_times" tests/times.txt; }
mapfile -t slow < <(names tests/slow.txt)
mapfile -t reds < <(names tests/known-red.txt)
if [ "$tier" = reds ]; then
    for t in "${reds[@]}"; do
        if timeout "${RED_SECONDS:-300}" scripts/t.sh --exact "$t" >/dev/null 2>&1; then echo "GREEN $t"
        elif [ $? = 124 ]; then echo "TIMEOUT $t"; else echo "red $t"; fi
    done
    exit
fi
# The main checkout's slots, from a linked worktree too.
lock2=$(git rev-parse --path-format=absolute --git-common-dir)/../target/scratch/lock2.sh
slot=()
[ -n "${SATEX_SLOT:-}" ] || [ ! -x "$lock2" ] || slot=("$lock2")
# The edit loop queues once: build and tests in one slot, as wide as cap.sh found room for (WIDE).
case $tier in quick|changed) [ "${#slot[@]}" = 0 ] || CAP_SECONDS=${SHARD_SECONDS:-1800} exec "${slot[@]}" scripts/test-tier.sh "${args[@]}" ;; esac
in_slot() { CAP_SECONDS=${SHARD_SECONDS:-1800} "${slot[@]}" "$@"; }
coverage=${COVERAGE:-$(dirname "$lock2")/coverage.xz}  # which tests run which functions: the tier `coverage`, renewed nightly
if [ "$tier" = coverage ]; then CAP_SECONDS=${CAP_SECONDS:-21600} exec "${slot[@]}" scripts/coverage.sh "$coverage"; fi
# One build, in a slot: the integration binary, and the unit tests only where they run (fast):
# compiling the library a second time as a test crate doubles an edit's rebuild.
mapfile -t bins < <(CAP=0 BUILD_ONLY=$([ "$tier" = fast ] && echo 1 || echo it) in_slot scripts/t.sh)
it=$(printf '%s\n' "${bins[@]}" | grep '/it-' || true); lib=$(printf '%s\n' "${bins[@]}" | grep -v '/it-' || true)
[ -n "$it" ] || { echo "no test binary built" >&2; exit 1; }
export RUST_MIN_STACK=${RUST_MIN_STACK:-$(sed -n 's/^RUST_MIN_STACK *= *"\([0-9]*\)"/\1/p' .cargo/config.toml)}
all=$("$it" --list 2>/dev/null | sed -n 's/: test$//p' | sort)
stale=$(comm -23 <(printf '%s\n' "${slow[@]}" "${reds[@]}" | sort -u) <(echo "$all"))
[ -z "$stale" ] || { echo "tests/slow.txt or tests/known-red.txt names tests that no longer exist:" >&2; echo "$stale" >&2; exit 1; }
tlskip=$(texlive_skips "$(texlive_year)")
[ -z "$tlskip" ] || printf 'not on TeX Live %s: %s\n' "$(texlive_year)" "$tlskip" >&2
skip=$(printf '%s\n' "${slow[@]}" "${reds[@]}" $(cut -f1 <<<"$tlskip") | sed '/^$/d' | sort -u)
quick_set() {
    local timed
    timed=$(join -a1 -1 1 -2 2 -o 0,2.1 -e - <(sort) <(times))
    { awk -v q="${QUICK_SECONDS:-1}" -v new="${QUICK_NEW:-1}" '$2 == "-" ? new : $2 < q { print $1 }' <<<"$timed"
      awk '$2 != "-" { m = $1; sub(/::.*/, "", m); print m, $2, $1 }' <<<"$timed" |
          sort -k1,1 -k2,2g | awk -v k="${QUICK_MIN:-1}" 'n[$1]++ < k { print $3 }'; } | sort -u
}
changed_files() {
    local base=${CHANGED_BASE:-${SATEX_AT:-.}/../base}
    if [ -d "$base/src" ]; then
        # 1 says that something differs
        { diff -rq -x target -x .git "$base" . || [ $? = 1 ]; } | sed -nE -e 's/^Files .* and \.\/(.*) differ$/\1/p' \
            -e "s|^Only in (\\./\|$base/)([^:]*): (.*)\$|\\2/\\3|p" -e "s|^Only in (\\.\|$base): (.*)\$|\\2|p"
    else git diff --name-only HEAD; git ls-files -o --exclude-standard; fi
}
# The filters of tests/changed-map.txt for the changed files on stdin; quick for those of $1 (known to nothing) without one.
changed_filters() {
    local f glob rest hit all=0 quick=0
    while read -r f; do
        hit=0
        while read -r glob rest; do
            [[ -z $glob || $glob == '#'* ]] && continue
            # shellcheck disable=SC2053
            if [[ $f == $glob ]]; then hit=1; if [ "$rest" = all ]; then all=1; else printf '%s\n' $rest; fi; break; fi
        done <tests/changed-map.txt
        if [ "$hit" = 0 ] && [[ $f == src/* || $f == crates/* || $f == tests/it/* ]] && grep -qxF -- "$f" <<<"$1"; then
            quick=1; echo "nothing is known about $f: adding the quick tier" >&2
        fi
    done
    [ "$all" = 0 ] || echo all
    [ "$quick" = 0 ] || echo quick
}
case $tier in
    quick|changed|fast|measure) set_=$(comm -23 <(echo "$all") <(echo "$skip")) ;;&
    measure) set_=$(printf '%s\n' "$set_" "${slow[@]}" | sort -u) ;;
    slow) set_=$(printf '%s\n' "${slow[@]}") ;;
    quick) set_=$(quick_set <<<"$set_") ;;
    changed) fastset=$set_; files=$(changed_files | sort -u)
        [ -n "$files" ] || { echo "nothing changed"; exit 0; }
        base=${CHANGED_BASE:-${SATEX_AT:-.}/../base}; [ -d "$base/src" ] || base=HEAD
        [ -s "$coverage" ] || coverage=
        picked=$({ echo "$set_"; echo; echo "$files"; } | python3 scripts/likely.py pick "$base" <(times) ${coverage:+"$coverage"})
        # The rules, for what no commit and no map knows, and for files whose tests are certain.
        mapfile -t cf < <(changed_filters "$(sed -n 's/^unknown\t//p' <<<"$picked")" <<<"$files" | sort -u)
        picked=$(sed '/^unknown\t/d' <<<"$picked")
        if printf '%s\n' "${cf[@]}" | grep -qx all; then :
        else
            for f in "${cf[@]}"; do [ "$f" = quick ] || grep -qF -- "$f" <<<"$all" || echo "changed: no test matches $f (tests/changed-map.txt)" >&2; done
            set_=$({ echo "$picked"
                for f in "${cf[@]}"; do if [ "$f" = quick ]; then quick_set <<<"$fastset"; else grep -F -- "$f" <<<"$fastset" || true; fi; done
            } | grep . | sort -u || true)
            echo "changed: $(grep -c . <<<"$set_") of the fast tier's $(wc -l <<<"$fastset") tests${cf[*]:+ (rules: ${cf[*]})}, the likeliest first${coverage:+, by coverage}; the others are left out, the fast tier stays the gate" >&2
            [ -n "$set_" ] || { echo "no changed file maps to tests"; exit 0; }
        fi ;;
    fast) ;;
    *) echo "usage: $0 smoke|quick|changed|fast|slow|reds|measure|coverage [filter...] [-- libtest args]" >&2; exit 2 ;;
esac
# A filter that names no test at all fails: a misspelled name is no pass.
for f in "${filters[@]}"; do grep -qF -- "$f" <<<"$all" || { echo "no test matches the filter $f" >&2; exit 1; }; done
[ "${#filters[@]}" = 0 ] || set_=$(grep -F -f <(printf '%s\n' "${filters[@]}") <<<"$set_" || true)
[ -n "$set_" ] || { echo "no tests selected" >&2; exit 1; }
[ "$tier" != quick ] || [ "${#filters[@]}" -gt 0 ] || [ -s tests/times.txt ] || echo "tests/times.txt is empty: run measure" >&2
case $tier in quick|changed) shards=${SHARDS:-2} threads=${THREADS:-$(((${WIDE:-12} + 1) / 2))} ;; *) shards=${SHARDS:-4} threads=${THREADS:-3} ;; esac
mkdir -p "${CARGO_TARGET_DIR:-target}"; out=$(mktemp -d -p "${CARGO_TARGET_DIR:-target}" tier.XXXXXX)
# Runs the listed tests; reruns the unfinished ones of a killed process,
# first with the same threads, then one at a time.
shard() {
    local list=$1 log=${1%.list}.log t rc
    : >"$log"
    # Its slot says how wide it may be (WIDE, cap.sh); a rerun after a kill is as narrow as THREADS or 3.
    for t in "${THREADS:-wide}" "$threads" 1; do
        rc=0
        mapfile -t todo < <(comm -23 <(sort "$list") <(sed -n 's/^test \(.*\) \.\.\. \(ok\|FAILED\|ignored\).*/\1/p' "$log" | sort))
        [ "${#todo[@]}" -gt 0 ] || return 0
        # exec: the recorded pid is the test binary's, which FAIL_FAST stops.
        (in_slot() { CAP_SECONDS=${SHARD_SECONDS:-1800} exec "${slot[@]}" "$@"; }
         in_slot env RUSTC_BOOTSTRAP=1 bash -c 't=$1; [ "$t" != wide ] || t=$((${WIDE:-0} / 2 > $2 ? WIDE / 2 : $2)); shift 2; exec "$@" --test-threads "$t"' - "$t" "$threads" \
             "$it" --exact -Z unstable-options --report-time "${pass[@]}" "${todo[@]}") >>"$log" 2>&1 &
        echo $! >"${list%.list}.pid"
        wait $! || rc=$?
        # 137: SIGKILL, the OOM killer. Any other end (a failure, a timeout, FAIL_FAST's stop) is final.
        [ "$rc" = 137 ] || return 0
        echo "shard $(basename "$list" .list): killed (OOM?), rerunning its unfinished tests" >&2
    done
}
libstarted=
phase() {
    local d="$out/$1" list tests
    tests=$(cat); [ -n "$tests" ] || return 0
    mkdir -p "$d"
    join -a1 -1 1 -2 2 -o 0,2.1 -e 1 <(sort <<<"$tests") <(times) | sort -k2 -rn |
        awk -v n="$shards" -v d="$d" '{ b = 1; for (i = 2; i <= n; i++) if (s[i] < s[b]) b = i; s[b] += $2; print $1 > (d "/" b ".list") }'
    local pids=() watcher
    for list in "$d"/*.list; do shard "$list" & pids+=($!); done
    if [ "$tier" = fast ] && [ -n "$lib" ] && [ "${#filters[@]}" = 0 ] && [ -z "$libstarted" ]; then
        libstarted=1
        # one binary a crate, one after the other in the one slot
        in_slot bash -c 'for b in $1; do "$b" --test-threads "$2" || echo "failed: $b"; done' lib "$lib" "$threads" >"$out/lib.out" 2>&1 & pids+=($!)
    fi
    watch_failures "$d" & watcher=$!
    wait "${pids[@]}" || true
    kill "$watcher" 2>/dev/null; wait "$watcher" 2>/dev/null || true
    ! grep -qs '^test .* \.\.\. FAILED' "$d"/*.log
}
# Names each failure on stderr as it happens, not only when the phase ends.
# FAIL_FAST stops the phase's shards at the first one; that test is then rerun
# alone, so its message is not lost with the stopped process.
watch_failures() {
    local d=$1 new
    : >"$d/named"
    while sleep 1; do
        new=$(cat "$d"/*.log 2>/dev/null | sed -n 's/^test \(.*\) \.\.\. FAILED.*/\1/p' | sort -u | comm -23 - "$d/named")
        [ -n "$new" ] || continue
        echo "$new" | sed "s/^/[$(($(date +%s) - start)) s] FAILED /" >&2
        sort -u "$d/named" - <<<"$new" >"$d/named.new"; mv "$d/named.new" "$d/named"
        if [ -n "${FAIL_FAST:-}" ] && [ ! -e "$d/stopped" ]; then
            head -1 <<<"$new" >"$d/stopped"
            for p in "$d"/*.pid; do kill "$(cat "$p")" 2>/dev/null || true; done
        fi
    done
}
start=$(date +%s)
lastfile=target/scratch/last-failed.txt
prev=$(sort -u "$lastfile" 2>/dev/null || true)
first=$(comm -12 <(echo "$set_" | sort) <(echo "$prev"))
rest=$(comm -23 <(echo "$set_" | sort) <(echo "$first"))
ok=1
if [ -n "$first" ]; then echo "$(echo "$first" | wc -l) failed last time first" >&2; phase 1 <<<"$first" || ok=0; fi
if [ "$ok" = 0 ] && [ -n "${FAIL_FAST:-}" ]; then :
elif [ "$tier" = changed ] || [ -n "${FAIL_FAST:-}" ]; then
    cheap=$(join -1 1 -2 2 -o 0,2.1 <(echo "$rest" | sort) <(times) | awk -v q="${CHEAP_SECONDS:-1}" '$2 < q { print $1 }')
    # changed: a verdict of the likeliest after a minute, then the others.
    [ -z "${picked:-}" ] || cheap=$(awk -v most=$((${FIRST_SECONDS:-60} * shards * threads)) '
        FILENAME == ARGV[1] { took[$2] = $1; next } FILENAME == ARGV[2] { left[$1]; next }
        $1 in left && ((sum += ($1 in took ? took[$1] : 1)) <= most || !n) { n++; print $1 }' <(times) <(echo "$rest") <(echo "$picked"))
    dear=$(comm -23 <(echo "$rest" | sort) <(echo "$cheap" | sort))
    phase 2 <<<"$cheap" || ok=0
    echo "[$(($(date +%s) - start)) s] first verdict: $(grep -c . <<<"$cheap") tests, $([ "$ok" = 1 ] && echo green || echo red); $(grep -c . <<<"$dear") to go" >&2
    if [ "$ok" = 1 ] || [ -z "${FAIL_FAST:-}" ]; then phase 3 <<<"$dear" || ok=0; fi
else
    phase 2 <<<"$rest" || ok=0
fi
for f in "$out"/*/stopped; do
    [ -e "$f" ] || continue
    t=$(cat "$f")
    ! grep -qsx -- "---- $t stdout ----" "$out"/*/*.log || continue
    echo "FAIL_FAST: stopped at $t, rerunning it alone for its message" >&2
    in_slot env RUSTC_BOOTSTRAP=1 "$it" --exact -Z unstable-options --report-time "${pass[@]}" "$t" >"${f%stopped}rerun.log" 2>&1 || true
done
cat "$out"/*/*.log | grep -E '^test .* \.\.\. (ok|FAILED|ignored)' | sort -u >"$out/results"
failed=$(sed -n 's/^test \(.*\) \.\.\. FAILED.*/\1/p' "$out/results")
ran=$(sed -n 's/^test \(.*\) \.\.\. .*/\1/p' "$out/results" | sort -u)
# With FAIL_FAST the skipped batches are not unfinished.
[ -z "${FAIL_FAST:-}" ] || [ "$ok" = 1 ] || set_=$ran
unfinished=$(comm -23 <(echo "$set_" | sort) <(sed -n 's/^test \(.*\) \.\.\. .*/\1/p' "$out/results" | sort -u))
rc=0
# What failed or did not finish stays in last-failed.txt; the rest of this run's tests leave it.
mkdir -p target/scratch
{ comm -23 <(echo "$prev") <(echo "$set_" | sort); echo "$failed"; echo "$unfinished"; } | grep . | sort -u >"$lastfile" || : >"$lastfile"
# What a test could not check, such as lean:: without Lean: it passed, and says so past libtest's capture.
cat "$out"/*/*.log | grep -o 'SKIPPED .*' | sort -u || true
for t in $failed; do sed -n "/^---- $t stdout ----\$/,/^\(---- \|failures:\$\)/p" "$out"/*/*.log | sed '$d'; done
echo "$(grep -c ' ok' "$out/results" || true) passed, $(echo -n "$failed" | grep -c . || true) failed, $(echo -n "$unfinished" | grep -c . || true) unfinished of $(echo "$set_" | wc -l) ($tier, $shards shards x $threads threads, $(($(date +%s) - start)) s)"
[ -z "$failed" ] || { echo "FAILED:"; echo "$failed" | sed 's/^/  /'; rc=1; }
[ -z "$unfinished" ] || { echo "UNFINISHED (killed or timed out):"; echo "$unfinished" | sed 's/^/  /'; rc=1; }
if [ -f "$out/lib.out" ]; then
    [ "$(grep -c '^test result: ok' "$out/lib.out")" = "$(wc -l <<<"$lib")" ] || { grep -E '^test .* FAILED|^test result' "$out/lib.out"; echo "unit tests FAILED"; rc=1; }
    grep '^test result' "$out/lib.out" | sed 's/^/unit tests: /'
fi
sed -nE 's/^test (\S+) \.\.\. ok <([0-9.]+)s>$/\2 \1/p' "$out/results" | sort -k2,2 >"$out/timed"
if [ -s "$out/timed" ]; then
    newer "$out/timed" "$local_times" >"$out/local"
    mv "$out/local" "$local_times"
fi
if [ "$tier" = measure ]; then
    # This run's seconds, then the old ones of tests it did not run. lean:: stays slow:
    # seconds here, eight minutes where the model is not built yet.
    sed -nE 's/^test (\S+) \.\.\. \S+ <([0-9.]+)s>$/\2 \1/p' "$out/results" >"$out/new"
    newer "$out/new" tests/times.txt >"$out/merged" && cp "$out/merged" tests/times.txt
    awk -v s="${SLOW_SECONDS:-30}" '$1 >= s {print $2}' tests/times.txt | sort |
        comm -23 - <(names tests/slow.txt | sort) | sed 's/^/as slow as tests\/slow.txt takes, in the gate: /'
    echo "tests/times.txt: $(wc -l <tests/times.txt) tests"
fi
[ -n "${KEEP:-}" ] && echo "logs: $out" || rm -rf "$out"
exit $rc
