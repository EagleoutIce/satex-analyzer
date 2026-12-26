#!/usr/bin/env bash
# Clippy for Windows, macOS and the playground's wasm on any machine: code one system alone compiles is seen before CI does.
#   scripts/lint-cross.sh [target...]     default: x86_64-pc-windows-gnu aarch64-apple-darwin wasm32-unknown-emscripten
# A lint links nothing, so a stand-in C compiler that writes empty objects does for the bundled C libraries.
# Targets rustup does not have are left out with a note (`rustup target add <target>`).
set -euo pipefail
cd "$(dirname "$0")/.."
command -v rustup >/dev/null || { echo "lint-cross: no rustup, skipped"; exit 0; }
tools=$(dirname "$(rustup which rustc)")
dir=${LINT_CROSS_DIR:-${CARGO_TARGET_DIR:-$PWD/target}/lint-cross}
mkdir -p "$dir/cc"
cat > "$dir/cc/cc" <<'CC'
#!/bin/sh
# asked what it is (`-E file`), the real compiler answers; asked to compile, an empty object
out= prev= last=
for a in "$@"; do [ "$prev" = -o ] && out=$a; prev=$a; last=$a; done
for a in "$@"; do [ "$a" = -E ] && exec cc -E "$last"; done
[ -n "$out" ] && : > "$out"
exit 0
CC
cat > "$dir/cc/ar" <<'AR'
#!/bin/sh
for a in "$@"; do case $a in *.a | *.lib) : > "$a" ;; esac; done
AR
chmod +x "$dir/cc/cc" "$dir/cc/ar"
[ $# -gt 0 ] || set -- x86_64-pc-windows-gnu aarch64-apple-darwin wasm32-unknown-emscripten
have=$(rustup target list --installed) jobs=()
for target in "$@"; do
    grep -qx "$target" <<<"$have" || { echo "lint-cross: $target is not installed, skipped"; continue; }
    v=${target//-/_}
    # of wasm only the program is built
    what=(--workspace --all-targets --all-features); [ $target != wasm32-unknown-emscripten ] || what=(--bin satex)
    env PATH="$tools:$PATH" RUSTC_WRAPPER= SDKROOT=/nonexistent CARGO_TARGET_DIR="$dir/$target" \
        "CC_$v=$dir/cc/cc" "CXX_$v=$dir/cc/cc" "AR_$v=$dir/cc/ar" "RANLIB_$v=true" \
        cargo clippy --locked "${what[@]}" --target "$target" -- -D warnings >"$dir/$target.log" 2>&1 &
    jobs+=("$!:$target")
done
rc=0
for job in "${jobs[@]}"; do
    wait "${job%%:*}" && echo "ok   ${job#*:}" || { rc=1; echo "FAIL ${job#*:}"; grep -E '^error' -A8 "$dir/${job#*:}.log" | head -40; }
done
exit $rc
