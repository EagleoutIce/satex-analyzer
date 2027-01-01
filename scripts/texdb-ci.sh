#!/usr/bin/env bash
# The steps of .github/workflows/texdb.yml.
set -euo pipefail

# The final image of each year, pinned. The newest has its documentation too and is brought up to date by tlmgr.
declare -A IMAGE=(
  [2019]=88a8fa8c322df335db5415f93bb465bad9c245c6bcfba363ac05cdbb2ee7b4d9
  [2020]=459279d78b965497881c44270ca0f3cc904c70bdcc0555ff7ef4698d9c03196d
  [2021]=95d7ad012652e534d1b5e9fb6394bf86ecae14412c19e5743afcf6262d8cff5f
  [2022]=f8890035b91886f7f1e4db113a51e2253af9cc8ed7ff5d586961f7ce69be1d38
  [2023]=2cfb95b6389a7a7c7912f8b9f834950fe9389437d2f24eb899fe48ecbe0b51a9
  [2024]=01213ad4d19f38646e6d82dc680075f2bf0892af26cd96d950a9b15c0e43ec00
  [2025]=3d914d7a71f700f1f77a6f4a4b357f05254218befd0e2c3fed14e872475f63c5
  [2026]=0b9c6d2f9404b0fb33dee279f44516bed5bafe1065c1f88257771c669b89854e
)
YEARS=($(printf '%s\n' "${!IMAGE[@]}" | sort))
NEWEST=${YEARS[-1]}

RUNS=(texmf-dist/tex texmf-dist/bibtex texmf-dist/makeindex texmf-dist/fonts texmf-dist/web2c texmf-dist/ls-R texmf-var
  texmf-dist/scripts tlpkg/texlive.tlpdb release-texlive.txt bin)

# tree YEAR NETWORK COMMANDS: a tar of what satex reads of a year's image, after COMMANDS in it
tree() {
  local image="texlive/texlive@sha256:${IMAGE[$1]}"
  sudo rm -rf /usr/share/dotnet /usr/local/lib/android /opt/ghc /opt/hostedtoolcache/CodeQL # room for the image
  docker run --rm --network "$2" "$image" \
    sh -c "cd /usr/local/texlive/*/ && { $3; } >&2; tar -cf - ${RUNS[*]} $4"
  docker image rm "$image" >&2
}

last_pack() { python3 scripts/texdb.py latest --repo "$GH_REPO" --or doc/site/texdb --to last; }

package_lists() {
  python3 scripts/texdb.py lists --repo "$GH_REPO" --years "$(IFS=,; echo "${YEARS[*]}")" --to out/lists
}

# the package list of the release in tree, without what tells of its image
tree_list() { target/release/satex query package-list -f tree/tlpkg/texlive.tlpdb | gzip -n; }

last_records() {
  python3 scripts/texdb.py latest --repo "$GH_REPO" --name texdb-records --to records
  [ ! -d records ] || tar --zstd -xf records/records.tar.zst -C out
  rm -rf records
}

# The tree of a release that is out never changes: one job makes it from the image, the runs after take what it kept.
# Its name has the image's digest, so that another image makes another.
kept_tree() { echo "texdb-tree-$1-${IMAGE[$1]:0:12}"; }

# an artifact keeps no mode
# built from this commit's sources, as its key says, whatever day the archive gives it
[ ! -f target/release/satex ] || { chmod +x target/release/satex; touch target/release/satex; }

case "${1:-}" in
news)
  last_pack
  full=()
  [ "$FULL" != true ] || full=(--full)
  [ -z "${MINUTES:-}" ] || full+=(--minutes "$MINUTES")
  sources=$(git rev-parse HEAD:src HEAD:crates | tr -d '\n')
  python3 scripts/texdb.py news --pack last --out news --years "$(IFS=,; echo "${YEARS[*]}")" --sources "$sources" \
    "${full[@]}" --for 12600 |
    tee -a "$GITHUB_OUTPUT"
  echo "newest=$NEWEST" >> "$GITHUB_OUTPUT"
  ;;
newest)
  # (mirror.ctan.org names another mirror each time)
  update='for n in 1 2 3; do tlmgr update --self --all && break; [ $n != 3 ] || echo "::warning::the release stays as its image has it"; done'
  sudo apt-get -o Acquire::Retries=5 install -y -qq poppler-utils
  mkdir -p out/lists tree
  last_records
  tree "$NEWEST" bridge "$update" "texmf-dist/doc texmf-dist/source" | tar -xf - -C tree
  tree_list > "out/lists/$NEWEST.gz"
  python3 scripts/texwords.py --tree "$NEWEST=tree" --lists out/lists --out out --jobs 4
  # the tree's list goes on with what was made of it: a fetched one may be older
  tar --zstd -cf part.tar.zst -C out "manuals-$NEWEST.json.gz" "lists/$NEWEST.gz"
  # satex reads no manual, but documented sources and examples
  find tree/texmf-dist/doc -type f ! \( -iname 'readme*' -o -name '*.dtx' -o -name '*.tex' \) -delete
  tar -cf - -C tree . | zstd -T0 -3 -q -o tree.tar.zst
  ;;
before)
  mkdir -p out tree
  [ "$AGAIN" = true ] || last_records
  cp news/*.json.gz out/
  if [ -f tree.tar.zst ]; then
    tar --zstd -xf tree.tar.zst -C tree && rm tree.tar.zst
  else
    # neither is needed: without them all comes from where it is
    python3 scripts/texdb.py latest --repo "$GH_REPO" --name "$(kept_tree "$YEAR")" --to kept || rm -rf kept
    if [ -f kept/tree.tar.zst ]; then
      tar --zstd -xf kept/tree.tar.zst -C tree
    else
      tree "$YEAR" none true "" | tar -xf - -C tree
      mkdir -p keep && tar -cf - -C tree . | zstd -T0 -3 -q -o keep/tree.tar.zst
      echo "tree=$(kept_tree "$YEAR")" >> "$GITHUB_OUTPUT"
    fi
    rm -rf kept
  fi
  if [[ "${SHARD:-}" = ctan-* ]]; then
    python3 scripts/texdb.py latest --repo "$GH_REPO" --name texdb-archives --to out/archives || rm -rf out/archives
  fi
  package_lists
  # the tree's own list is the one of what runs
  tree_list > "out/lists/$YEAR.gz"
  touch begun
  ;;
collect)
  status=0
  python3 scripts/texdb.py job "$JOB" --newest "$NEWEST" --out out --tree "$YEAR=tree" || status=$?
  (cd out && find . -path ./cache -prune -o -type f \( -name '*.gz' -o -name '*.json' \) -newer ../begun -print0) > made
  tar --zstd -cf part.tar.zst -C out --null -T made
  exit "$status"
  ;;
join)
  mkdir -p out
  last_records
  package_lists # every release, whichever jobs ran; the list of a tree that was run goes before it
  for part in parts/*/part.tar.zst; do
    [ ! -f "$part" ] || tar --zstd -xf "$part" -C out
  done
  [ ! -d news ] || cp news/*.json.gz out/ # none where this run only packs: the records have the last
  tar --zstd -cf records.tar.zst -C out .
  ;;
pack)
  last_pack
  python3 scripts/texdb.py pack --out out --to pack --last last
  ;;
check) python3 scripts/texdb.py check pack --was last ;;
verdicts)
  [ -f tree.tar.zst ] || { echo "no release with engines in this run: verdicts not compared"; exit 0; }
  mkdir -p tree && tar --zstd -xf tree.tar.zst -C tree
  PATH="$(echo "$PWD"/tree/bin/*/):$PATH" timeout 150 python3 scripts/verdicts.py pack --seconds 90
  ;;
*) echo "usage: texdb-ci.sh news|newest|before|collect|join|pack|check|verdicts" >&2; exit 2 ;;
esac
