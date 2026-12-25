#!/usr/bin/env bash
# The action's satex cache folder, in three steps: `key` before the restore, `before` the lint and `after` it.
# `after` says in one line what the run reused, and whether there is anything new to save.
# Written for bash 3.2 (macOS runners).
# Inputs by environment: CACHE_DIR, CACHE_KEY, CACHE_SAVE (auto|true|false), SATEX_VERSION_USED, RUNNER_OS,
# RUNNER_ARCH, RUNNER_TEMP, GITHUB_WORKSPACE, GITHUB_REPOSITORY, PR_NUMBER, PR_HEAD.
set -euo pipefail

sha() { if command -v sha256sum >/dev/null; then sha256sum "$@"; else shasum -a 256 "$@"; fi; }
slug() { tr -c 'A-Za-z0-9.\n' '-' | tr -s -; }
output() { echo "$1" >> "${GITHUB_OUTPUT:-/dev/stdout}"; }

temp="${RUNNER_TEMP:-${TMPDIR:-/tmp}}"
before="$temp/satex-cache-before"

# One line per cache entry with its content. Left out: what holds the runner's own file times
# (`content-hashes`, `kept`, `probe`), is written anew on every machine, and is cheap to make again.
entries() {
  [ -d "$1" ] || return 0
  (
    cd "$1"
    for f in *.postcard; do
      case "$f" in "*.postcard" | probe-* | content-hashes-* | kept-*) continue ;; esac
      sha "$f"
    done
  ) | LC_ALL=C sort -k2
}

case "${1:?key, before or after}" in
  key)
    dir="${CACHE_DIR:-$temp/satex-cache}"
    case "$dir" in
      /* | [A-Za-z]:[\\/]*) ;;
      *) dir="${GITHUB_WORKSPACE:-$PWD}/$dir" ;;
    esac
    tl=none
    if command -v tex >/dev/null; then tl=$(tex --version | head -n1 | slug); fi
    cfg=nocfg
    if [ -f satex.yaml ]; then cfg=$(sha satex.yaml | cut -c1-16); fi
    sat="${SATEX_VERSION_USED:-$(satex --version | head -n1 | slug)}"
    own=$(printf '%s' "${CACHE_KEY:-}" | slug)
    family="satex-${own:+$own-}${RUNNER_OS:-}-${RUNNER_ARCH:-}-$sat-$tl-"
    output "dir=$dir"
    output "family=$family"
    output "prefix=$family$cfg"
    echo "SATEX_CACHE=$dir" >> "${GITHUB_ENV:-/dev/null}"
    ;;
  before)
    entries "${SATEX_CACHE:?}" > "$before"
    # what satex reads it marks as used: newer than this file afterwards
    sleep 1
    touch "$before.mark"
    ;;
  after)
    now=$(mktemp "$temp/satex-cache-after.XXXXXX")
    entries "${SATEX_CACHE:?}" > "$now"
    # entries restored unchanged and read by this run, and entries it made or changed
    reused=$(cd "$SATEX_CACHE" 2>/dev/null && find . -maxdepth 1 -name '*.postcard' -newer "$before.mark" |
      sed 's|^\./||' | while IFS= read -r f; do
        line=$(grep -F "  $f" "$now" || true)
        [ -z "$line" ] || ! grep -qxF "$line" "$before" || echo "$f"
      done) || reused=
    built=$(LC_ALL=C comm -13 <(LC_ALL=C sort "$before") <(LC_ALL=C sort "$now") | awk '{ print $2 }')
    count() {
      printf '%s\n' "$1" | awk '
        /^format-/ { n[1]++ } /^package-/ { n[2]++ } /^document-/ { n[3]++ }
        END {
          split("kernel,package,stored run", of, ",")
          for (i = 1; i <= 3; i++) if (n[i]) out = out (out ? ", " : "") n[i] " " of[i] (n[i] > 1 ? "s" : "")
          print out ? out : "nothing"
        }'
    }
    echo "satex cache: reused $(count "$reused"), built $(count "$built")"
    changed=false
    cmp -s "$before" "$now" || changed=true
    save=$changed
    case "${CACHE_SAVE:-auto}" in
      false) save=false ;;
      auto)
        # a pull request of a fork: its caches are seen by no other run and only fill the quota, and
        # under `pull_request_target` they would be what the base branch restores next
        if [ -n "${PR_NUMBER:-}" ] && [ "${PR_HEAD:-}" != "${GITHUB_REPOSITORY:-}" ]; then save=false; fi
        ;;
    esac
    [ -s "$now" ] || save=false
    output "changed=$changed"
    output "save=$save"
    output "state=$(sha "$now" | cut -c1-16)"
    rm -f "$now"
    ;;
  *) echo "cache.sh: unknown step $1" >&2; exit 2 ;;
esac
