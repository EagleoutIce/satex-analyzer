#!/usr/bin/env bash
# Runs `satex lint` for the GitHub Action: once per named file, else once per root document found.
# The exit code is satex's own (1 findings or a failed run, 2 usage), the worst over all runs.
# `--fail-on` decides what fails. Written for bash 3.2 (macOS runners): no mapfile, no ${x,,}, no associative arrays.
# Inputs by environment: INPUT_FILES (whitespace separated), INPUT_ARGS, INPUT_FORMAT, INPUT_FAIL_ON, INPUT_SARIF_DIR.
set -o pipefail
read -ra files <<< "${INPUT_FILES:-}"
read -ra extra <<< "${INPUT_ARGS:-}"
format="${INPUT_FORMAT:-github}"
sarif_dir="${INPUT_SARIF_DIR:-satex-sarif}"
[ -z "${INPUT_FAIL_ON:-}" ] || extra+=(--fail-on "$INPUT_FAIL_ON")

# The files are written to a fresh folder of the runner, and copied into `sarif-dir` at the end: the checkout may hold
# links, or SARIF files of its own, under those names.
if [ "$format" = sarif ]; then
  case "$sarif_dir" in
    /*) ;;
    *)
      at=$sarif_dir
      while [ "$at" != . ] && [ "$at" != / ]; do
        if [ -L "$at" ]; then
          echo "satex: sarif-dir: $at is a link in the checkout, so nothing is written there" >&2
          exit 2
        fi
        at=$(dirname "$at")
      done
      ;;
  esac
  made=$(mktemp -d "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/satex-sarif.XXXXXX") || exit 2
  [ -z "${GITHUB_OUTPUT:-}" ] || echo "sarif=$made" >> "$GITHUB_OUTPUT"
  deliver() {
    mkdir -p "$sarif_dir" || return
    for f in "$made"/*.sarif; do
      [ -f "$f" ] || continue
      rm -f "$sarif_dir/${f##*/}" && cp "$f" "$sarif_dir/"
    done
  }
  trap deliver EXIT
fi

status=0 n=0
worst() { [ "$1" -le "$status" ] || status=$1; }

# One run on the file $1 (empty: satex discovers it) into the $2 SARIF file. Sets rc.
run_one() {
  local sel=()
  [ -z "$1" ] || sel=(-f "$1")
  if [ "$format" = sarif ]; then
    satex lint ${sel[@]+"${sel[@]}"} ${extra[@]+"${extra[@]}"} --format sarif > "$2"
  else
    satex lint ${sel[@]+"${sel[@]}"} ${extra[@]+"${extra[@]}"} --format "$format"
  fi
  rc=$?
}

if [ ${#files[@]} -gt 0 ]; then
  for f in "${files[@]}"; do
    n=$((n + 1))
    run_one "$f" "${made:-}/satex-$n.sarif"
    worst $rc
  done
  exit "$status"
fi

# No files. A machine format refuses several roots before it reads any and names them, so each gets its own run.
err=$(mktemp) out=$(mktemp)
satex lint ${extra[@]+"${extra[@]}"} --format "$format" > "$out" 2> "$err"
rc=$?
roots=$(sed -n 's/^satex: \(.*\) are each a root: name one with -f$/\1/p' "$err")
if [ "$rc" -ne 0 ] && [ -n "$roots" ]; then
  # names are absolute and joined by ", "
  oldifs=$IFS
  IFS=$'\n'
  list=($(printf '%s\n' "$roots" | sed 's/, \//\n\//g'))
  IFS=$oldifs
  for f in "${list[@]}"; do
    n=$((n + 1))
    run_one "$f" "${made:-}/satex-$n.sarif"
    worst $rc
  done
  exit "$status"
fi
n=1
if [ "$format" = sarif ]; then cp "$out" "$made/satex-1.sarif"; else cat "$out"; fi
cat "$err" >&2
exit "$rc"
