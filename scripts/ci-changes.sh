#!/usr/bin/env bash
# Prints which CI job groups the changed files concern, as `name=true|false`
# lines for $GITHUB_OUTPUT.
#   scripts/ci-changes.sh <base>    changes from <base> to HEAD
#   scripts/ci-changes.sh           no base known: everything runs
#   scripts/ci-changes.sh --rust    of the `git ls-tree -r` lines on stdin, those of files the Rust jobs read
# Sound over precise: a file not known to be irrelevant to the Rust build
# counts as relevant.
set -euo pipefail
cd "$(dirname "$0")/.."

rust=false links=false citations=false compliance=false packages=false
# compliance: the inputs of the engines' answers, which satex's own source is not among
emit() { printf 'rust=%s\nlinks=%s\ncitations=%s\ncompliance=%s\npackages=%s\n' "$rust" "$links" "$citations" "$compliance" "$packages"; }

# A Markdown page is a test input only if satex-doc generates it from
# doc/src/<page>.in (tests/it/docs.rs checks those are up to date).
generated() { local p=${1#doc/}; [[ -e "doc/src/$p.in" ]]; }

# Whether the Rust jobs read file $1.
concerns_rust() {
    case "$1" in
        editors/* | scripts/ci-await-artifact.py | LICENSE | CITATION.cff | lychee.toml | SEMANTICS.md | \
            .github/dependabot.yml | .github/codeql-config.yml | \
            .github/workflows/vscode.yml | .github/workflows/pages.yml | \
            .github/workflows/wiki.yml | .github/workflows/release.yml | \
            .github/workflows/codeql.yml) return 1 ;;
        *.md) generated "$1" ;;
        *) ;;
    esac
}

if [[ "${1-}" == --rust ]]; then
    while IFS=$'\t' read -r blob f; do if concerns_rust "$f"; then printf '%s\t%s\n' "$blob" "$f"; fi; done
    exit
fi

if [[ -z "${1-}" || "$1" =~ ^0+$ ]] || ! files=$(git diff --name-only "$1" HEAD 2>/dev/null); then
    rust=true links=true citations=true compliance=true packages=true
    emit
    exit
fi

while IFS= read -r f; do
    [[ -n "$f" ]] || continue
    case "$f" in
        *.md | lychee.toml) links=true ;;
    esac
    case "$f" in
        .github/workflows/ci.yml | scripts/ci-changes.sh) rust=true links=true citations=true compliance=true packages=true ;;
        tests/compliance/* | tests/it/compliance_matrix.rs | scripts/ci-test.sh) compliance=true ;;
        .github/tools.sha256 | scripts/ci-fetch.sh | scripts/links.sh) links=true ;;
        SEMANTICS.md | doc/src/tex-web-*) citations=true ;;
    esac
    case "$f" in
        scripts/pkgdb/* | scripts/*texdb* | scripts/tlpdb_site.py | scripts/texmap.py | scripts/texwords.py | scripts/site_names.py | scripts/test_*.py | \
            crates/tex/src/plugins/provider/* | crates/cli/src/cli/package_list.rs | tests/texdb/* | doc/site/build.py | \
            doc/site/texlive* | doc/site/tests/texlive.test.mjs | doc/site/texdb/* | doc/site/e2e/database.mjs) packages=true ;;
    esac
    if concerns_rust "$f"; then rust=true; fi
done <<<"$files"
[[ "$rust" == true ]] && citations=true
emit
