#!/usr/bin/env bash
# Every check a push or CI makes that takes minutes, at once on the working tree: all faults come in one report, none
# an hour after the last.
#   scripts/check.sh [BASE]     BASE (origin/main): what the change is measured from
# Two lanes: what needs no cargo runs side by side; cargo's own checks follow each other, as they share a build lock.
# Then the pages, the roots of a project and the caches, which many changes touch, and the tests that most likely notice
# this one.
# Not here: every test (scripts/ci-local.sh), the site as a whole (`cargo playground --build-only`) and the browser tests
# (scripts/e2e.sh).
set -uo pipefail
cd "$(dirname "$0")/.."
base=$(git merge-base HEAD "${1:-origin/main}") || exit 2
logs=${CARGO_TARGET_DIR:-target}/check
rm -rf "$logs" && mkdir -p "$logs"

step() { # NAME COMMAND...: one line when it ends, its output only where it failed
    local name=$1 start=$SECONDS; shift
    if "$@" >"$logs/$name.log" 2>&1; then echo "ok    $name ($((SECONDS - start)) s)"
    else touch "$logs/$name.failed"; echo "FAIL  $name ($((SECONDS - start)) s), $logs/$name.log"; fi
}
messages() { git rev-list "$base..HEAD" | while read -r c; do git log -1 --pretty=%B "$c" | scripts/commit-msg-lint.sh - || exit 1; done; }
step fmt cargo fmt --all --check &
step messages messages &
step types scripts/typecheck-site.sh &
step links scripts/links.sh offline &
# some of the site's tests ask satex: the one of these sources, in the profile of the tests below
step build cargo build --locked --profile edit --bin satex
[ -n "${TEXDB_SATEX:-}" ] || export TEXDB_SATEX=$(realpath "${CARGO_TARGET_DIR:-target}")/edit/satex
step site-tests node doc/site/views.test.mjs &
step clippy cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
step other-systems scripts/lint-cross.sh
step citations cargo run --quiet --locked -p satex-docs -- --check-citations
step pages cargo run --quiet --locked --profile edit -p satex-docs -- --check &
step units cargo test --quiet --locked --profile edit --workspace --lib
step always scripts/test-tier.sh fast docs:: roots:: cache_agreement:: layering::
step changed scripts/test-tier.sh changed
wait
failed=$(find "$logs" -name '*.failed' | wc -l)
[ "$failed" = 0 ] && echo "check: all passed in $SECONDS s" || { echo "check: $failed failed"; exit 1; }
