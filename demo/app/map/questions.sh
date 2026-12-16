#!/bin/bash
# questions.sh <box> <tag> : write the questions a learn run asked, from the
# box's questions.tsv, as the notebook's question entries
# (runs/<tag>.memory.questions.jsonl), for runs made before learn.sh kept them.
set -u
BOX=${1:?box}; TAG=${2:?tag}
G=$(cd "$(dirname "$0")/../../mail-game" && pwd)
awk -F'\t' -v box="$BOX" '{print box "-q" NR "\t" $3}' "$G/keys/$BOX/questions.tsv" \
  | jq -R -c 'split("\t") | {kind: "question", question: .[0], text: .[1]}' > "$G/runs/$TAG.memory.questions.jsonl"
wc -l < "$G/runs/$TAG.memory.questions.jsonl"
