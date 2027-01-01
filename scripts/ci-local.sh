#!/usr/bin/env bash
# CI's blocking Linux jobs on this machine, in the image CI runs them in: what passes here passes there.
#   scripts/ci-local.sh [COMMIT]         tests COMMIT (HEAD): unit tests, generated pages, the site's packages, every
#                                        test but tests/slow.txt, and that each feature has one
#   scripts/ci-local.sh --all [COMMIT]   the slow tests too (CI's nightly and release tier)
#   scripts/ci-local.sh --passed COMMIT  whether COMMIT passed; .githooks/pre-push asks it
# Only what is committed is tested. A pass is kept by the content of the files the Rust jobs read
# (scripts/ci-changes.sh), so a commit that edits only a changelog needs no second run.
# The container uses the host's network: a bridge needs a module a kernel updated without a restart lacks.
# Env: THREADS (14) tests at once, CPUS (16), MEMORY (24g).
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
passed=$(realpath "$(git rev-parse --git-common-dir)")/satex-ci-passed

asked= all=
[ "${1-}" != --passed ] || { asked=1; shift; }
[ "${1-}" != --all ] || { all=1; shift; }
commit=$(git rev-parse --verify "${1:-HEAD}^{commit}")
# CI's `stable` is the newest one: the one this machine has, or newer
toolchain=$(rustc --version | cut -d' ' -f2)
content=$({ echo "$toolchain"; git ls-tree -r "$commit" | scripts/ci-changes.sh --rust; } | sha256sum | cut -c1-32)
if [ -n "$asked" ]; then [ -e "$passed/$content" ]; exit; fi

image=$(sed -n '/^  quick-linux:/,/^  [a-z]/s/^ *container: *//p' .github/workflows/ci.yml)
docker build --quiet --network host --tag satex-ci-local - >/dev/null <<EOF
FROM $image
RUN apt-get -o Acquire::Retries=5 update && apt-get -o Acquire::Retries=5 install -y --no-install-recommends build-essential poppler-utils jq curl ca-certificates python3 && rm -rf /var/lib/apt/lists
ENV RUSTUP_HOME=/rust/rustup PATH=/rust/cargo/bin:\$PATH
RUN curl -sSf --retry 5 https://sh.rustup.rs | CARGO_HOME=/rust/cargo sh -s -- -y --profile minimal --default-toolchain $toolchain
EOF

# a checkout of its own: no untracked file and no edit of the working tree takes part
work=$PWD/target/ci-local
[ -d "$work/tree/.git" ] || git clone --quiet --no-checkout --shared . "$work/tree"
rm -f "$work/tree/.git/objects/info/alternates"
git -C "$work/tree" fetch --quiet --depth=1 "file://$PWD" "$commit"
git -C "$work/tree" checkout --quiet --force --detach "$commit"
mkdir -p "$work/home" "$work/cargo"

status=0
docker run --rm --init --network host --cpus "${CPUS:-16}" --memory "${MEMORY:-24g}" --memory-swap "${MEMORY:-24g}" \
    --volume "$work/tree:$work/tree" --workdir "$work/tree" --volume "$work/home:/github/home" \
    --volume "$work/cargo:/cargo" --tmpfs /tmp:exec,size=12g \
    --env HOME=/github/home --env CARGO_HOME=/cargo --env CARGO_INCREMENTAL=0 --env RUST_BACKTRACE=1 \
    --env CI=true --env GITHUB_ACTIONS=true --env SATEX_REQUIRE_TEX=1 --env RUST_TEST_THREADS="${THREADS:-14}" --env SATEX_ALL_TESTS="$all" \
    --env OWNER="$(id -u):$(id -g)" satex-ci-local bash -euo pipefail -c '
        # root here as on CI; the files go back to their owner
        trap "chown -R $OWNER . /github/home /cargo" EXIT
        git config --global --add safe.directory "$PWD"
        kpsewhich latex.ltx
        cargo build --locked --profile ci -p satex-analyzer -p satex-docs --bin satex --bin satex-doc
        cargo test --locked --profile ci --workspace --no-run --test it --lib --bins --test library --test apart --test pages --message-format=json |
            jq -r "select(.profile.test == true and .executable != null) | \"\(if .target.name == \"it\" then \"test\" else \"lib\" end) \(.executable)\"" > target/bins.txt
        export IT_BIN=$(awk "/^test/ { print \$2 }" target/bins.txt) LIB_BINS=$PWD/target/ci/lib-bins
        rm -rf "$LIB_BINS" && mkdir -p "$LIB_BINS" && awk "/^lib/ { print \$2 }" target/bins.txt | xargs cp -t "$LIB_BINS"
        mkdir -p target/ci/tmp
        "$IT_BIN" --exact warm::the_suite_s_kernels_build > /dev/null
        failed=0
        scripts/ci-test.sh lib || failed=1
        target/ci/satex-doc --check || failed=1
        python3 scripts/feature-coverage.py target/ci/satex || failed=1
        # beside the tests, which wait for nothing of it
        python3 doc/site/build.py --satex target/ci/satex --listings-only --work target/site-work --out target/site > target/listings.log 2>&1 & listings=$!
        scripts/ci-test.sh 1/1 || failed=1
        wait $listings || { failed=1; tail -40 target/listings.log; }
        exit $failed' || status=$?
[ $status = 0 ] || { echo "ci-local: $(git rev-parse --short "$commit") would fail on CI, logs in $work/tree/target" >&2; exit $status; }
mkdir -p "$passed"
date +%F > "$passed/$content"
echo "ci-local: $(git rev-parse --short "$commit") passed"
