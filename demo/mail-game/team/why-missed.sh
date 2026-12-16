#!/bin/bash
# why-missed.sh <team-run> : for every key email the writer never saw
# (funnel.tsv shown = none), re-run each recorded `documents` search of its
# question three ways, held to the question's unseen emails at once:
#   whole      the search as made: it matched, so the listing cut it (or,
#              for a count_only search, it was counted and never listed)
#   no-words   its `where` alone: its words (text_*) missed the email
#   no-where   its words alone: its `where` kept the email out
# and give the email the first cause that any search shows, in that order;
# "no search near" when none does. Writes <run>/why-missed.tsv; prints counts.
RUN=${1:?team run, e.g. h7-team}
DOOR=${DOOR:-http://127.0.0.1:28899/mcp}
G=$(cd "$(dirname "$0")/.." && pwd)
R=$G/runs/$RUN
MAILDIR=${MAILDIR:-$HOME/.svrnmesh/corpora-staging/enron/maildir}
DESKDIR=${DESKDIR:-$HOME/dev/cec-hitl/desk-src/maildir}

matched() { # args json -> the source_path of every document it keeps, once each
  curl -s -X POST "$DOOR" -H 'content-type: application/json' \
    --data-binary "$(jq -cn --argjson a "$1" '{jsonrpc:"2.0",id:1,method:"tools/call",params:{name:"documents",arguments:$a}}')" \
    | jq -r '.result.content[0].text' | sed -n '/^{/,$p' | jq -r '(.rows // [])[].fields.source_path // empty' 2>/dev/null | sort -u
}

# One question at a time: each recorded search runs three ways, held to all
# of the question's unseen key emails at once (a `where` on their paths).
W=$(mktemp -d); trap 'rm -rf "$W"' EXIT
awk -F'\t' '$5=="none"' "$R/funnel.tsv" > "$W/none"
for q in $(cut -f1 "$W/none" | sort -u); do
  box=${q%-q*}
  case $box in causholli) base=$MAILDIR/causholli-m;; kitchen) base=$MAILDIR/kitchen-l;; lokay) base=$MAILDIR/lokay-m;; ward) base=$MAILDIR/ward-k;;
    desk) base=$DESKDIR;; esac
  awk -F'\t' -v q="$q" '$1==q {print $2}' "$W/none" | sed "s|^|$base/|; s|\$|.|" > "$W/srcs"
  srcs=$(jq -R . "$W/srcs" | jq -sc .)
  : > "$W/whole"; : > "$W/counted"; : > "$W/nowords"; : > "$W/nowhere"; calls=0
  while IFS= read -r input; do
    # The filters of the search; display, grouping and the listing's cut off.
    a=$(jq -c --argjson s "$srcs" '
      if (.describe // false) or ((.count_only // false) and ([.text_any, .text_all, .text_groups, .where] | all(. == null))) then empty else
      {corpus} + (with_entries(select(.key | test("^text_")))) + {where: ((.where // {}) + {source_path: {in: $s}}),
        limit: 1000, passages: 0, show: ["source_path"], max_chars: 100000000, index_chars: 0}
      end' <<<"$input" 2>/dev/null) || continue
    [ -n "$a" ] || continue
    calls=$((calls + 1))
    # A count lists nothing: what it matched was counted, never shown.
    if [ "$(jq -r '.count_only // false' <<<"$input")" = true ]; then matched "$a" >> "$W/counted"; else matched "$a" >> "$W/whole"; fi
    matched "$(jq -c 'with_entries(select(.key | test("^text_") | not))' <<<"$a")" >> "$W/nowords"
    matched "$(jq -c --argjson s "$srcs" '.where = {source_path: {in: $s}}' <<<"$a")" >> "$W/nowhere"
  done < <(grep '^### documents ' "$R/$q/prompt.txt" | sed 's/^### documents //')
  awk -F'\t' -v q="$q" '$1==q' "$W/none" | while IFS=$'\t' read -r _ p _ _ _ _ _ item; do
    s="$base/$p."
    whole=$(grep -cxF "$s" "$W/whole"); counted=$(grep -cxF "$s" "$W/counted"); nowords=$(grep -cxF "$s" "$W/nowords"); nowhere=$(grep -cxF "$s" "$W/nowhere")
    if [ "$whole" -gt 0 ]; then why="matched, listing cut it"
    elif [ "$counted" -gt 0 ]; then why="matched by a count only"
    elif [ "$nowords" -gt 0 ]; then why="words missed it"
    elif [ "$nowhere" -gt 0 ]; then why="where kept it out"
    else why="no search near"; fi
    printf '%s\t%s\t%s\t%d\t%d\t%d\t%d\t%s\n' "$q" "$p" "$why" "$calls" "$whole" "$nowords" "$nowhere" "$(cut -c1-80 <<<"$item")"
  done
done > "$R/why-missed.tsv"
cut -f3 "$R/why-missed.tsv" | sort | uniq -c | sort -rn
