#!/bin/bash
# screen.sh <team-run> [question ...] : every email the question's recorded
# searches matched (not only what their listings showed), sorted by Haiku in
# batches: a SCREENER sees each email's key, date, sender, recipients,
# subject and opening, and keeps what may bear on the question.
#
# Why (2026-12-13, run h7-team): the searches matched 379 of 418 key emails,
# but listings cut 31 of them and showed 55 more as one line; the writer used
# a key email it read in full 84% of the time, one shown as a line 33%, one
# never shown 7%.
#
# Writes <run>/<q>/screen-<i>.in, screen-<i>.json, screen-picks.txt (one key
# per line) and screen.tsv (matched, kept, cost). Questions default to all.
#   env DOOR (http://127.0.0.1:28899/mcp), BATCH (40), JOBS (6)
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
export GAME=$(dirname "$HERE") TEAMDIR=$HERE
RUN=${1:?team run, e.g. h7-team}; shift
export R=$GAME/runs/$RUN DOOR=${DOOR:-http://127.0.0.1:28899/mcp}
BATCH=${BATCH:-40}; JOBS=${JOBS:-6}

door() { # <tool> <arguments json> -> the reply's JSON
  curl -s -X POST "$DOOR" -H 'content-type: application/json' \
    --data-binary "$(jq -cn --arg t "$1" --argjson a "$2" '{jsonrpc:"2.0",id:1,method:"tools/call",params:{name:$t,arguments:$a}}')" \
    | jq -r '.result.content[0].text // ""' | sed -n '/^{/,$p'
}
export -f door

screen_one() { # <q> <i>
  local d=$R/$1 box=${1%-q*} n=${1##*-q} t E
  local corpus=mail-$box record question
  record=$(<"$d/record.txt")
  question=$(sed -n "${n}p" "$GAME/keys/$box/questions.tsv")
  t=$(<"$TEAMDIR/screener.txt"); t=${t//CORPUS/$corpus}; t=${t//RECORD/$record}
  { printf 'Question: %s\n\nEmails:\n\n' "$question"
    door documents "$(jq -cn --arg c "$corpus" --rawfile ids "$d/screen-batch-$2" \
        '{corpus:$c, where:{doc:{in:($ids | split("\n") | map(select(length > 0)))}}, show:["sent","from","to_names","subject"], max_chars:1000000, limit:1000}')" \
      | jq -r '.rows[] | "\(.doc) | \(.fields.sent // "") | \(.fields.from // "") | to \((.fields.to_names // []) | join("; ")) | \(.fields.subject // "")\n  \((.lead.text // "") | gsub("\\s+"; " "))\n"'
  } > "$d/screen-$2.in"
  E=$(mktemp -d)
  ( cd "$E" && claude -p --model haiku --setting-sources local --strict-mcp-config --tools "" \
      --no-session-persistence --output-format json --system-prompt "$t" < "$d/screen-$2.in" > "$d/screen-$2.json" 2>/dev/null )
  rm -rf "$E"
}
export -f screen_one

qs=("$@"); [ ${#qs[@]} -gt 0 ] || qs=($(cd "$R" && ls -d *-q* ))
: > "$R/.screen-jobs"
for q in "${qs[@]}"; do
  d=$R/$q; [ -f "$d/prompt.txt" ] || continue
  rm -f "$d"/screen-*
  # Every match of every recorded documents search, as made.
  grep '^### documents ' "$d/prompt.txt" | sed 's/^### documents //' | while IFS= read -r input; do
    a=$(jq -c 'if (.describe // false) then empty else
      {corpus} + with_entries(select(.key | test("^text_"))) + (if .where then {where} else {} end)
      + {limit: 5000, passages: 0, index_chars: 0, max_chars: 5000000, show: []} end' <<<"$input" 2>/dev/null)
    [ -n "$a" ] && door documents "$a" | jq -r '(.rows // [])[].doc' 2>/dev/null
  done | sort -u > "$d/screen-matched.txt"
  split -l "$BATCH" -d -a 3 "$d/screen-matched.txt" "$d/screen-batch-"
  for b in "$d"/screen-batch-*; do echo "$q ${b##*screen-batch-}" >> "$R/.screen-jobs"; done
done
xargs -P "$JOBS" -L 1 bash -c 'screen_one "$0" "$1"' < "$R/.screen-jobs"

for q in "${qs[@]}"; do
  d=$R/$q; [ -f "$d/screen-matched.txt" ] || continue
  cat "$d"/screen-[0-9]*.json 2>/dev/null | jq -r '.result // ""' | grep -oE '\b[0-9a-f]{16}\b' \
    | grep -xFf "$d/screen-matched.txt" | sort -u > "$d/screen-picks.txt"
  cost=$(cat "$d"/screen-[0-9]*.json 2>/dev/null | jq -s '[.[].total_cost_usd // 0] | add')
  fails=$(for j in "$d"/screen-[0-9]*.json; do jq -e '.is_error == false' "$j" >/dev/null 2>&1 || echo x; done | wc -l)
  printf '%s\t%d\t%d\t%s\t%d\n' "$q" "$(wc -l < "$d/screen-matched.txt")" "$(wc -l < "$d/screen-picks.txt")" "$cost" "$fails" | tee "$d/screen.tsv"
done
