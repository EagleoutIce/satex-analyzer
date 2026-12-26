#!/usr/bin/env bash
# Puts the repository's files that the crates embed beside their build scripts, as crates.io packs a crate alone.
# `--allow-dirty` publishes them, git never sees them kept.
set -euo pipefail
cd "$(dirname "$0")/.."
for crate in crates/*/; do
    [ -f "$crate/build.rs" ] || continue
    for file in $(sed -n 's/.*("SATEX_[A-Z_]*", "\([^"]*\)").*/\1/p' "$crate/build.rs"); do
        mkdir -p "$crate/embedded/$(dirname "$file")"
        cp "$file" "$crate/embedded/$file"
        git add -f "$crate/embedded/$file"
    done
done
# the pages of `satex gui`, which a release fetched beforehand (scripts/ci-gui-pages.sh)
if [ -f gui-pages.zip ]; then
    mkdir -p crates/cli/embedded
    cp gui-pages.zip crates/cli/embedded/
    git add -f crates/cli/embedded/gui-pages.zip
fi
