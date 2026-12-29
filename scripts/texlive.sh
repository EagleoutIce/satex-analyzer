# Sourced by scripts/t.sh and scripts/ci-test.sh. tests/texlive.yaml gives the TeX Live the suite runs against and the tests
# that do not apply to it. TEXLIVE=<year> takes that year's installation from it, TEXLIVE=<dir> an installation directory
# (holding bin/<platform> and texmf-dist), and without it the TeX Live on PATH is used.

# A run of the suite changes no tree that satex reads: a font that TeX makes on its way goes to a folder of its own, as a
# file that comes to a tree is a change, after which satex rightly reads anew what a test expects it to keep.
texlive_use() {
    export VARTEXFONTS=${VARTEXFONTS:-$PWD/target/scratch/varfonts}
    mkdir -p "$VARTEXFONTS"
    # nor does a tree appear: the user's own is there from the first run of a new machine
    local own
    own=$([[ -z "${CI-}" ]] || kpsewhich -var-value=TEXMFVAR 2>/dev/null || true)
    [[ -z "$own" ]] || mkdir -p "$own" 2>/dev/null || true
    [[ -n "${TEXLIVE-}" ]] || return 0
    local root=$TEXLIVE
    if [[ "$root" =~ ^[0-9]{4}$ ]]; then
        root=$(sed -n "/^installs:/,/^[^ #]/s/^  $TEXLIVE: *\(.*\)$/\1/p" tests/texlive.yaml | head -1)
        [[ -n "$root" ]] || { echo "TEXLIVE=$TEXLIVE: tests/texlive.yaml lists no such installation" >&2; return 1; }
        root=${root/#\~/$HOME}
    fi
    local bin
    bin=$(ls -d "$root"/bin/*/ 2>/dev/null | head -1)
    [[ -x "${bin}kpsewhich" ]] || { echo "TEXLIVE=$TEXLIVE: no kpsewhich in $root/bin/*/" >&2; return 1; }
    export PATH="$(cd "$bin" && pwd):$PATH"
}

# The year of the TeX Live on PATH (from `tex --version`), empty without one.
texlive_year() {
    tex --version 2>/dev/null | sed -n 's/.*TeX Live \([0-9]\{4\}\).*/\1/p' | head -1
}

# The tests that do not apply to TeX Live year $1, as `test<TAB>why` lines; fails on an entry
# without a why.
texlive_skips() {
    local year=$1
    [[ -n "$year" ]] || return 0
    awk -v year="$year" '
        /^skip:/ { on = 1; next }
        on && /^[^ #]/ { on = 0 }
        on && /^ *- *\{/ {
            t = $0; sub(/.*test: */, "", t); sub(/[, }].*/, "", t)
            b = $0; sub(/.*before: */, "", b); sub(/[^0-9].*/, "", b)
            w = $0; if (w !~ /why: *"/) { print "tests/texlive.yaml: " t " has no why" > "/dev/stderr"; bad = 1; next }
            sub(/.*why: *"/, "", w); sub(/" *\} *$/, "", w)
            if (year + 0 < b + 0) printf "%s\t%s\n", t, w
        }
        END { exit bad }
    ' tests/texlive.yaml
}
