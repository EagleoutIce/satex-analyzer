# Sourced by pgo.sh and release-build.sh. REMAP: rustc flags that keep the folders a build ran in out of the binary,
# so one commit built in two places can give one binary, and a profile trained in one fits the other.
host_path() { if command -v cygpath >/dev/null; then cygpath -w "$1"; else printf %s "$1"; fi; }
REMAP=
for map in "$PWD=/satex" "${CARGO_HOME:-$HOME/.cargo}=/cargo"; do
    from=$(host_path "${map%=*}")
    # RUSTFLAGS splits at spaces
    case $from in *' '*) ;; *) REMAP="$REMAP --remap-path-prefix=$from=${map##*=}" ;; esac
done
