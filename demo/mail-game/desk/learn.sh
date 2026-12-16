#!/bin/bash
# learn.sh <tag> <n ...> : questions in the order given, each answered once
# (searcher, team, revise), with a notebook carried from one to the next:
# before a question memory.sh recall picks the notes that bear on it (the
# searcher and the writer get them, and the writer the documents they cite);
# after it memory.sh learn adds what its answer established.
#   env as small.sh (BOX, ASKER, CONV_FIELDS, DOOR, SEARCH_DOOR), and
#   STORE (runs/<tag>.memory.jsonl; an existing one is carried in: a
#   correction made with memory.sh correct stays), MEMORY (1; 0 is the cold
#   arm, the same questions in the same order with no notebook),
#   MEMORY_KINDS, MEMORY_MAX, MEMORY_DOCS (memory.sh), CORRECTIONS (a file of
#   "<n>\t<text>" lines: the user's correction, kept after question n).
#   EVIDENCE (1: team/evidence.sh keeps each answer's facts in EVSTORE,
#   runs/<tag>.evidence.jsonl, and plans each question from them first).
# Writes runs/<tag>, <tag>-team, <tag>-team-rev, <tag>.memory/<q>.{md,docs,...}
# and appends runs/<tag>.learn.tsv: question, notes recalled, notes in store,
# cost of the question (search, team, revise, notebook).
set -u
D=$(cd "$(dirname "$0")" && pwd); G=$(dirname "$D")
TAG=${1:?tag}; shift
export DOOR=${DOOR:-http://127.0.0.1:28899/mcp} PER=${PER:-4000}
[ -n "${ASKER:-}" ] || ASKER="the person asking, who works from this whole collection of mail (it is no one person's mailbox)"
export ASKER BOX=${BOX:-desk}
STORE=${STORE:-$G/runs/$TAG.memory.jsonl}
EVSTORE=${EVSTORE:-$G/runs/$TAG.evidence.jsonl}
if [ "${MEMORY:-1}" != 0 ]; then
  export MEMORY_DIR=$G/runs/$TAG.memory; mkdir -p "$MEMORY_DIR"; touch "$STORE"
fi
source "$G/team/records.sh"
for n in "$@"; do
  q=$BOX-q$n; line=$(sed -n "${n}p" "$G/keys/$BOX/questions.tsv")
  corpus=$(cut -f1 <<<"$line"); question=$(cut -f3- <<<"$line")
  recalled=0
  if [ -n "${MEMORY_DIR:-}" ]; then
    RECORDS=$(records_phrase "$corpus") bash "$G/team/memory.sh" recall "$STORE" "$question" "$MEMORY_DIR/$q" > "$MEMORY_DIR/$q.recall.log"
    recalled=$(wc -l < "$MEMORY_DIR/$q.notes" 2>/dev/null || echo 0)
    if [ "${EVIDENCE:-0}" = 1 ]; then
      RECORDS=$(records_phrase "$corpus") bash "$G/team/evidence.sh" plan "$EVSTORE" "$question" "$MEMORY_DIR/$q" > "$MEMORY_DIR/$q.plan.log"
    fi
  fi
  DOOR=${SEARCH_DOOR:-$DOOR} bash "$G/play-claude.sh" "$TAG" "$BOX:$n" >> "$G/runs/$TAG.log" 2>&1
  bash "$G/team/team.sh" "$TAG" 6 >> "$G/runs/$TAG-team.log" 2>&1
  bash "$G/team/revise.sh" "$TAG-team" >> "$G/runs/$TAG-team-rev.log" 2>&1
  ans=$G/runs/$TAG-team-rev/$q/summary.jsonl
  mcost=0
  if [ -n "${MEMORY_DIR:-}" ] && [ -s "$ans" ]; then
    jq -r .answer "$ans" > "$MEMORY_DIR/$q.answer"
    RECORDS=$(records_phrase "$corpus") bash "$G/team/memory.sh" learn "$STORE" "$G/runs/$TAG-team/$q" "$MEMORY_DIR/$q.answer" > "$MEMORY_DIR/$q.learn.log"
    # The question itself, beside the notebook, so what it opened can show what was asked (the map).
    jq -cn --arg q "$q" --arg t "$question" '{kind: "question", question: $q, text: $t, at: (now | todate)}' >> "${STORE%.jsonl}.questions.jsonl"
    [ "${EVIDENCE:-0}" = 1 ] && bash "$G/team/evidence.sh" keep "$EVSTORE" "$G/runs/$TAG-team/$q" "$G/runs/$TAG-team-rev/$q" > "$MEMORY_DIR/$q.keep.log"
    mcost=$(cat "$MEMORY_DIR/$q.recall.json" "$G/runs/$TAG-team/$q/learn.json" "$MEMORY_DIR/$q.plan.json" "$G/runs/$TAG-team-rev/$q/keep.cost.json" 2>/dev/null | jq -s '[.[] | .total_cost_usd // 0] | add // 0')
  fi
  cost=$(jq -s --argjson m "$mcost" '[.[] | .total_cost_usd // 0] | add + $m' \
    <(jq -c 'select(.type=="result")' "$G/runs/$TAG/$q/stream.jsonl" 2>/dev/null) \
    <(jq -c '{total_cost_usd: .cost}' "$G/runs/$TAG-team/$q/summary.jsonl" 2>/dev/null) \
    <(jq -c '{total_cost_usd: .cost}' "$ans" 2>/dev/null))
  printf '%s\t%s\t%s\t%s\n' "$q" "$recalled" "$(wc -l < "$STORE" 2>/dev/null || echo 0)" "$cost" | tee -a "$G/runs/$TAG.learn.tsv"
  # The user's corrections given after this question (CORRECTIONS: lines
  # "<n>\t<text>"), kept in the notebook as pinned notes.
  if [ -n "${MEMORY_DIR:-}" ] && [ -s "${CORRECTIONS:-}" ]; then
    awk -F'\t' -v n="$n" '$1 == n {print $2}' "$CORRECTIONS" | while IFS= read -r c; do
      bash "$G/team/memory.sh" correct "$STORE" "$c" >> "$MEMORY_DIR/corrections.log"
    done
  fi
done
