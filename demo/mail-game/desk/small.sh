#!/bin/bash
# small.sh <tag> <n ...> : the desk pipeline on some questions, once: the
# ceiling (<tag>-o1, the key's emails only), the searcher (<tag>) and the
# team (<tag>-team), then reach.sh over the searcher. A cheaper measure than
# run.sh's 24 questions with two ceilings (h11: about $8).
#   env DOOR (http://127.0.0.1:28899/mcp), PER (4000), CEILING (1; 0 skips it),
#   REACH (1; 0 skips reach.sh, which is slow and does not predict the score),
#   SEARCH_DOOR (the searcher's door, default DOOR: a door serving it with
#   CEEK_RESULT_CHARS so no reply is set aside)
set -u
D=$(cd "$(dirname "$0")" && pwd); G=$(dirname "$D")
TAG=${1:?tag}; shift
export DOOR=${DOOR:-http://127.0.0.1:28899/mcp} PER=${PER:-4000}
[ -n "${ASKER:-}" ] || ASKER="the person asking, who works from this whole collection of mail (it is no one person's mailbox)"
export ASKER BOX=${BOX:-desk}
qs=(); for n in "$@"; do qs+=("$BOX-q$n"); done
[ "${CEILING:-1}" = 0 ] || JOBS=4 bash "$G/team/oracle.sh" "$TAG-o1" "${qs[@]}" > "$G/runs/$TAG-o1.log" 2>&1 &
printf "$BOX:%s\n" "$@" | DOOR=${SEARCH_DOOR:-$DOOR} xargs -P 3 -I{} bash "$G/play-claude.sh" "$TAG" {} > "$G/runs/$TAG.log" 2>&1
bash "$G/team/team.sh" "$TAG" 6 > "$G/runs/$TAG-team.log" 2>&1
wait
[ "${REACH:-1}" = 0 ] || bash "$D/reach.sh" "$TAG" "${qs[@]}" > "$G/runs/$TAG.reach"
for r in "$TAG-o1" "$TAG" "$TAG-team"; do
  if [ "$r" = "$TAG" ]; then
    cost=$(cat "$G/runs/$r"/*/stream.jsonl 2>/dev/null | jq -s '[.[] | select(.type=="result") | (.total_cost_usd // 0)] | add')
  else
    cost=$(cat "$G/runs/$r"/*/summary.jsonl 2>/dev/null | jq -s '[.[] | (.cost // 0)] | add')
  fi
  printf '%s %s answers, cost %s\n' "$r" "$(ls "$G/runs/$r"/*/summary.jsonl 2>/dev/null | wc -l)" "$cost"
done
