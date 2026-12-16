#!/bin/bash
# funnel.sh <team-run> : follow every key email of every question through the
# stages before the writer, from what was recorded, at no model cost.
#   reached  : any search of the searcher returned it (results.jsonl)
#   after    : it is anywhere in the writer's input (prompt.txt, with follow-ups)
#   shown    : the best way the writer saw it: read (full text), row (lead and
#              passages), index (one cut line), none
#   listed   : a reader named it
#   cited    : the searcher alone cited it in its answer
# A key email is a path on a "Rests on" item that is not a trap, context or
# near miss, with its copies (the paths whose top document has its sent time
# and subject); its docs are found at the door by source_path (one email can
# be several docs: quoted parts are their own).
# Writes <run>/funnel.tsv (one line per key email) and prints the totals.
RUN=${1:?team run, e.g. h7-team}
DOOR=${DOOR:-http://127.0.0.1:28899/mcp}
G=$(cd "$(dirname "$0")/.." && pwd)
R=$G/runs/$RUN
MAILDIR=${MAILDIR:-$HOME/.svrnmesh/corpora-staging/enron/maildir}
DESKDIR=${DESKDIR:-$HOME/dev/cec-hitl/desk-src/maildir}
W=$(mktemp -d); trap 'rm -rf "$W"' EXIT

# doc<TAB>kind for every doc a tool result shows; one JSON result on stdin.
kinds() {
  sed -n '/^{/,$p' | jq -r '
    ((.rows // [])[] | [.doc, "row"]),
    ((.documents // [])[] | select(type=="object") | [.doc, "read"]),
    ((.index.lines // [])[] | [(if type=="array" then .[0] else .doc end), "index"])
    | select(.[0] != null) | @tsv' 2>/dev/null
}
rank() { case $1 in read) echo 3;; row) echo 2;; index) echo 1;; *) echo 0;; esac; }

for t in "$R"/*-q*/; do
  q=$(basename "$t"); box=${q%-q*}; n=${q##*-q}
  # A mailbox game key names files in its owner's maildir; the desk's keys
  # name user/folder/n under the linked maildir its record was built from.
  case $box in causholli) base=$MAILDIR/causholli-m;; kitchen) base=$MAILDIR/kitchen-l;; lokay) base=$MAILDIR/lokay-m;; ward) base=$MAILDIR/ward-k;;
    desk) base=$DESKDIR;; esac
  corpus=$(sed -n "${n}p" "$G/keys/$box/questions.tsv" | cut -f1)
  [ -f "$t/prompt.txt" ] || continue
  # What the writer saw, section by section; what the searcher alone saw.
  : > "$W/seen"; : > "$W/before"
  awk -v d="$W/sec" '/^### /{n++; next} n{print > (d "." n)}' "$t/prompt.txt"
  for s in "$W"/sec.*; do kinds < "$s" >> "$W/seen"; done
  rm -f "$W"/sec.*
  jq -r .text "$t/results.jsonl" | while IFS= read -r line; do printf '%s\n' "$line" | kinds; done | cut -f1 | sort -u > "$W/before"
  cat "$t"/read-*.md 2>/dev/null > "$W/readers"
  # What the searcher alone cited in its answer (the team's run is named
  # after its searcher's, plus -team).
  jq -r 'select(.type=="result") | .result // ""' "$G/runs/${RUN%-team}/$q/stream.jsonl" 2>/dev/null \
    | grep -oE 'cite:[^:]+:[a-z]+:[0-9a-f]+' | cut -d: -f4 | sort -u > "$W/cited"
  # A key's "Rests on" items, one per line (continuation lines joined), less
  # the traps, context and near misses; their paths as the ceiling reads them,
  # each after its item's number.
  sed -n '/^## Rests on/,/^## [^R]/p' "$G/keys/$box/q$n.md" | grep -v '^## ' | awk -f "$G/team/key-items.awk" \
    | grep -viE 'trap|context|near.miss|edge|out of scope|not part of the answer' > "$W/items"
  KEY_ROOT=$base KEY_ITEMS=1 perl "$G/team/key-paths.pl" < "$W/items" | sort -u > "$W/paths"
  # One email is the paths whose top document has the same sent time and
  # subject (a copy in another folder is the same email); all its documents,
  # quoted parts included, count for it.
  while IFS=$'\t' read -r i pp; do
    curl -s -X POST "$DOOR" -H 'content-type: application/json' \
      --data-binary "$(jq -cn --arg c "$corpus" --arg s "$base/$pp." '{jsonrpc:"2.0",id:1,method:"tools/call",params:{name:"documents",arguments:{corpus:$c,where:{source_path:$s},limit:20,passages:0,show:["sent","subject","embedded_in"]}}}')" \
      | jq -r '.result.content[0].text' | sed -n '/^{/,$p' \
      | jq -r --arg p "$pp" --arg i "$i" '(.rows // []) as $r | ([$r[] | select(.fields.embedded_in == null)][0] // $r[0]) as $top
          | if $top == null then [$i, $p, "unresolved:" + $p, ""] | @tsv
            else $r[] | [$i, $p, (($top.fields.sent // "") + "|" + ($top.fields.subject // "")), .doc] | @tsv end' 2>/dev/null
  done < "$W/paths" > "$W/docs"
  cut -f3 "$W/docs" | awk '!s[$0]++' | while IFS= read -r email; do
    awk -F'\t' -v e="$email" '$3==e' "$W/docs" > "$W/one"
    p=$(cut -f2 "$W/one" | head -1); i=$(cut -f1 "$W/one" | head -1)
    reached=no; after=no; shown=none; listed=no; cited=no
    for k in $(cut -f4 "$W/one" | grep . | sort -u); do
      grep -qx "$k" "$W/before" && reached=yes
      while IFS=$'\t' read -r _ kind; do
        after=yes; [ "$(rank "$kind")" -gt "$(rank "$shown")" ] && shown=$kind
      done < <(grep "^$k	" "$W/seen")
      grep -q "$k" "$W/readers" && listed=yes
      grep -qx "$k" "$W/cited" && cited=yes
    done
    case $email in unresolved:*) shown=unresolved;; esac
    printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$q" "$p" "$reached" "$after" "$shown" "$listed" "$cited" "$(sed -n "${i}p" "$W/items" | cut -c1-90)"
  done
done > "$R/funnel.tsv"

awk -F'\t' '
  {n++; if($3=="yes")r++; if($4=="yes")a++; s[$5]++; if($6=="yes")l++; if($7=="yes")c++}
  END{printf "key emails %d\nreached by the searcher %d\ncited by the searcher alone %d\nin the writer input %d (follow-ups added %d)\nshown as read %d, row %d, index line only %d, not at all %d, unresolved %d\nlisted by a reader %d\n",
    n, r, c, a, a-r, s["read"], s["row"], s["index"], s["none"], s["unresolved"], l}' "$R/funnel.tsv"
