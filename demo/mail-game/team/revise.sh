#!/bin/bash
# revise.sh <team-run> : a second writer pass. A fresh Haiku gets the
# writer's whole input (prompt.txt) and its answer, and writes the answer
# again: every specific in the input that bears on the question and the
# draft left out (names, dates, figures, who was told what), every "not
# found" the input contradicts dropped, nothing the input does not hold.
#
# Why (desk h14, per-item trace, 2026-12-14): of 26 required items the
# ceiling stated and the pipeline missed, 8 sat in emails the writer had in
# full; in 7 it used other sentences of the same email and left the item
# out (prompts 258-339 KB).
#
# When the writer kept its conversation (team.sh), the revision is its next
# turn (claude -p --resume), reading the input from the prompt cache; env
# REVISE_RESUME=0 makes a separate call instead.
#
# Writes runs/<team-run>-rev/<q>/: prompt.txt, result.json, summary.jsonl.
set -u
HERE=$(cd "$(dirname "$0")" && pwd); GAME=$(dirname "$HERE")
IN=${1:?team run}; export GAME IN OUT=$GAME/runs/$IN-rev
mkdir -p "$OUT"
revise_one() { # <q>
  local q=$1 d=$OUT/$1 src=$GAME/runs/$IN/$1 n=${1##*-q} box=${1%-q*} question E sid
  [ -s "$d/summary.jsonl" ] && return
  [ -s "$src/prompt.txt" ] && [ -s "$src/summary.jsonl" ] || return
  mkdir -p "$d"
  question=$(sed -n "${n}p" "$GAME/keys/$box/questions.tsv" | cut -f3-)
  # Continue the writer's conversation when it kept one (team.sh): the input
  # is then read from the prompt cache, and only this turn is new. A resumed
  # call reports the whole conversation's cost, so this turn's cost is that
  # less the writer's. Otherwise a separate call with the whole input again.
  sid=$(jq -r '.session_id // empty' "$src/result.json" 2>/dev/null)
  if [ -n "$sid" ] && [ "${REVISE_RESUME:-1}" = 1 ]; then
    {
      echo "Write the answer again, complete. Go back through the material above (every search result and every email) and:"
      echo "- add every specific that bears on the question and your draft left out: names, dates, figures, what was decided, who was told what and when;"
      echo "- where your draft says something was not found or is not in the record, and the material holds it, give it and drop the \"not found\";"
      echo "- keep what your draft got right; add nothing the material does not hold."
      echo "Lead with the direct answer, then the evidence in date order, then what was searched for and not found."
    } > "$d/prompt.txt"
    ( cd "${CALL_DIR:-$HOME/.cache/ceek-calls}" && claude -p --model haiku --setting-sources local --strict-mcp-config --tools "" \
        --output-format json --resume "$sid" < "$d/prompt.txt" > "$d/result.json" 2>/dev/null )
    jq -c --arg q "$q" --argjson w "$(jq '.total_cost_usd // 0' "$src/result.json")" \
      '{case: $q, answer: (.result // ""), cost: ((.total_cost_usd // 0) - $w), error: .is_error, resumed: true}' "$d/result.json" > "$d/summary.jsonl"
    printf '%s\tresumed\tcost %s\n' "$q" "$(jq -r .cost "$d/summary.jsonl")"
    return
  fi
  {
    cat "$src/prompt.txt"
    echo; echo "=== A draft answer written from the material above ==="
    jq -r .answer "$src/summary.jsonl"
    echo; echo "=== Your task ==="
    echo "Write the answer again, complete. Go back through the material above (every search result and every email) and:"
    echo "- add every specific that bears on the question and the draft left out: names, dates, figures, what was decided, who was told what and when;"
    echo "- where the draft says something was not found or is not in the record, and the material holds it, give it and drop the \"not found\";"
    echo "- keep what the draft got right; add nothing the material does not hold."
    echo "Lead with the direct answer, then the evidence in date order, then what was searched for and not found."
    echo; echo "Question: $question"
  } > "$d/prompt.txt"
  E=$(mktemp -d)
  ( cd "$E" && claude -p --model haiku --setting-sources local --strict-mcp-config --tools "" \
      --no-session-persistence --output-format json < "$d/prompt.txt" > "$d/result.json" 2>/dev/null )
  rm -rf "$E"
  jq -c --arg q "$q" '{case: $q, answer: (.result // ""), cost: (.total_cost_usd // 0), error: .is_error}' "$d/result.json" > "$d/summary.jsonl"
  printf '%s\tprompt %d\tcost %s\n' "$q" "$(wc -c < "$d/prompt.txt")" "$(jq -r .cost "$d/summary.jsonl")"
}
export -f revise_one
ls -d "$GAME/runs/$IN"/*-q*/ | xargs -n1 basename | xargs -P "${JOBS:-6}" -I{} bash -c 'revise_one {}'
