#!/bin/bash
# mini.sh <tag> <n ...> : the searcher alone on some desk questions (3 at a
# time), as run.sh plays them, then reach.sh over them.
#   env DOOR (http://127.0.0.1:28899/mcp)
set -u
D=$(cd "$(dirname "$0")" && pwd); G=$(dirname "$D")
TAG=${1:?tag}; shift
export DOOR=${DOOR:-http://127.0.0.1:28899/mcp}
export ASKER="the person asking, who works from this whole collection of mail (it is no one person's mailbox)"
printf 'desk:%s\n' "$@" | xargs -P 3 -I{} bash "$G/play-claude.sh" "$TAG" {} > "$G/runs/$TAG.log" 2>&1
bash "$D/reach.sh" "$TAG" $(printf 'desk-q%s ' "$@") | tee "$G/runs/$TAG.reach"
