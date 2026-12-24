#!/usr/bin/env bash
# Downloads a released tool for a workflow and checks it before anything runs it.
#   scripts/ci-fetch.sh URL FILE
# .github/tools.sha256 names each archive's SHA-256, as `sha256sum` prints it. Another one fails.
# So does an archive it does not name yet: the message says the digest to review and add.
set -euo pipefail
url=$1 file=$2 name=${1##*/}
# GitHub's downloads answer 504 now and then.
for wait in 15 60 120 0; do
    curl -sSfL --retry 5 --retry-all-errors --proto '=https' -o "$file" "$url" && break
    [ "$wait" != 0 ] || exit 1
    sleep "$wait"
done
got=$(sha256sum "$file" | cut -d' ' -f1)
want=$(awk -v n="$name" '$2 == n { print $1 }' "$(dirname "$0")/../.github/tools.sha256")
if [ -z "$want" ]; then
    echo "::error title=no digest::$name is not in .github/tools.sha256 (this download: $got)"
    rm -f "$file"
    exit 1
elif [ "$got" != "$want" ]; then
    echo "::error title=wrong digest::$name is $got, .github/tools.sha256 says $want"
    rm -f "$file"
    exit 1
fi
