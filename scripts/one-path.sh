# Sourced by t.sh and test-tier.sh: every linked git worktree builds under one path, and a fresh one
# starts from what another has built.
# rustc keeps nothing of an incremental build whose folder has another name, so a copied target/
# alone would still compile satex-core from zero after the first edit. In a mount namespace (bwrap,
# no root) each worktree appears as <main checkout>/target/worktree. ONE_PATH=0 turns it off.

# one_path "$@": runs the calling script again inside the namespace. Only a linked worktree needs it.
one_path() {
    [ -f .git ] && [ -z "${SATEX_AT:-}" ] && [ "${ONE_PATH:-1}" != 0 ] && command -v bwrap >/dev/null || return 0
    # The sccache server is outside and would not find the path; a seeded target/ has the dependencies.
    local here=$PWD main at var env=(--setenv RUSTC_WRAPPER "")
    main=$(dirname "$(git rev-parse --path-format=absolute --git-common-dir)"); at=$main/target/worktree
    mkdir -p "$at"
    for var in CARGO_TARGET_DIR BUILD_LOCK; do
        [[ ${!var:-} != "$here"/* ]] || env+=(--setenv "$var" "$at${!var#"$here"}")
    done
    # BUILD_ONLY prints paths for the caller, who is outside.
    if [ -n "${BUILD_ONLY:-}" ]; then
        bwrap --dev-bind / / --bind "$here" "$at" --chdir "$at" --setenv SATEX_AT "$here" "${env[@]}" "scripts/${0##*/}" "$@" | sed "s|^$at/|$here/|"
        exit
    fi
    exec bwrap --dev-bind / / --bind "$here" "$at" --chdir "$at" --setenv SATEX_AT "$here" "${env[@]}" "scripts/${0##*/}" "$@"
}

# seed_target PROFILE: a worktree without target/PROFILE gets a copy of the one built last in another
# worktree; files of the same content get that worktree's times, by which cargo tells what is built.
seed_target() {
    local to=target/$1 from tree key
    [ -n "${SATEX_AT:-}" ] && [ -z "${CARGO_TARGET_DIR:-}" ] && [ ! -d "$to" ] || return 0
    while read -r from; do
        tree=${from%/target/*}
        [ "$tree" != "$SATEX_AT" ] || continue
        # Shared: not while that worktree builds.
        if flock -sn "$tree/target/.build.lock" sh -c 'rm -rf "$2.new" && cp -a "$1" "$2.new" && rm -f "$2.new/.one-path"' - "${from%/*}" "$to"; then
            python3 scripts/same_times.py "$tree" . && mv "$to.new" "$to"
            # The kernels its tests built, which hold for the same interpreter.
            key=$("$to/satex" --version --format json 2>/dev/null | sed -n 's/^ *"cache_key": "\(.*\)",$/\1/p')
            mkdir -p target/scratch/test-cache
            [ -z "$key" ] || find "$tree/target/scratch/test-cache" -maxdepth 1 -name "*-$key-*.postcard" -exec cp -a -t target/scratch/test-cache {} + 2>/dev/null || true
            echo "target/$1 starts from $tree" >&2
            return 0
        fi
    done < <(git worktree list --porcelain | sed -n 's/^worktree //p' | while read -r tree; do
        find "$tree/target/$1/.one-path" -printf '%T@ %p\n' 2>/dev/null || true; done | sort -rn | cut -d' ' -f2-)
}
