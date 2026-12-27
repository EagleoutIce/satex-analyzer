#!/usr/bin/env bash
# The release binary of one target, optimized with satex.profdata (release.yml, job `profile`) where that fits and is
# usable. Without it the build succeeds all the same, with a warning. target/profiled says the profile was passed.
# It fits x86_64 Linux alone: cargo names the symbols of each target differently, and a profile is found by name.
#   scripts/release-build.sh TARGET [cargo|cross]
set -euo pipefail
cd "$(dirname "$0")/.."
target=$1; cargo=${2:-cargo}
. scripts/rustflags.sh
export SOURCE_DATE_EPOCH="${SOURCE_DATE_EPOCH:-$(git log -1 --format=%ct)}"
build() { RUSTFLAGS="$1" "$cargo" build --locked --release --target "$target" --bin satex; }
warn() { echo "::warning::$target: $1"; }
rm -f target/profiled
if [ "$target" != x86_64-unknown-linux-gnu ]; then
    warn "built without a profile: none is taken for this target"
    build "$REMAP"
elif [ ! -s satex.profdata ]; then
    warn "built without a profile: there is no satex.profdata"
    build "$REMAP"
elif build "-Cprofile-use=$PWD/satex.profdata$REMAP"; then
    mkdir -p target && touch target/profiled
else
    warn "built without a profile: the build with it failed"
    build "$REMAP"
fi
