#!/bin/sh
# Records doc/demo.tape with the given satex into doc/demo.gif, in a folder that names nobody.
# Needs vhs, ffmpeg, gifsicle and Vim with https://github.com/yegappan/lsp (SATEX_LSP_PLUGIN).
set -eu
[ $# -eq 1 ] || { echo "Usage: $0 <path to the satex binary>" >&2; exit 1; }
root=$(cd "$(dirname "$0")/.." && pwd)
satex=$(realpath "$1")
export SATEX_LSP_PLUGIN="${SATEX_LSP_PLUGIN:-$HOME/.vim/pack/downloads/opt/lsp}"
export SATEX_DEMO="${SATEX_DEMO:-/tmp/satex-demo}"
export SATEX_BIN="$SATEX_DEMO/bin"
unset SATEX_CACHE XDG_CACHE_HOME XDG_CONFIG_HOME
mkdir "$SATEX_DEMO"
trap 'rm -rf "$SATEX_DEMO"' EXIT
mkdir -p "$SATEX_BIN" "$SATEX_DEMO/doc/demo" "$SATEX_DEMO/.config/satex"
# else the first run stops to ask whether to fill the caches in the background
printf 'cache:\n  background: "no"\n' > "$SATEX_DEMO/.config/satex/satex.yaml"
cp "$satex" "$SATEX_BIN/satex"
cp -r "$root/samples" "$SATEX_DEMO/samples"
cp "$root/doc/demo/vimrc" "$SATEX_DEMO/doc/demo/vimrc"
(cd "$SATEX_DEMO" && vhs "$root/doc/demo.tape")
# demo.txt is the text of every screen: nothing on them may name who recorded, and they show this version
screens="$SATEX_DEMO/doc/demo.txt"
if grep -E '(/home/|/Users/|[A-Za-z]:\\+Users\\+)[A-Za-z0-9_.-]+[/\\]' "$screens" >&2; then
    echo "the recording names a home folder; doc/demo.gif is unchanged" >&2
    exit 1
fi
version=$(sed -n 's/^version = "\([^"]*\)"/\1/p' "$root/Cargo.toml" | head -1)
if ! grep -qF "satex $version (" "$screens"; then
    echo "the recording does not show satex $version; doc/demo.gif is unchanged" >&2
    exit 1
fi
ffmpeg -loglevel error -i "$SATEX_DEMO/doc/demo.gif" -vf "fps=20,scale=1000:-1:flags=lanczos,split[a][b];\
[a]palettegen=max_colors=48:stats_mode=diff[p];[b][p]paletteuse=dither=none:diff_mode=rectangle" "$SATEX_DEMO/small.gif"
gifsicle -O3 --lossy=150 --colors 35 "$SATEX_DEMO/small.gif" -o "$root/doc/demo.gif"
