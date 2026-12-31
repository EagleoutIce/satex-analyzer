#!/bin/sh
# Signs and pushes the tag of the release Cargo.toml names. It looks only at this clone: GitHub refuses the tag while
# CI or Pages is not green on the commit, and the release workflow publishes nothing before its own tests pass.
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

git tag -s -a "$TAG" -m "Release $TAG"
git push origin "$TAG"
echo "Pushed $TAG. A step that fails now: fix it on main, then gh workflow run release.yml --ref main -f tag=$TAG"
echo "When it is out: edit the release on GitHub and tick \"Publish this Action to the GitHub Marketplace\""
