#!/bin/sh
# Fetches gui-pages.zip, the pages `satex gui` serves (scripts/pack-gui.py), for the checked-out commit:
# the Pages workflow packs them from the site it builds. Takes those of the newest commit it ran for
# (a later one changed nothing of the site), waiting for a run under way. Needs gh, GH_TOKEN, the history.
# The pages go into released binaries: only a push's or a dispatch's run on main counts, never a pull request's.
set -eu
for _ in $(seq 180); do
    waiting=
    for sha in $(git rev-list -n 50 HEAD); do
        runs=$(gh run list --workflow pages.yml --commit "$sha" --branch main --json databaseId,status,event \
            -q '.[] | select(.event == "push" or .event == "workflow_dispatch") | "\(.databaseId) \(.status)"')
        [ -n "$runs" ] || continue
        for id in $(echo "$runs" | cut -d' ' -f1); do
            if gh run download "$id" --name gui-pages --dir . 2> /dev/null; then
                touch crates/cli/build.rs # it watches the pack only once there is one
                echo "gui-pages.zip of $sha, Pages run $id"
                exit 0
            fi
        done
        waiting=$(echo "$runs" | grep -v ' completed$' || true)
        break
    done
    [ -n "$waiting" ] || break
    echo "waiting for the Pages run ${waiting% *} on $sha"
    sleep 30
done
echo "no gui-pages artifact for $(git rev-parse HEAD): start it with gh workflow run pages.yml --ref main" >&2
exit 1
