#!/bin/bash
# spancheck.sh <passages.jsonl> : does a passage's span, read again now,
# give the same text? Each line {doc, p: {span: [s, e], text}} from an
# earlier run's search rows. Reopens [s, e) with `read` (from, max_chars)
# in either record and compares the text with whitespace squeezed.
# Prints same / differs / gone per passage, then the counts.
set -u
DOOR=${DOOR:-http://127.0.0.1:28903/mcp}; export DOOR
sq() { tr -s ' \n\t' ' ' | sed 's/^ //; s/ $//; s/^…//; s/…$//'; }
while read -r line; do
  doc=$(jq -r .doc <<<"$line"); s=$(jq .p.span[0] <<<"$line"); e=$(jq .p.span[1] <<<"$line")
  want=$(jq -r .p.text <<<"$line" | sq)
  got=""
  for rec in quic-notes quic-mail; do
    got=$(bash $HOME/dev/cec-hitl/gather/call.sh read "$(jq -nc --arg c $rec --arg d "$doc" --argjson f "$s" --argjson m $((e - s)) '{corpus: $c, doc: $d, from: $f, max_chars: $m}')" \
      | jq -r '.result.structuredContent.documents[0].text // empty' | sq)
    [ -n "$got" ] && break
  done
  if [ -z "$got" ]; then echo gone
  elif [ "$got" = "$want" ] || [[ "$got" == *"$want"* ]] || [[ "$want" == *"$got"* ]]; then echo same
  else echo "differs $doc $s-$e"; fi
done < "${1:?passages}" | tee /dev/stderr | cut -d' ' -f1 | sort | uniq -c
