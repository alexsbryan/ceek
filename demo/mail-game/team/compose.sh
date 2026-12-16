#!/bin/bash
# compose.sh <team-run> [question ...] : the answer written in parts from the
# notes of notes.sh, so no call has to pick from hundreds of notes at once.
#   PLANNER  lists the parts the question asks for (2 to 6);
#   SORTERS  (one per BATCH notes) give each note the parts it bears on;
#   SECTION  writers (one per part) write that part from its notes alone;
#   LEAD     writes the direct answer from the sections.
# The answer is the lead and the sections, joined as written: no last call
# can drop what a section holds.
#
# Why (2026-12-13, run h7-team, 8 questions): from notes that held nearly
# every key fact, one writer (notes.sh) still scored 2 right / 6 partial,
# nearly every miss a fact in its notes it left out.
#
# Writes <run>/<q>/compose/: parts.txt, sort-<i>.*, section-<j>.*, lead.*,
# and <q>/summary-c.jsonl.   env BATCH (120), JOBS (4)
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
export GAME=$(dirname "$HERE") TEAMDIR=$HERE
RUN=${1:?team run, e.g. h7-team}; shift
export R=$GAME/runs/$RUN BATCH=${BATCH:-120}
JOBS=${JOBS:-4}

role() { local t; t=$(<"$TEAMDIR/$1"); t=${t//CORPUS/$2}; printf '%s\n' "${t//RECORD/$3}"; }
haiku() { # <system text> <input> <output>
  local E; E=$(mktemp -d)
  ( cd "$E" && claude -p --model haiku --setting-sources local --strict-mcp-config --tools "" \
      --no-session-persistence --output-format json --system-prompt "$1" < "$2" > "$3" 2>/dev/null )
  rm -rf "$E"
}
export -f role haiku

compose_one() { # <q>
  local q=$1 d=$R/$1 box=${1%-q*} n=${1##*-q} c question rec i j k
  c=$d/compose; rm -rf "$c"; mkdir -p "$c"
  question=$(sed -n "${n}p" "$GAME/keys/$box/questions.tsv" | cut -f3-)
  rec=$(<"$d/record.txt")
  # 1. Parts.
  printf 'Question: %s\n' "$question" > "$c/parts.in"
  haiku "$(role parts.txt "mail-$box" "$rec")" "$c/parts.in" "$c/parts.json"
  jq -r '.result // ""' "$c/parts.json" | sed 's/^[-*0-9.) ]*//' | grep -v '^\s*$' | head -6 > "$c/parts.txt"
  k=$(wc -l < "$c/parts.txt"); [ "$k" -gt 0 ] || { echo "$q: no parts" >&2; return; }
  # 2. Sort the notes, numbered, in batches.
  grep -v '^\s*$' "$d/notes.md" | awk '{print NR ". " $0}' > "$c/notes.num"
  split -l "$BATCH" -d -a 3 "$c/notes.num" "$c/batch-"
  for b in "$c"/batch-*; do
    i=${b##*batch-}
    { printf 'Question: %s\n\nParts:\n' "$question"; awk '{print NR ". " $0}' "$c/parts.txt"
      printf '\nNotes:\n'; cat "$b"; } > "$c/sort-$i.in"
    haiku "$(role sorter.txt "mail-$box" "$rec")" "$c/sort-$i.in" "$c/sort-$i.json" &
  done
  wait
  for f in "$c"/sort-*.json; do jq -r '.result // ""' "$f"; done \
    | grep -oE '^\s*[0-9]+\s*:\s*[0-9, ]+' | tr -d ' ' > "$c/sorted.txt"
  # 3. A section per part, from its notes.
  for j in $(seq 1 "$k"); do
    {
      printf 'Question: %s\n\nYour part: %s\n\n' "$question" "$(sed -n "${j}p" "$c/parts.txt")"
      printf 'Searches made of the record, with how many emails each matched:\n'; cat "$d/counts.md"
      printf '\nNotes for your part, in date order (date | from -> to | what | key):\n'
      awk -F: -v j="$j" '{n=split($2, p, ","); for (x = 1; x <= n; x++) if (p[x] == j) print $1}' "$c/sorted.txt" | sort -un \
        | awk 'NR==FNR{want[$1]; next} {split($0, a, ". "); if (a[1] in want) print substr($0, length(a[1]) + 3)}' - "$c/notes.num"
    } > "$c/section-$j.in"
    haiku "$(role section.txt "mail-$box" "$rec")" "$c/section-$j.in" "$c/section-$j.json" &
  done
  wait
  # 4. The lead, then the answer as written.
  {
    printf 'Question: %s\n\nSections:\n' "$question"
    for j in $(seq 1 "$k"); do printf '\n## %s\n\n%s\n' "$(sed -n "${j}p" "$c/parts.txt")" "$(jq -r '.result // ""' "$c/section-$j.json")"; done
  } > "$c/lead.in"
  haiku "$(role lead.txt "mail-$box" "$rec")" "$c/lead.in" "$c/lead.json"
  {
    jq -r '.result // ""' "$c/lead.json"
    for j in $(seq 1 "$k"); do printf '\n## %s\n\n%s\n' "$(sed -n "${j}p" "$c/parts.txt")" "$(jq -r '.result // ""' "$c/section-$j.json")"; done
  } > "$c/answer.md"
  jq -n --arg q "$q" --rawfile a "$c/answer.md" \
    --argjson cost "$(cat "$c"/*.json | jq -s '[.[].total_cost_usd // 0] | add')" \
    --argjson errors "$(cat "$c"/*.json | jq -s '[.[] | select(.is_error != false)] | length')" \
    '{case: $q, answer: $a, cost: $cost, errors: $errors}' -c > "$d/summary-c.jsonl"
  printf '%s\tparts %d\tnotes %d, sorted %d\tanswer %d\tcost %s\terrors %s\n' "$q" "$k" "$(wc -l < "$c/notes.num")" \
    "$(wc -l < "$c/sorted.txt")" "$(wc -c < "$c/answer.md")" "$(jq -r .cost "$d/summary-c.jsonl")" "$(jq -r .errors "$d/summary-c.jsonl")"
}
export -f compose_one

qs=("$@"); [ ${#qs[@]} -gt 0 ] || qs=($(cd "$R" && ls -d *-q*))
printf '%s\n' "${qs[@]}" | xargs -P "$JOBS" -I{} bash -c 'compose_one {}'
