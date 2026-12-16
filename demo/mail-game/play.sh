#!/bin/bash
# Play game questions in sequence through a ceek door with a local model, one
# model slot per lane: run two lanes side by side to use two slots.
#   usage: play.sh <run tag> <mailbox:question ...>    e.g. play.sh g1 causholli:1 kitchen:7
# Each question writes runs/<tag>/<mailbox>-q<N>/ (the loop's summary.jsonl and
# messages) and its log; runs/<tag>/played.tsv gets one line per question:
# mailbox, question, kind, exit code (124 = the time budget ran out), seconds.
# Env: DOOR (http://127.0.0.1:28898/mcp), MODEL_URL (http://127.0.0.1:28081),
# MODEL (qwen4-35b-a3b), BUDGET seconds per question (1500), LOOP (the gather-loop).
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
TAG=${1:?run tag}; shift
DOOR=${DOOR:-http://127.0.0.1:28898/mcp}
MODEL_URL=${MODEL_URL:-http://127.0.0.1:28081}
MODEL=${MODEL:-qwen4-35b-a3b}
BUDGET=${BUDGET:-1500}
LOOP=${LOOP:-$HOME/dev/cec-congress/dev/loop/target/debug/gather-loop}
R=$HERE/runs/$TAG
mkdir -p "$R"
for item in "$@"; do
  box=${item%%:*}; q=${item#*:}
  keys=$HERE/keys/$box/questions.tsv
  [ -f "$keys" ] || { echo "$item: no keys at $keys" >&2; continue; }
  line=$(sed -n "${q}p" "$keys")
  [ -n "$line" ] || { echo "$item: no question $q in $keys" >&2; continue; }
  corpus=$(cut -f1 <<<"$line"); kind=$(cut -f2 <<<"$line")
  t0=$(date +%s)
  timeout "$BUDGET" "$LOOP" --door "$DOOR" --model-url "$MODEL_URL" --model "$MODEL" \
    --corpus "$corpus" --questions "$keys" --out "$R/$box-q$q" --only "$q" --plan --notes \
    --max-steps 20 --result-chars 12000 --context-chars 50000 > "$R/$box-q$q.log" 2>&1
  rc=$?
  printf '%s\t%s\t%s\t%s\t%s\n' "$box" "$q" "$kind" "$rc" "$(( $(date +%s) - t0 ))" >> "$R/played.tsv"
done
