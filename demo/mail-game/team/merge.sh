#!/bin/bash
# merge.sh <out-run> <run> <run> [run ...] : one answer from several
# independent runs' answers to the same questions. A fresh Haiku (no tools,
# no mail) gets the question and the runs' answers, unlabelled as to source,
# and writes the one answer: every specific any of them reports, a specific
# report over another's "not found", a conflict named rather than decided
# silently, nothing none of them says.
#
# Why (desk, 2026-12-14): the same pipeline run twice states different items
# of the same question (h13p vs h14: Q3 92 vs 50, Q10 8 vs 75; verdicts
# differ on half the questions); each run's searches reach different mail.
#
# Writes runs/<out-run>/<q>/prompt.txt, result.json, summary.jsonl.
#   env ASKER (who "I" is), JOBS (6)
set -u
HERE=$(cd "$(dirname "$0")" && pwd); GAME=$(dirname "$HERE")
OUT=${1:?out run}; shift
[ $# -ge 2 ] || { echo "merge.sh: give at least two runs" >&2; exit 2; }
export GAME OUT RUNS="$*" ASKER=${ASKER:-}
mkdir -p "$GAME/runs/$OUT"
merge_one() { # <q>
  local q=$1 d=$GAME/runs/$OUT/$1 n=${1##*-q} box=${1%-q*} question i r E
  [ -s "$d/summary.jsonl" ] && return
  mkdir -p "$d"
  question=$(sed -n "${n}p" "$GAME/keys/$box/questions.tsv" | cut -f3-)
  {
    echo "Several researchers answered the same question, each searching the same collection of email on their own; each found some emails the others did not."
    [ -n "$ASKER" ] && echo "\"I\", \"me\" and \"my\" in the question mean $ASKER."
    echo "Write the one best answer to the question from their answers:"
    echo "- keep every specific fact any of them reports from the mail (who, what, when, figures, quotes), with its date;"
    echo "- where one says something was not found or is not in the mail and another reports it with specifics, the specific report stands: drop the \"not found\";"
    echo "- where they disagree on a fact, give the version with the more specific support and say in a few words that another reading differs;"
    echo "- add nothing none of them says, and do not mention the researchers."
    echo "Lead with the direct answer, then the evidence in date order, then what none of them found."
    echo; echo "Question: $question"
    i=0
    for r in $(printf '%s\n' $RUNS | shuf); do
      [ -s "$GAME/runs/$r/$q/summary.jsonl" ] || continue
      i=$((i + 1)); echo; echo "=== Answer $i ==="; jq -r .answer "$GAME/runs/$r/$q/summary.jsonl"
    done
    echo; echo "Now write the one best answer to: $question"
  } > "$d/prompt.txt"
  E=$(mktemp -d)
  ( cd "$E" && claude -p --model haiku --setting-sources local --strict-mcp-config --tools "" \
      --no-session-persistence --output-format json < "$d/prompt.txt" > "$d/result.json" 2>/dev/null )
  rm -rf "$E"
  jq -c --arg q "$q" '{case: $q, answer: (.result // ""), cost: (.total_cost_usd // 0), error: .is_error}' "$d/result.json" > "$d/summary.jsonl"
  printf '%s\tanswers %d\tprompt %d\tcost %s\n' "$q" "$i" "$(wc -c < "$d/prompt.txt")" "$(jq -r .cost "$d/summary.jsonl")"
}
export -f merge_one
first=${1}
ls -d "$GAME/runs/$first"/*-q*/ | xargs -n1 basename | xargs -P "${JOBS:-6}" -I{} bash -c 'merge_one {}'
