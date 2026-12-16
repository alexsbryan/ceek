#!/bin/bash
# reach.sh <searcher-run> [question ...] : key emails a searcher's tool
# results reached, per question, at no model cost. Reached means a document
# of the email (any copy, any quoted part: the same sent time and subject) was
# a row, an index line, a read document or a conversation line's key; cited,
# that the answer cites one. Key emails as team/funnel.sh counts them (its
# funnel.tsv for the desk, from any team run, names them; KEYRUN, h11-team).
#   env DOOR (http://127.0.0.1:28899/mcp), KEYRUN
S=${1:?searcher run}; shift
G=$(cd "$(dirname "$0")/.." && pwd)
DOOR=${DOOR:-http://127.0.0.1:28899/mcp}
KEYRUN=${KEYRUN:-h11-team}
BASE=${DESKDIR:-$HOME/dev/cec-hitl/desk-src/maildir}
W=$(mktemp -d); trap 'rm -rf "$W"' EXIT
door() {
  curl -s -X POST "$DOOR" -H 'content-type: application/json' \
    --data-binary "$(jq -cn --argjson a "$1" '{jsonrpc:"2.0",id:1,method:"tools/call",params:{name:"documents",arguments:$a}}')" \
    | jq -r '.result.content[0].text' | sed -n '/^{/,$p'
}
ident='(.fields.sent // "") + "|" + (.fields.subject // "")'
qs=("$@"); [ ${#qs[@]} -gt 0 ] || qs=($(ls "$G/runs/$S" | grep '^desk-q' | sort -V))
for q in "${qs[@]}"; do
  st=$G/runs/$S/$q/stream.jsonl
  [ -f "$st" ] || { printf '%s\tnot run\n' "$q"; continue; }
  # The key emails' identities (the top document of each one's first path).
  awk -F'\t' -v q="$q" '$1==q {print $2}' "$G/runs/$KEYRUN/funnel.tsv" | while read -r p; do
    door "$(jq -cn --arg s "$BASE/$p." '{corpus:"enron-desk", where:{source_path:$s}, passages:0, show:["sent","subject","embedded_in"], limit:20}')" \
      | jq -r "[(.rows // [])[] | select(.fields.embedded_in == null)][0] // (.rows // [])[0] | select(.) | $ident"
  done | sort -u > "$W/keys"
  # Every document key the tool results showed, and what the answer cited.
  jq -r 'select(.type=="user") | .message.content[]? | select(.type=="tool_result") | (.content | if type=="array" then .[0].text else . end)' "$st" \
    | sed -n '/^{/p' | jq -r '((.rows // [])[] | .doc), ((.documents // [])[] | select(type=="object") | .doc),
        ((.index.lines // [])[] | if type=="array" then .[0] else .doc end),
        ((.conversations.list // [])[] | .[4] // [] | .[])' 2>/dev/null | sort -u > "$W/seen"
  jq -r 'select(.type=="result") | .result // ""' "$st" | grep -oE 'cite:[^:]+:[a-z]+:[0-9a-f]+' | cut -d: -f4 | sort -u > "$W/cited"
  for f in seen cited; do
    if [ -s "$W/$f" ]; then
      door "$(jq -cn --rawfile ids "$W/$f" '{corpus:"enron-desk", where:{doc:{in:($ids | split("\n") | map(select(length > 0)))}}, limit:100000, passages:0, show:["sent","subject"], max_chars:1000000000, index_chars:0, map_chars:0}')" \
        | jq -r "(.rows // [])[] | $ident" | sort -u > "$W/$f-id"
    else : > "$W/$f-id"; fi
  done
  calls=$(jq -r 'select(.type=="assistant") | .message.content[] | select(.type=="tool_use") | .name' "$st" | grep -c .)
  cost=$(jq -s '[.[] | select(.type=="result") | (.total_cost_usd // 0)] | add // 0' "$st")
  printf '%s\tkey %d\treached %d\tcited %d\tcalls %d\tcost %s\n' "$q" "$(grep -c . "$W/keys")" \
    "$(comm -12 "$W/keys" "$W/seen-id" | grep -c .)" "$(comm -12 "$W/keys" "$W/cited-id" | grep -c .)" "$calls" "$cost"
done
