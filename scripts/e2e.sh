#!/bin/sh
# The playground's browser e2e suite (doc/site/e2e/README.md) against a dev server of its own:
#   scripts/e2e.sh quick|full|perf [run.mjs options: --only a,b --area x --shard 1/3 --repeat 3 --out DIR]
#   scripts/e2e.sh release   builds the playground from a clean work copy, runs every scenario and, when all are green, stamps
#                            the tree (scripts/e2e-stamp.sh). scripts/release.sh refuses a tree without the stamp
# Starts target/playground/satex-playground --dev on the first free port of 8472-8479, waits until it answers,
# runs doc/site/e2e/run.mjs, and stops the server by its PID. Build the server first with `cargo playground`.
# E2E_JOBS servers, each with a browser of its own, share the scenarios: on one server a page's build stops the one another
# page waits for, and only the newest builds are kept. Default: 2 where 12 GiB are free for this job, else 1 (a page takes
# 3 to 4 GB, and a tab killed at the job's memory cap fails its scenario). perf always 1.
#   CAP_MEM=14G target/scratch/lock2.sh scripts/e2e.sh quick     # two pages in a slot (its own cap, 9G, holds one)
set -eu

root=$(git rev-parse --show-toplevel)
cd "$root"
tier=${1:-quick}
[ $# -gt 0 ] && shift
# A stamp stands for this tree's own build and the whole suite: no option, no other server, site or sources.
tree=
if [ "$tier" = release ]; then
    [ $# = 0 ] || { echo "e2e: release takes no options" >&2; exit 2; }
    unset E2E_SERVER E2E_SITE E2E_SITE_SRC
    tree=$(scripts/e2e-stamp.sh tree)
    cargo playground --build-only
    set -- --again --out "target/e2e/release-$tree" # as CI does: what failed on a loaded machine runs once more, alone
    tier=full
fi
server=${E2E_SERVER:-target/playground/satex-playground}
[ -x "$server" ] || { echo "e2e: no $server (run cargo playground once)" >&2; exit 2; }

# A dead analyzer fails here in a second, not in every scenario.
site=${E2E_SITE:-target/site}
node doc/site/e2e/smoke.mjs "$site" || { echo "e2e: the built wasm does not analyze: no scenario run (rebuild with cargo playground)" >&2; exit 1; }

# The GiB this job can still take: the machine's, and what each memory cap above it leaves.
room() {
    r=$(awk '/MemAvailable/ { print int($2 / 1048576) }' /proc/meminfo)
    g=$(sed -n 's/^0:://p' /proc/self/cgroup 2>/dev/null)
    while [ -n "$g" ] && [ "$g" != / ]; do
        m=$(cat "/sys/fs/cgroup$g/memory.max" 2>/dev/null || echo max)
        if [ "$m" != max ]; then m=$(((m - $(cat "/sys/fs/cgroup$g/memory.current")) >> 30)); [ "$m" -ge "$r" ] || r=$m; fi
        g=${g%/*}
    done
    echo "${r:-0}"
}
jobs=${E2E_JOBS:-$([ "$(room)" -ge 12 ] && echo 2 || echo 1)}
[ "$tier" != perf ] || jobs=1
mkdir -p target/e2e
pids= ports= made=
trap 'kill $pids 2>/dev/null || true; wait $pids 2>/dev/null || true; for d in $made; do rm -rf "$d" "$d-compile"; done' EXIT
trap 'exit 130' INT TERM

# Starts a server on the first free port; the first one on target/site itself, the others on a copy of it (hard links): a
# server's builds go beside the site it serves.
next=8472
start() {
    port=
    while [ "$next" -le 8479 ]; do
        p=$next; next=$((next + 1))
        rc=0; curl -s -o /dev/null --max-time 2 "http://127.0.0.1:$p/" || rc=$?
        if [ "$rc" = 7 ]; then port=$p; break; fi
    done
    [ -n "$port" ] || { echo "e2e: ports 8472-8479 all taken" >&2; exit 2; }
    at=$site
    if [ -n "$ports" ]; then
        copy=$root/target/e2e/site-$port
        rm -rf "$copy" "$copy-compile"; made="$made $copy"
        cp -al "$site" "$copy" 2>/dev/null || { rm -rf "$copy"; cp -a "$site" "$copy"; }
        at=$copy
    fi
    "$server" --dev --as-is --port "$port" --out "$at" >"target/e2e/server-$port.log" 2>&1 &
    pids="$pids $!"; ports="${ports:+$ports,}$port"
}
i=0; while [ "$i" -lt "$jobs" ]; do start; i=$((i + 1)); done

for port in $(echo "$ports" | tr , ' '); do
    up= log=target/e2e/server-$port.log
    for _ in $(seq 1 600); do
        if curl -sf -o /dev/null "http://127.0.0.1:$port/play/"; then up=1; break; fi
        sleep 0.1
    done
    [ -n "$up" ] || { echo "e2e: the server on $port did not answer (log $log):" >&2; cat "$log" >&2; exit 2; }
done

node doc/site/e2e/run.mjs --port "$ports" --tier "$tier" "$@"
if [ -n "$tree" ]; then
    [ "$(scripts/e2e-stamp.sh tree)" = "$tree" ] || { echo "e2e: the work copy changed during the run: no stamp" >&2; exit 1; }
    scripts/e2e-stamp.sh write "$tree" "target/e2e/release-$tree/results.md"
fi
