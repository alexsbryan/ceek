#!/bin/bash
# match-sets.sh <team-run> : how many emails the recorded searches of each
# question match in all (not just what their listings showed), and how many
# key emails are among them. Two sets per question:
#   matched   every `documents` search as made, all its matches
#   +where    adds each search's `where` alone, its words dropped, when the
#             `where` narrows (a search with no `where` adds nothing)
# Writes <run>/match-sets.tsv: question, matched, +where, key emails, key in
# matched, key in +where. Prints the totals.
RUN=${1:?team run, e.g. h7-team}
DOOR=${DOOR:-http://127.0.0.1:28899/mcp}
G=$(cd "$(dirname "$0")/.." && pwd)
R=$G/runs/$RUN
MAILDIR=${MAILDIR:-$HOME/.svrnmesh/corpora-staging/enron/maildir}
W=$(mktemp -d); trap 'rm -rf "$W"' EXIT

docs() { # args json -> every matched doc id
  curl -s -X POST "$DOOR" -H 'content-type: application/json' \
    --data-binary "$(jq -cn --argjson a "$1" '{jsonrpc:"2.0",id:1,method:"tools/call",params:{name:"documents",arguments:$a}}')" \
    | jq -r '.result.content[0].text' | sed -n '/^{/,$p' | jq -r '(.rows // [])[].doc' 2>/dev/null
}

for t in "$R"/*-q*/; do
  q=$(basename "$t"); box=${q%-q*}
  case $box in causholli) owner=causholli-m;; kitchen) owner=kitchen-l;; lokay) owner=lokay-m;; ward) owner=ward-k;; esac
  [ -f "$t/prompt.txt" ] || continue
  : > "$W/m"; : > "$W/w"
  grep '^### documents ' "$t/prompt.txt" | sed 's/^### documents //' | while IFS= read -r input; do
    all=$(jq -c 'if (.describe // false) then empty else
      {corpus} + with_entries(select(.key | test("^text_"))) + (if .where then {where} else {} end)
      + {limit: 5000, passages: 0, index_chars: 0, max_chars: 5000000, show: []} end' <<<"$input" 2>/dev/null)
    [ -n "$all" ] || continue
    docs "$all" >> "$W/m"
    if jq -e '(.where // {}) | length > 0' <<<"$all" >/dev/null && jq -e 'with_entries(select(.key | test("^text_"))) | length > 0' <<<"$all" >/dev/null; then
      docs "$(jq -c 'with_entries(select(.key | test("^text_") | not))' <<<"$all")" >> "$W/w"
    fi
  done
  sort -u "$W/m" -o "$W/m"; sort -u "$W/m" "$W/w" -o "$W/w"
  k=0; km=0; kw=0
  while IFS=$'\t' read -r _ p _; do
    ks=$(docs "$(jq -cn --arg c "mail-$box" --arg s "$MAILDIR/$owner/$p." '{corpus:$c, where:{source_path:$s}, limit:20, passages:0, show:[]}')")
    k=$((k + 1))
    for d in $ks; do grep -qx "$d" "$W/m" && { km=$((km + 1)); break; }; done
    for d in $ks; do grep -qx "$d" "$W/w" && { kw=$((kw + 1)); break; }; done
  done < <(awk -F'\t' -v q="$q" '$1==q' "$R/funnel.tsv")
  printf '%s\t%d\t%d\t%d\t%d\t%d\n' "$q" "$(wc -l < "$W/m")" "$(wc -l < "$W/w")" "$k" "$km" "$kw"
done > "$R/match-sets.tsv"
sort -t$'\t' -k2,2n "$R/match-sets.tsv" | awk -F'\t' '{m[NR]=$2; w[NR]=$3; sm+=$2; sw+=$3; k+=$4; km+=$5; kw+=$6}
  END{printf "questions %d; matched: median %d, max %d, total %d; +where total %d\nkey emails %d: in matched %d, in +where %d\n", NR, m[int((NR+1)/2)], m[NR], sm, sw, k, km, kw}'
