#!/bin/sh
# Tags and pushes the release Cargo.toml names, only when it can no longer fail on a target:
# main is pushed, CI and the browser scenarios are green on it, and a release dry run passed on that same commit.
# Usage: scripts/release-tag.sh [--dry-run]   (--dry-run starts the release dry run and waits for it)
set -eu

die() {
    echo "release-tag: $*" >&2
    exit 1
}

VERSION=$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml | head -1)
TAG="v$VERSION"
HEAD=$(git rev-parse HEAD)

git diff-index --quiet HEAD -- || die "the working tree is dirty"
git fetch -q origin main
[ "$(git rev-parse origin/main)" = "$HEAD" ] || die "HEAD is not origin/main: push main first"
grep -q "^## $TAG " CHANGELOG.md || die "CHANGELOG.md has no $TAG section: run scripts/release.sh"
[ -f "doc/release-notes/$VERSION.md" ] || die "no doc/release-notes/$VERSION.md: run scripts/release.sh"
if git ls-remote --exit-code origin "refs/tags/$TAG" > /dev/null; then
    die "$TAG exists: rerun it with gh workflow run release.yml --ref main -f tag=$TAG"
fi

scripts/e2e-stamp.sh check || die "every browser scenario must be green on what is tagged"

# successful runs on HEAD of a workflow, for one event, whose title starts with $3
green() {
    gh run list --workflow "$1" --commit "$HEAD" --event "$2" --status success --json displayTitle \
        -q "[.[] | select(.displayTitle | startswith(\"$3\"))] | length"
}

if [ "${1:-}" = --dry-run ]; then
    gh workflow run release.yml --ref main -f tag=main -f publish=false
    sleep 10
    RUN=$(gh run list --workflow release.yml --commit "$HEAD" --event workflow_dispatch --json databaseId,displayTitle \
        -q '[.[] | select(.displayTitle == "Release main (dry run)")][0].databaseId')
    gh run watch "$RUN" --exit-status > /dev/null || die "the release dry run failed: gh run view $RUN"
fi

[ "$(green ci.yml push "")" -gt 0 ] || die "CI on $HEAD is not green (yet)"
[ "$(($(green pages.yml push "") + $(green pages.yml workflow_dispatch "")))" -gt 0 ] ||
    die "the Pages workflow, which runs the browser scenarios, is not green on $HEAD (yet)"
# the daily runs have what no push waits for (speed, the newest TeX Live, older ones): a red one is not passed over
last() {
    wf=$1
    shift
    [ "$(gh run list --workflow "$wf" --branch main "$@" --status completed --limit 1 --json conclusion -q '.[0].conclusion')" = success ]
}
last pages.yml || die "the last Pages run on main is red: gh run list --workflow pages.yml"
last ci.yml --event schedule || die "the last nightly CI run on main is red: gh run list --workflow ci.yml --event schedule"
[ "$(green release.yml workflow_dispatch "Release main (dry run)")" -gt 0 ] ||
    die "no green release dry run on $HEAD: scripts/release-tag.sh --dry-run"

git tag -s -a "$TAG" -m "Release $TAG"
git push origin "$TAG"
echo "Pushed $TAG. A step that fails now: fix it on main, then gh workflow run release.yml --ref main -f tag=$TAG"
echo "When it is out: edit the release on GitHub and tick \"Publish this Action to the GitHub Marketplace\""
