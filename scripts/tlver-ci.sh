#!/usr/bin/env bash
# The steps of .github/workflows/tlver.yml. The release $TAG (`tlver-<extractor>`) holds:
#   tlver-base.tlp, tlver-base.tlp.sha256   what `satex cache tlver fetch` downloads
#   tlver-base.ids                          `YEAR DIGEST` of each image the pack was made from
# The release `tlpdb` holds `tlpdb-YEAR.gz`, each year's package list, which the site build reads.
# DRY=1 prints what `publish` would upload.
set -euo pipefail

# a release means its final state: the frozen tree of a year, not a snapshot of its spring
images() {
  for y in 2019 2020 2021 2022 2023 2024 2025; do echo "$y texlive/texlive:TL$y-historic"; done
  # the current year: when `latest` moves on to 2027, 2026 becomes a historic image above
  echo "2026 texlive/texlive:latest"
}

case "${1:-}" in
releases)
  # for a CI matrix: ["2019",…,"latest"]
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
    stale=$(jq -c --arg y "$year" --arg i "${image%%:*}@$digest" --arg d "$digest" '. + [{year: $y, image: $i, digest: $d}]' <<< "$stale")
  done < <(images)
  printf 'tag=%s\npublished=%s\nstale=%s\n' "$tag" "$published" "$stale"
  ;;
base)
  chmod +x satex
  mkdir -p cache/tlver/local
  # `again` starts from nothing, also where a published pack is broken
  if [ "$PUBLISHED" != true ] || [ "${AGAIN:-}" = true ]; then exit 0; fi
  gh release download "$TAG" --pattern 'tlver-base.*' --dir published
  ./satex cache tlver fetch --url published/tlver-base.tlp --sha256 "$(cut -d' ' -f1 published/tlver-base.tlp.sha256)"
  ;;
tree)
  docker pull -q "$IMAGE"
  mkdir -p tree
  docker run --rm --network none "$IMAGE" sh -c \
    'cd /usr/local/texlive/*/ && tar -cf - texmf-dist/tex texmf-dist/bibtex texmf-dist/makeindex texmf-dist/fonts/tfm texmf-dist/web2c tlpkg/texlive.tlpdb release-texlive.txt bin/*/pdftex bin/*/xetex bin/*/luatex' \
    | tar -x -C tree
  mkdir -p cache/tlver/local
  gzip -n9c tree/tlpkg/texlive.tlpdb > "cache/tlver/local/tlpdb-$YEAR.gz"
  docker image rm "$IMAGE" > /dev/null
  ;;
extract)
  # stopped before the job's own limit: what ran is published, and without its `id` the release goes on in the next run
  again=--unseen
  [ "${AGAIN:-}" != true ] || again=
  status=0
  timeout -s INT 320m ./satex cache tlver extract tree --id "$DIGEST" --jobs 4 --timeout 120 $again || status=$?
  case $status in
  0) echo "$YEAR $DIGEST" > cache/tlver/local/id ;;
  124) echo "stopped by the clock, the next run goes on" ;;
  *) exit "$status" ;;
  esac
  ;;
pack)
  ids=$(cat published/tlver-base.ids 2>/dev/null || true)
  for layer in layers/layer-*/; do
    cp "$layer"/tlpdb-*.gz . 2>/dev/null || true
    cp "$layer"/*.shard cache/tlver/local/
    cp "$layer"/blobs.tlb "cache/tlver/local/$(basename "$layer").tlb"
    [ -f "$layer/id" ] || continue
    ids=$(grep -v "^$(cut -d' ' -f1 "$layer/id") " <<< "$ids" || true; cat "$layer/id")
  done
  sort <<< "$ids" | sed '/^$/d' > tlver-base.ids
  ./satex cache tlver build
  ./satex cache tlver pack tlver-base.tlp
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
