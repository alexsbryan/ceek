#!/bin/bash
# Tally a game run: verdicts by kind and by mailbox, with calls, minutes and
# check faults per question.
#   usage: tally.sh <run tag>
# Reads runs/<tag>/played.tsv (play.sh) and runs/<tag>/scores.tsv, one line per
# question judged against its key: mailbox, question, verdict, note. A verdict
# is right, partial, wrong or unjudged; a question that ran out of time
# (exit 124) or never wrote an answer is "never finished" whatever is scored.
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
R=$HERE/runs/${1:?run tag}
[ -f "$R/played.tsv" ] || { echo "no $R/played.tsv: nothing was played"; exit 2; }
touch "$R/scores.tsv"
rows=$(mktemp)
trap 'rm -f "$rows"' EXIT
while IFS=$'\t' read -r box q kind rc secs; do
  s=$R/$box-q$q/summary.jsonl
  steps=-; calls=-; faults=-
  if [ -s "$s" ]; then
    steps=$(grep -o '"steps":[0-9]*' "$s" | tail -1 | cut -d: -f2)
    calls=$(grep -o '"tool_calls":[0-9]*' "$s" | tail -1 | cut -d: -f2)
    # check's sentence faults, as the loop recorded them.
    faults=$(tail -1 "$s" | grep -o '"check":"[0-9]* fault' | grep -o '[0-9]*')
    [ -n "$faults" ] || faults=0
  fi
  verdict=$(awk -F'\t' -v b="$box" -v n="$q" '$1==b && $2==n {v=$3} END {print v}' "$R/scores.tsv")
  if [ "$rc" = 124 ] || [ ! -s "$s" ]; then verdict="never finished"; fi
  [ -n "$verdict" ] || verdict=unjudged
  printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$box" "$q" "$kind" "$verdict" "${calls:--}" "${steps:--}" "$(( secs / 60 ))" "$faults" >> "$rows"
done < "$R/played.tsv"
echo "== per question (mailbox q kind verdict calls steps minutes check-faults)"
sort -k1,1 -k2,2n "$rows" | column -t -s $'\t'
for by in 3 1; do
  [ $by = 3 ] && echo "== by kind" || echo "== by mailbox"
  awk -F'\t' -v k=$by '{n[$k]++; v[$k","$4]++; keys[$k]=1}
    END {for (x in keys) printf "%s\tright %d\tpartial %d\twrong %d\tnever finished %d\tunjudged %d\tof %d\n",
      x, v[x",right"], v[x",partial"], v[x",wrong"], v[x",never finished"], v[x",unjudged"], n[x]}' "$rows" | sort | column -t -s $'\t'
done
echo "== all"
awk -F'\t' '{v[$4]++; n++} END {printf "right %d, partial %d, wrong %d, never finished %d, unjudged %d, of %d\n",
  v["right"], v["partial"], v["wrong"], v["never finished"], v["unjudged"], n}' "$rows"
