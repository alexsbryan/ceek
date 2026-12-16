#!/bin/bash
# oracle.sh <out-run> [question ...] : the ceiling. A fresh Haiku writer gets
# only the emails the key says the answer rests on (its "Rests on" lines that
# are not traps, context or near misses), each in full up to PER characters of
# body with a one-line header, in date order; no search, no screen, no notes.
# What it misses, the writer misses with perfect retrieval; the gap to the
# pipeline is what retrieval and selection can still win.
#
# Writes runs/<out-run>/<q>/prompt.txt, result.json, summary.jsonl.
#   env DOOR (http://127.0.0.1:28899/mcp), PER (6000), JOBS (6)
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
export GAME=$(dirname "$HERE") TEAMDIR=$HERE
OUT=${1:?out run, e.g. oracle1}; shift
export O=$GAME/runs/$OUT DOOR=${DOOR:-http://127.0.0.1:28899/mcp} PER=${PER:-6000}
export MAILDIR=${MAILDIR:-$HOME/.svrnmesh/corpora-staging/enron/maildir}
export DESKDIR=${DESKDIR:-$HOME/dev/cec-hitl/desk-src/maildir}
JOBS=${JOBS:-6}
mkdir -p "$O"

door() {
  curl -s -X POST "$DOOR" -H 'content-type: application/json' \
    --data-binary "$(jq -cn --arg t "$1" --argjson a "$2" '{jsonrpc:"2.0",id:1,method:"tools/call",params:{name:$t,arguments:$a}}')" \
    | jq -r '.result.content[0].text // ""' | sed -n '/^{/,$p'
}
export -f door

oracle_one() { # <q>
  local q=$1 box=${1%-q*} n=${1##*-q} d=$O/$1 base corpus record question t E
  # A mailbox game key names files in its owner's maildir; the desk's
  # keys name user/folder/n under the linked maildir its record was built from.
  case $box in causholli) base=$MAILDIR/causholli-m;; kitchen) base=$MAILDIR/kitchen-l;; lokay) base=$MAILDIR/lokay-m;; ward) base=$MAILDIR/ward-k;;
    desk) base=$DESKDIR; export KEEP_USER=1;; esac
  corpus=$(sed -n "${n}p" "$GAME/keys/$box/questions.tsv" | cut -f1)
  mkdir -p "$d"
  record=$(door corpora "$(jq -cn --arg c "$corpus" '{match:$c}')" | jq -r --arg c "$corpus" '.corpora[]? | select(.corpus==$c) | .name')
  [ -n "$record" ] || record=$(curl -s -X POST "$DOOR" -H 'content-type: application/json' \
    --data-binary "$(jq -cn --arg c "$corpus" '{jsonrpc:"2.0",id:1,method:"tools/call",params:{name:"corpora",arguments:{match:$c}}}')" \
    | jq -r --arg c "$corpus" '.result.structuredContent.corpora[]? | select(.corpus==$c) | .name')
  question=$(sed -n "${n}p" "$GAME/keys/$box/questions.tsv" | cut -f3-)
  # The key's emails: every path on a "Rests on" line (bullet or table row)
  # that is not a trap, context, near miss or edge. A list such as
  # "deleted_items/162, 161, 160, 159 and 158" names five files in that
  # folder (taking only the first gave causholli Q7 3 of its 11 emails).
  # The desk keys also write "544. (copies sent/514.); 543." after a first
  # full path; key-paths.pl places those too.
  # An item's continuation lines join it first, so a "Not part of the answer:"
  # label holds for all of its lines (desk q10 fed the ceiling its near misses).
  sed -n '/^## Rests on/,/^## [^R]/p' "$GAME/keys/$box/q$n.md" | grep -v '^## ' \
    | awk -f "$TEAMDIR/key-items.awk" \
    | grep -viE 'trap|context|near.miss|edge|out of scope|not part of the answer' \
    | KEY_ROOT=$base perl "$TEAMDIR/key-paths.pl" \
    | sort -u > "$d/paths.txt"
  while read -r p; do
    door documents "$(jq -cn --arg c "$corpus" --arg s "$base/$p." '{corpus:$c, where:{source_path:$s}, limit:20, passages:0, show:[]}')" \
      | jq -r '(.rows // [])[].doc'
  done < "$d/paths.txt" | sort -u > "$d/docs.txt"
  # The emails as render.sh gives them: folder, quoted copies marked and labelled.
  bash "$TEAMDIR/render.sh" "$corpus" "$d/docs.txt" "$PER" > "$d/emails.md"
  t=$(<"$TEAMDIR/writer.txt"); t=${t//CORPUS/$corpus}; t=${t//RECORD/$record}
  [ -n "${ASKER:-}" ] && t=${t/\"I\", \"me\" and \"my\" in the question mean the person that record belongs to, as its name says: never you, and never whoever runs this./\"I\", \"me\" and \"my\" in the question mean $ASKER: never you.}
  {
    printf '%s\n' "$t" | sed 's/from the search results below/from the emails below/'
    echo; echo "Question: $question"; echo
    echo "Emails from the record, in date order:"; echo
    cat "$d/emails.md"
    echo; echo "Now answer, from the emails above: $question"
  } > "$d/prompt.txt"
  E=$(mktemp -d)
  ( cd "$E" && claude -p --model haiku --setting-sources local --strict-mcp-config --tools "" \
      --no-session-persistence --output-format json < "$d/prompt.txt" > "$d/result.json" 2>/dev/null )
  rm -rf "$E"
  jq -c --arg q "$q" '{case: $q, answer: (.result // ""), cost: (.total_cost_usd // 0), error: .is_error}' "$d/result.json" > "$d/summary.jsonl"
  printf '%s\tpaths %d\tdocs %d\temails %d\tprompt %d\tcost %s\n' "$q" "$(wc -l < "$d/paths.txt")" "$(wc -l < "$d/docs.txt")" \
    "$(grep -c '^#### ' "$d/emails.md")" "$(wc -c < "$d/prompt.txt")" "$(jq -r .cost "$d/summary.jsonl")"
}
export -f oracle_one

qs=("$@"); [ ${#qs[@]} -gt 0 ] || { for b in causholli kitchen lokay ward; do for n in $(seq 1 12); do qs+=("$b-q$n"); done; done; }
printf '%s\n' "${qs[@]}" | xargs -P "$JOBS" -I{} bash -c 'oracle_one {}'
