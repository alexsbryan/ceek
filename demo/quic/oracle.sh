#!/bin/bash
# oracle.sh <out-run> <n ...> : the QUIC desk's ceiling. A fresh Haiku writer
# gets only the documents the key says the answer rests on (the Message-IDs
# and notes ids on its "Rests on" lines that are not traps, context or near
# misses), each rendered as the team's writer reads it (render.sh), in date
# order; no search. What it misses, the writer misses with perfect retrieval.
#
# Writes mail-game/runs/<out-run>/quic-q<n>/: ids.txt, docs.txt, docs.md,
# prompt.txt, result.json, summary.jsonl.
#   env DOOR (http://127.0.0.1:28902/mcp), PER (6000), JOBS (4), ASKER
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
export GAME=$(cd "$HERE/../mail-game" && pwd); export TEAMDIR=$GAME/team KEYS=$HERE/desk/keys
OUT=${1:?out run}; shift
export O=$GAME/runs/$OUT DOOR=${DOOR:-http://127.0.0.1:28902/mcp} PER=${PER:-6000}
mkdir -p "$O"
. "$TEAMDIR/records.sh"

door() {
  curl -s -X POST "$DOOR" -H 'content-type: application/json' \
    --data-binary "$(jq -cn --arg t "$1" --argjson a "$2" '{jsonrpc:"2.0",id:1,method:"tools/call",params:{name:$t,arguments:$a}}')" \
    | jq -r '.result.content[0].text // ""' | sed -n '/^{/,$p'
}
export -f door

oracle_one() { # <n>
  local n=$1 d=$O/quic-q$1 line corpus question records t E
  line=$(sed -n "${n}p" "$KEYS/questions.tsv"); corpus=$(cut -f1 <<<"$line"); question=$(cut -f3- <<<"$line")
  mkdir -p "$d"
  sed -n '/^## Rests on/,/^## [^R]/p' "$KEYS/q$n.md" | grep -v '^## ' | awk -f "$TEAMDIR/key-items.awk" \
    | grep -viE 'trap|context|near.miss|edge|out of scope|not part of the answer' > "$d/rests.txt"
  { grep -oE '<[^<> ]+@[^<> ]+>' "$d/rests.txt" | sort -u | sed 's/^/M /'
    grep -oE '(minutes|chatlog)-[A-Za-z0-9-]+\.(md|html|txt|pdf|json)' "$d/rests.txt" | sort -u | sed 's/^/N /'; } > "$d/ids.txt"
  while read -r kind id; do
    if [ "$kind" = M ]; then
      door documents "$(jq -cn --arg m "$id" '{corpus:"quic-mail", where:{message_id:$m, embedded_in:{exists:false}}, limit:5, passages:0, show:[]}')" \
        | jq -r '(.rows // [])[0].doc // empty' | sed 's/^/quic-mail /'
    else
      door documents "$(jq -cn --arg i "$id" '{corpus:"quic-notes", where:{id:$i}, limit:5, passages:0, show:[]}')" \
        | jq -r '(.rows // [])[0].doc // empty' | sed 's/^/quic-notes /'
    fi
  done < "$d/ids.txt" | sort -u > "$d/docs.txt"
  bash "$TEAMDIR/render.sh" "$corpus" "$d/docs.txt" "$PER" > "$d/docs.md"
  records=$(records_phrase "$corpus")
  t=$(<"$TEAMDIR/writer.txt"); t=${t//the record \`CORPUS\`, which is RECORD/$records}; t=${t//CORPUS/$corpus}
  [ -n "${ASKER:-}" ] && t=${t/\"I\", \"me\" and \"my\" in the question mean the person that record belongs to, as its name says: never you, and never whoever runs this./\"I\", \"me\" and \"my\" in the question mean $ASKER: never you.}
  {
    printf '%s\n' "$t" | sed 's/from the search results below/from the documents below/'
    echo; echo "Question: $question"; echo
    echo "Documents from the records, in date order:"; echo
    cat "$d/docs.md"
    echo; echo "Now answer, from the documents above: $question"
  } > "$d/prompt.txt"
  E=$(mktemp -d)
  ( cd "$E" && claude -p --model haiku --setting-sources local --strict-mcp-config --tools "" \
      --no-session-persistence --output-format json < "$d/prompt.txt" > "$d/result.json" 2>/dev/null )
  rm -rf "$E"
  jq -c --arg q "quic-q$n" '{case: $q, answer: (.result // ""), cost: (.total_cost_usd // 0), error: .is_error}' "$d/result.json" > "$d/summary.jsonl"
  printf 'quic-q%s\tids %d\tdocs %d\trendered %d\tprompt %d\tcost %s\n' "$n" "$(wc -l < "$d/ids.txt")" "$(wc -l < "$d/docs.txt")" \
    "$(grep -c '^#### ' "$d/docs.md")" "$(wc -c < "$d/prompt.txt")" "$(jq -r .cost "$d/summary.jsonl")"
}
export -f oracle_one
printf '%s\n' "$@" | xargs -P "${JOBS:-4}" -I{} bash -c 'oracle_one {}'
