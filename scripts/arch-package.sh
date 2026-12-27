#!/bin/sh
# The PKGBUILD of a release, on stdout: packaging/arch/PKGBUILD.in with the version and the sums of its archives.
#   scripts/arch-package.sh VERSION SHA256SUMS > PKGBUILD
# The sums stand in the file itself: one that fetched them beside the archive would accept any archive.
set -eu
version=$1 sums=$2
sum() {
    found=$(awk -v file="satex-$version-$1-unknown-linux-gnu.tar.gz" '$2 == file { print $1 }' "$sums")
    [ ${#found} -eq 64 ] || { echo "$0: $sums has no sum of the $1 archive of $version" >&2; exit 1; }
    echo "$found"
}
x86_64=$(sum x86_64) aarch64=$(sum aarch64)
sed -e "s/@VERSION@/$version/" -e "s/@SHA256_X86_64@/$x86_64/" -e "s/@SHA256_AARCH64@/$aarch64/" \
    "$(dirname "$0")/../packaging/arch/PKGBUILD.in"
