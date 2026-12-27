#!/usr/bin/env bash
# Puts `satex` on PATH for the GitHub Action: a given binary, or a release download verified against SHA256SUMS.
# Without a tag as ref (a commit, `v1`, a branch) the release is the one the action's Cargo.toml names.
# Inputs by environment: SATEX_VERSION (tag, `latest` or empty), SATEX_BINARY, ACTION_REF, RUNNER_OS, RUNNER_ARCH.
set -euo pipefail
repo=EagleoutIce/satex-analyzer
bindir="${RUNNER_TEMP:-$PWD}/satex-bin"
mkdir -p "$bindir"

if [ -n "${SATEX_BINARY:-}" ]; then
  # every later step calls it `satex`, whatever the given file is named
  case "$SATEX_BINARY" in *.exe) name=satex.exe ;; *) name=satex ;; esac
  cp "$SATEX_BINARY" "$bindir/$name"
else
  version="${SATEX_VERSION:-}"
  if [ -z "$version" ] || [ "$version" = action ]; then
    case "${ACTION_REF:-}" in
      v[0-9]*.[0-9]*.[0-9]*) version="$ACTION_REF" ;;
      *) version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$(dirname "$0")/../../Cargo.toml" | head -n1)
         [ -n "$version" ] || { echo "::error::no version in the action's Cargo.toml: set the version input"; exit 1; } ;;
    esac
  fi
  if [ "$version" = latest ]; then
    version=$(curl -fsSLI --retry 3 --retry-all-errors -o /dev/null -w '%{url_effective}' "https://github.com/$repo/releases/latest")
    version="${version##*/}"
  fi
  case "$version" in v*) ;; *) version="v$version" ;; esac
  case "$RUNNER_OS-$RUNNER_ARCH" in
    Linux-X64) target=x86_64-unknown-linux-gnu ext=tar.gz ;;
    Linux-ARM64) target=aarch64-unknown-linux-gnu ext=tar.gz ;;
    macOS-X64) target=x86_64-apple-darwin ext=tar.gz ;;
    macOS-ARM64) target=aarch64-apple-darwin ext=tar.gz ;;
    Windows-X64) target=x86_64-pc-windows-msvc ext=zip ;;
    *) echo "::error::no satex release for $RUNNER_OS $RUNNER_ARCH"; exit 1 ;;
  esac
  asset="satex-${version#v}-$target.$ext"
  base="https://github.com/$repo/releases/download/$version"
  work=$(mktemp -d)
  curl -fsSL --retry 3 --retry-all-errors -o "$work/SHA256SUMS" "$base/SHA256SUMS" ||
    { echo "::error::no SHA256SUMS for $version: nothing is installed unverified"; exit 1; }
  want=$(awk -v f="$asset" '$2 == f || $2 == "*" f { print $1 }' "$work/SHA256SUMS")
  [ -n "$want" ] || { echo "::error::$asset is not in SHA256SUMS"; exit 1; }
  # The runner's tool cache keeps the binary (self-hosted runners, a second use in one job), under the checksum of the
  # archive it came from: a release built again has another and is downloaded again.
  kept="${RUNNER_TOOL_CACHE:+$RUNNER_TOOL_CACHE/satex/$want}"
  if [ -n "$kept" ] && [ -f "$kept/complete" ]; then
    cp "$kept"/satex* "$bindir/"
    echo "satex $version: reused from the runner's tool cache"
  else
  curl -fsSL --retry 3 --retry-all-errors -o "$work/$asset" "$base/$asset"
  if command -v sha256sum >/dev/null; then got=$(sha256sum "$work/$asset" | cut -d' ' -f1); else got=$(shasum -a 256 "$work/$asset" | cut -d' ' -f1); fi
  [ "$got" = "$want" ] || { echo "::error::checksum mismatch for $asset"; exit 1; }
  if [ "$ext" = zip ]; then
    powershell -NoProfile -Command "Expand-Archive -Force -Path '$(cygpath -w "$work/$asset")' -DestinationPath '$(cygpath -w "$work/x")'"
  else
    mkdir "$work/x" && tar -xzf "$work/$asset" -C "$work/x"
  fi
  cp "$(find "$work/x" -type f \( -name satex -o -name satex.exe \) | head -n1)" "$bindir/"
  if [ -n "$kept" ]; then mkdir -p "$kept" && cp "$bindir"/satex* "$kept/" && touch "$kept/complete"; fi
  fi
  echo "version=$version" >> "${GITHUB_OUTPUT:-/dev/null}"
fi
chmod +x "$bindir"/satex* 2>/dev/null || true
echo "$bindir" >> "$GITHUB_PATH"
