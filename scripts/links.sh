#!/usr/bin/env bash
# The links of the documentation, as CI checks them (lychee.toml says what each remap is for):
#   scripts/links.sh offline          links into this repository, every page, in seconds
#   scripts/links.sh web [page...]    links into the web too (default: every page)
set -euo pipefail
cd "$(dirname "$0")/.."
shopt -s globstar
mode=${1:?offline or web}; shift
case $mode in
    offline) how=(--offline) ;;
    web) how=(--cache --max-cache-age 1d --remap '^https://mirrors\.ctan\.org/(.*)$ https://ctan.net/$1') ;;
    *) echo "links.sh: offline or web, not $mode" >&2; exit 2 ;;
esac
[ $# -gt 0 ] || set -- *.md doc/**/*.md
exec lychee --config lychee.toml --no-progress "${how[@]}" \
    --remap "https://github\.com/EagleoutIce/satex-analyzer/(?:blob|tree)/main/([^#]*)(#.*)? file://$PWD/\$1" \
    --remap "https://eagleoutice\.github\.io/satex-analyzer/wiki/([a-z][a-z-]*)(#.*)? file://$PWD/doc/wiki/\$1.md" \
    --remap "https://eagleoutice\.github\.io/satex-analyzer/changelog\.html(#.*)? file://$PWD/CHANGELOG.md" \
    --remap "https://eagleoutice\.github\.io/satex-analyzer/([a-z][a-z-]*)/(#.*)? file://$PWD/doc/site/\$1.html" \
    "$@"
