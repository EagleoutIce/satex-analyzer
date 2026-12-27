#!/bin/sh
set -eu

usage() {
    echo "Usage: $0 <patch|minor|major> \"<title>\"" >&2
    exit 1
}

if [ $# -ne 2 ]; then
    usage
fi

BUMP_TYPE="$1"
TITLE="$2"

case "$BUMP_TYPE" in
    patch|minor|major)
        ;;
    *)
        usage
        ;;
esac

# Check for dirty working tree
if ! git diff-index --quiet HEAD --; then
    echo "Error: working tree is dirty. Commit or stash changes first." >&2
    exit 1
fi

if [ -n "$(git ls-files --others --exclude-standard)" ]; then
    echo "Error: untracked files present. Commit or stash them first." >&2
    exit 1
fi

# Every fault a user reported is a browser scenario: no release without all of them green on this very tree
scripts/e2e-stamp.sh check || exit 1

# Get current version from Cargo.toml
CURRENT_VERSION=$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml | head -1)
if [ -z "$CURRENT_VERSION" ]; then
    echo "Error: could not read version from Cargo.toml" >&2
    exit 1
fi

# Parse version
IFS='.' read -r MAJOR MINOR PATCH <<EOF
$CURRENT_VERSION
EOF

# Compute next version
case "$BUMP_TYPE" in
    patch)
        PATCH=$((PATCH + 1))
        ;;
    minor)
        MINOR=$((MINOR + 1))
        PATCH=0
        ;;
    major)
        MAJOR=$((MAJOR + 1))
        MINOR=0
        PATCH=0
        ;;
esac

NEW_VERSION="${MAJOR}.${MINOR}.${PATCH}"

# `sed s/$1/$2/` in each file, failing on a file without a match: its text moved, and the old version would stay
swap() {
    local from=$1 to=$2 file
    shift 2
    for file in "$@"; do
        grep -q -- "$from" "$file" || { echo "$file: no line matches $from" >&2; exit 1; }
        sed -i "s/$from/$to/" "$file"
    done
}

# Unreleased becomes the new version in CHANGELOG.md (fails when it is empty)
awk '/^## Unreleased/ { u = 1; next } u && /^## / { exit } u && NF { found = 1 } END { exit !found }' CHANGELOG.md \
    || { echo "CHANGELOG.md: Unreleased is empty" >&2; exit 1; }
# An entry is written before its commit has a hash: the link is due by the release
bare=$(awk '/^## Unreleased/ { u = 1; next } u && /^## / { exit } u && /^- `(feat|fix|perf)`/ && !/\/commit\//' CHANGELOG.md)
[ -z "$bare" ] || { printf 'CHANGELOG.md: entries without a commit link (scripts/changelog-links.py adds them):\n%s\n' "$bare" >&2; exit 1; }
swap '^## Unreleased$' "## Unreleased\n\n## v${NEW_VERSION} ($(date +%Y-%m-%d))" CHANGELOG.md

# The lint numbers given so far are released: a mark with their hash pins them (rule_numbers_are_stable)
python3 - "v${NEW_VERSION}" <<'PY'
import sys
p = 'crates/reports/src/data/lint-numbers.txt'
lines = open(p).read().rstrip('\n').split('\n')
numbered = [l for l in lines if l and not l.startswith('#')]
h = 0xcbf29ce484222325
for b in '\n'.join(numbered).encode():
    h = ((h ^ b) * 0x100000001b3) & 0xFFFFFFFFFFFFFFFF
lines.append(f"# released {sys.argv[1]}: the {len(numbered)} numbered lines above never change (fnv {h:016x})")
open(p, 'w').write('\n'.join(lines) + '\n')
PY

# Get commits since last tag
LAST_TAG=$(git describe --tags --abbrev=0 2>/dev/null || echo "")

if [ -z "$LAST_TAG" ]; then
    COMMITS=$(git log --pretty=format:"- %h %s" --reverse)
else
    COMMITS=$(git log "${LAST_TAG}..HEAD" --pretty=format:"- %h %s" --reverse)
fi

if [ -n "$LAST_TAG" ] && [ "$(git log -1 --format=%ct -- doc/demo.gif)" -lt "$(git log -1 --format=%ct "$LAST_TAG")" ]; then
    echo "Warning: doc/demo.gif is older than $LAST_TAG: scripts/record-demo.sh records it again" >&2
fi

# Create release notes directory if it doesn't exist
mkdir -p doc/release-notes

# Write release notes
cat > "doc/release-notes/${NEW_VERSION}.md" <<EOF
# $TITLE

$(awk -v h="## v${NEW_VERSION} " 'index($0, h) == 1 { on = 1; next } on && /^## / { exit } on' CHANGELOG.md)

<details><summary>All commits</summary>

$COMMITS

</details>
EOF

# Update Cargo.toml
swap "^version = \"${CURRENT_VERSION}\"" "version = \"${NEW_VERSION}\"" Cargo.toml editors/intellij/build.gradle.kts
swap "^\(satex-[a-z]* = .*version = \"=\)${CURRENT_VERSION}\"" "\1${NEW_VERSION}\"" Cargo.toml
swap "^version: ${CURRENT_VERSION}$" "version: ${NEW_VERSION}" CITATION.cff
(cd editors/vscode && npm version --no-git-tag-version --allow-same-version "$NEW_VERSION" > /dev/null)

# Update Cargo.lock
cargo update --offline --workspace

# The bump changes no code: the prepared tree keeps the run's stamp, which release-tag.sh asks for
scripts/e2e-stamp.sh bumped

# Print summary
echo "Prepared release v${NEW_VERSION}"
echo ""
echo "Files changed:"
echo "  - Cargo.toml (version: $CURRENT_VERSION -> $NEW_VERSION)"
echo "  - Cargo.lock (updated)"
echo "  - CITATION.cff, editors/vscode, editors/intellij"
echo "  - CHANGELOG.md (Unreleased -> v${NEW_VERSION})"
echo "  - doc/release-notes/${NEW_VERSION}.md (created)"
echo ""
echo "Next steps:"
echo "  git add -A && git commit -S -m 'build(release): v$NEW_VERSION, <what it brings>'"
echo "  git push origin main"
echo "  scripts/release-tag.sh --dry-run   # every release job on main, uploads nothing. Tags only when it and CI are green"
echo "A failed step after the tag: fix it on main, then gh workflow run release.yml --ref main -f tag=v${NEW_VERSION}"
