#!/usr/bin/env bash
# The steps of .github/workflows/tlver.yml. The release $TAG (`tlver-<extractor>`) holds:
#   tlver-base.tlp, tlver-base.tlp.sha256   what `satex cache tlver fetch` downloads
#   tlver-base.ids                          a heading and `YEAR DIGEST` of each image the pack was made from
# The release `tlpdb` holds `tlpdb-YEAR.gz`, each year's package list, which the site build reads.
# Each release is run in $PARTS parts side by side. What a run found is kept as its artifact `tlver-base` and the next run
# goes on from there, also where it published nothing.
# DRY=1 prints what `publish` would upload.
set -euo pipefail
PARTS=3

# a release means its final state: the frozen tree of a year, not a snapshot of its spring
images() {
  for y in 2019 2020 2021 2022 2023 2024 2025; do echo "$y texlive/texlive:TL$y-historic"; done
  # the current year: when `latest` moves on to 2027, 2026 becomes a historic image above
  echo "2026 texlive/texlive:latest"
}

case "${1:-}" in
releases)
  images | awk '{ print ($2 ~ /:latest$/) ? "latest" : $1 }' | sed 's/.*/"&"/' | paste -sd, | sed 's/.*/[&]/'
  ;;
plan)
  tag=$(sed -n 's/^pub const EXTRACTOR: &str = "\(.*\)";/\1/p' crates/tex/src/tlver/mod.rs)
  test -n "$tag"
  # only a release that is certainly missing starts from nothing: a failed request must not rebuild everything
  published=false ids=""
  tags=$(gh api --paginate "repos/$GH_REPO/releases" --jq '.[].tag_name')
  if grep -qx "$tag" <<< "$tags"; then
    published=true
    [ "${AGAIN:-}" = true ] || ids=$(gh release download "$tag" --pattern tlver-base.ids --output -)
  fi
  lists=$(gh release view tlpdb --json assets --jq '.assets[].name' 2>/dev/null || true)
  stale="[]"
  while read -r year image; do
    # a frozen year is done once: its image is rebuilt monthly around the same tree
    listed=false
    ! grep -qx "tlpdb-$year.gz" <<< "$lists" || listed=true
    if $listed && [[ "$image" == *-historic ]] && grep -q "^$year " <<< "$ids"; then continue; fi
    digest=$(docker buildx imagetools inspect "$image" --format '{{.Manifest.Digest}}')
    if $listed && grep -qx "$year $digest" <<< "$ids"; then continue; fi
    stale=$(jq -c --arg y "$year" --arg i "${image%%:*}@$digest" --arg d "$digest" --argjson n $PARTS '. + [range(1; $n + 1) | {year: $y, image: $i, digest: $d, part: "\(.)/\($n)", key: "\($y)-\(.)"}]' <<< "$stale")
  done < <(images)
  printf 'tag=%s\npublished=%s\nstale=%s\n' "$tag" "$published" "$stale"
  ;;
base)
  chmod +x satex
  mkdir -p cache/tlver/local
  # `again` starts from nothing, also where a published pack is broken
  [ "${AGAIN:-}" != true ] || exit 0
  from=""
  if [ "$PUBLISHED" = true ]; then
    gh release download "$TAG" --pattern 'tlver-base.*' --dir published
    from=published
  fi
  # the newest run of this repository's main, never one of a fork: it began from what was published, so it holds more
  run=$(gh api "repos/$GH_REPO/actions/artifacts?name=tlver-base&per_page=30" --jq '[.artifacts[] | select(.expired | not)
    | .workflow_run | select(.head_branch == "main" and .head_repository_id == .repository_id)][0].id // empty')
  if [ -n "$run" ] && gh run download "$run" --name tlver-base --dir last; then
    # the runs of another extractor are made again
    if [ "$(cat last/tlver-base.tag 2>/dev/null || echo tlver-5)" = "$TAG" ]; then from=last; else rm -r last; fi
  fi
  [ -n "$from" ] || exit 0
  ./satex cache tlver fetch --url "$from/tlver-base.tlp" --sha256 "$(cut -d' ' -f1 "$from/tlver-base.tlp.sha256")"
  ;;
tree)
  docker pull -q "$IMAGE"
  mkdir -p tree
  docker run --rm --network none "$IMAGE" sh -c \
    'cd /usr/local/texlive/*/ && tar -cf - texmf-dist/tex texmf-dist/bibtex texmf-dist/makeindex texmf-dist/fonts/tfm texmf-dist/web2c tlpkg/texlive.tlpdb release-texlive.txt bin/*/pdftex bin/*/xetex bin/*/luatex' \
    | tar -x -C tree
  mkdir -p cache/tlver/local
  ./satex query package-list -f tree/tlpkg/texlive.tlpdb | gzip -n9 > "cache/tlver/local/tlpdb-$YEAR.gz"
  docker image rm "$IMAGE" > /dev/null
  ;;
extract)
  # stopped before the job's own limit: what ran is published, and without its `id` the release goes on in the next run
  again=--unseen
  [ "${AGAIN:-}" != true ] || again=
  status=0
  timeout -s INT "${MINUTES:-320}m" ./satex cache tlver extract tree --id "$DIGEST" --part "$PART" --jobs 4 --timeout 120 $again || status=$?
  case $status in
  0) echo "$YEAR $DIGEST" > cache/tlver/local/id ;;
  124) echo "stopped by the clock, the next run goes on" ;;
  *) exit "$status" ;;
  esac
  ;;
pack)
  ids=$(cat last/tlver-base.ids 2>/dev/null || cat published/tlver-base.ids 2>/dev/null || true)
  # a part whose machine was lost left no layer, or one without the files of its end: what `base` took stays
  mkdir -p layers
  find layers -name 'tlpdb-*.gz' -exec cp {} . \;
  find layers -name '*.shard' -exec cp {} cache/tlver/local/ \;
  # `blobs.KERNEL.tlb` of each part: what its runs under that kernel found
  find layers -name 'blobs.*.tlb' | while read -r blobs; do
    cp "$blobs" "cache/tlver/local/$(basename "$(dirname "$blobs")").$(basename "$blobs" | cut -d. -f2-)"
  done
  # a release is done when each of its parts ran to its end
  for year in $(cat layers/layer-*/id 2>/dev/null | cut -d' ' -f1 | sort | uniq -c | awk -v n=$PARTS '$1 == n { print $2 }'); do
    ids=$(grep -v "^$year " <<< "$ids" || true; cat layers/layer-"$year"-*/id | sort -u)
  done
  # the heading stands also before the first image is done: GitHub takes no empty file
  { echo "# year and image of each finished release"; sort <<< "$ids" | sed '/^$/d; /^#/d'; } > tlver-base.ids
  ./satex cache tlver build
  ./satex cache tlver pack tlver-base.tlp
  echo "${TAG:-}" > tlver-base.tag
  sha256sum tlver-base.tlp | cut -d' ' -f1 > tlver-base.tlp.sha256
  ./satex cache tlver report
  ;;
publish)
  run() { if [ -n "${DRY:-}" ]; then echo "would run: $*"; else "$@"; fi; }
  same() { cmp -s "published/$1" "$1"; }
  test -s tlver-base.tlp || { echo "no release was extracted"; exit 1; }
  if [ "$PUBLISHED" != true ]; then
    run gh release create "$TAG" tlver-base.tlp tlver-base.tlp.sha256 tlver-base.ids --latest=false \
      --title "TeX Live version database ($TAG)" \
      --notes "What each TeX Live release since 2019 ships. \`satex cache tlver fetch\` downloads it. Not a release of satex itself."
  elif ! same tlver-base.tlp.sha256; then
    # the names of the images last: an upload that stops half way is made again
    run gh release upload "$TAG" tlver-base.tlp tlver-base.tlp.sha256 --clobber
    run gh release upload "$TAG" tlver-base.ids --clobber
  elif ! same tlver-base.ids; then
    run gh release upload "$TAG" tlver-base.ids --clobber
    echo "new images, the same facts: the pack stays"
  else
    echo "nothing changed"
  fi
  mkdir -p published
  gh release view tlpdb >/dev/null 2>&1 || run gh release create tlpdb --latest=false \
    --title "TeX Live package lists" --notes "The package list of each TeX Live release, read by the site build. Not a release of satex itself."
  for list in tlpdb-*.gz; do
    [ -e "$list" ] || continue
    gh release download tlpdb --pattern "$list" --dir published --clobber 2>/dev/null || true
    same "$list" || run gh release upload tlpdb "$list" --clobber
  done
  ;;
*) echo "usage: tlver-ci.sh plan|base|tree|extract|pack|publish" >&2; exit 2 ;;
esac
