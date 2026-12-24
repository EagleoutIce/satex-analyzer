#!/bin/sh
# Which trees passed the whole browser suite. A stamp is a file named by the tree's hash, in git's own directory:
# a cleaned target/ loses none, and every work copy sees them. scripts/e2e.sh release writes one after its run.
#   scripts/e2e-stamp.sh tree              the checked-out tree's hash; fails when a file differs from HEAD
#   scripts/e2e-stamp.sh write TREE FILE   stamps TREE, with FILE (the run's results) as the evidence
#   scripts/e2e-stamp.sh bumped            stamps the work copy release.sh just prepared from a stamped HEAD
#   scripts/e2e-stamp.sh check             fails unless HEAD's tree is stamped; only release texts may differ
set -eu
cd "$(git rev-parse --show-toplevel)"
stamps=$(git rev-parse --path-format=absolute --git-common-dir)/e2e-green

# The stamped tree HEAD equals but for the texts written after the run.
stamped() {
    for s in "$stamps"/*; do
        [ -f "$s" ] || continue
        git diff --quiet "$(basename "$s")" HEAD -- . ':(exclude)CHANGELOG.md' ':(exclude)doc/release-notes' 2>/dev/null &&
            echo "$s" && return
    done
    return 1
}

case ${1:-} in
    tree)
        [ -z "$(git status --porcelain)" ] || { echo "e2e: the work copy differs from HEAD: a run on it stands for no tree" >&2; exit 1; }
        git rev-parse 'HEAD^{tree}' ;;
    write)
        mkdir -p "$stamps"
        cp "$3" "$stamps/$2"
        echo "e2e: tree $2 is green" ;;
    bumped)
        from=$(stamped)
        index=$(mktemp)
        cp "$(git rev-parse --git-path index)" "$index"
        GIT_INDEX_FILE=$index git add -A
        cp "$from" "$stamps/$(GIT_INDEX_FILE=$index git write-tree)"
        rm -f "$index" ;;
    check)
        stamped >/dev/null || {
            echo "no green e2e run on the tree of $(git rev-parse --short HEAD): scripts/e2e.sh release (builds the playground, runs every scenario)" >&2
            exit 1
        } ;;
    *) sed -n '2,7s/^# \{0,1\}//p' "$0" >&2; exit 2 ;;
esac
