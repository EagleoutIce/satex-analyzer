#!/bin/sh
# Fetches gui-pages.zip, the pages `satex gui` serves (scripts/pack-gui.py), for the checked-out commit:
# the Pages workflow packs them from the site it builds. Takes those of the newest commit it ran for
# (a later one changed nothing of the site). That run is over: a tag needs its green check (doc/releasing.md), and a dry
# run starts after it. Needs gh, GH_TOKEN, the history.
# The pages go into released binaries: only a push's or a dispatch's run on main counts, never a pull request's.
set -eu
for sha in $(git rev-list -n 50 HEAD); do
    runs=$(gh run list --workflow pages.yml --commit "$sha" --branch main --json databaseId,event \
        -q '.[] | select(.event == "push" or .event == "workflow_dispatch") | .databaseId')
    [ -n "$runs" ] || continue
    for id in $runs; do
        if gh run download "$id" --name gui-pages --dir .; then
            touch crates/cli/build.rs # it watches the pack only once there is one
            echo "gui-pages.zip of $sha, Pages run $id"
            exit 0
        fi
    done
    break
done
echo "no gui-pages artifact for $(git rev-parse HEAD): is its Pages run over?" >&2
exit 1
