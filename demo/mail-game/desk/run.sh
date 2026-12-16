#!/bin/bash
# Play the desk's 24 questions on the door: the ceiling twice (the key's
# emails only, <tag>-o1 and <tag>-o2) and the pipeline (the searcher <tag>,
# then the team <tag>-team), as the mail game's runs were played.
#   usage: run.sh <tag>      env DOOR (http://127.0.0.1:28899/mcp), PER (4000)
set -u
D=$(cd "$(dirname "$0")" && pwd); G=$(dirname "$D")
TAG=${1:?tag}
export DOOR=${DOOR:-http://127.0.0.1:28899/mcp} PER=${PER:-4000}
export ASKER="the person asking, who works from this whole collection of mail (it is no one person's mailbox)"
# The questions in order, where the game's scripts look for a box's keys.
for n in $(seq 1 24); do cat "$D/questions-$n.tsv"; done > "$D/questions.tsv"
[ "$(wc -l < "$D/questions.tsv")" -eq 24 ] || { echo "questions.tsv has $(wc -l < "$D/questions.tsv") lines, not 24"; exit 2; }
ln -sfn ../questions.tsv "$D/keys/questions.tsv"
ln -sfn ../desk/keys "$G/keys/desk"
qs=(); ps=(); for n in $(seq 1 24); do qs+=("desk-q$n"); ps+=("desk:$n"); done
JOBS=4 bash "$G/team/oracle.sh" "$TAG-o1" "${qs[@]}" > "$G/runs/$TAG-o1.log" 2>&1 &
JOBS=4 bash "$G/team/oracle.sh" "$TAG-o2" "${qs[@]}" > "$G/runs/$TAG-o2.log" 2>&1 &
printf '%s\n' "${ps[@]}" | xargs -P 3 -I{} bash "$G/play-claude.sh" "$TAG" {} > "$G/runs/$TAG.log" 2>&1
bash "$G/team/team.sh" "$TAG" 6 > "$G/runs/$TAG-team.log" 2>&1
wait
for r in "$TAG-o1" "$TAG-o2" "$TAG" "$TAG-team"; do
  # The searcher's summary carries no cost; its stream's result line does
  # (h11 printed 0 for a $2.07 run).
  if [ "$r" = "$TAG" ]; then
    cost=$(cat "$G/runs/$r"/*/stream.jsonl 2>/dev/null | jq -s '[.[] | select(.type=="result") | (.total_cost_usd // 0)] | add')
  else
    cost=$(cat "$G/runs/$r"/*/summary.jsonl 2>/dev/null | jq -s '[.[] | (.cost // 0)] | add')
  fi
  printf '%s %s answers, cost %s\n' "$r" "$(ls "$G/runs/$r"/*/summary.jsonl 2>/dev/null | wc -l)" "$cost"
done
