#!/usr/bin/env bash
# Installs satex from its packages alone, as `cargo install satex-analyzer` does on another machine, and runs it:
# a file a crate reads outside its folder, or a feature a package lost, shows here and not after the release.
# Run scripts/pack-crates.sh first. The packages take the place of crates.io's.
set -euo pipefail
cd "$(dirname "$0")/.."
target=$(cargo metadata --format-version 1 --no-deps --offline | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')
out="$target/check-install"
rm -rf "$out" && mkdir -p "$out/crates"
cargo package --workspace --exclude satex-docs --exclude satex-oracle --locked --allow-dirty --no-verify --target-dir "$out"
patches=()
for package in "$out"/package/satex-*.crate; do
    tar -xzf "$package" -C "$out/crates"
    folder="$out/crates/$(basename "$package" .crate)"
    name=$(sed -n 's/^name = "\(satex-[a-z]*\)"/\1/p' "$folder/Cargo.toml" | head -1)
    [ "$name" = satex-analyzer ] && program="$folder" || patches+=(--config "patch.crates-io.$name.path=\"$folder\"")
done
# Cargo takes a package below the repository for a member of its workspace.
printf '\n[workspace]\n' >> "$program/Cargo.toml"
cd "$out"
cargo install --path "$program" --root "$out/root" --target-dir "$out/build" --profile "${PROFILE:-dev}" "${patches[@]}"
satex="$out/root/bin/satex"
version=$("$satex" --version | head -1)
echo "$version"
printf '%s\n' '\documentclass{article}' '\begin{document}' 'See \ref{nowhere}.' '\end{document}' > a.tex
SATEX_CACHE="$out/cache" "$satex" lint a.tex --format json > a.json || true
grep -q '"code"' a.json || { echo "the installed satex reports nothing" >&2; exit 1; }
[ "$("$satex" lint --rules --format json | grep -o '"code"' | wc -l)" -gt 100 ] || { echo "the installed satex has no rules" >&2; exit 1; }
for command in lsp gui new compile query completions; do "$satex" "$command" --help > /dev/null; done
if [ -f "$OLDPWD/gui-pages.zip" ]; then
    grep -q "$(unzip -Z1 "$OLDPWD/gui-pages.zip" | head -1)" "$satex" || { echo "the installed satex has no gui pages" >&2; exit 1; }
fi
