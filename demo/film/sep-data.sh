#!/bin/bash
# sep-data.sh <claims map folder> <check.json> : the film's SEP scenes' data,
# data/sep.json, from a map `ceek claims-map` wrote with the Chinese Room tour
# and that answer's check (tutorial/sep/map.sh writes both): every claim's
# place and region, the regions' names, the tour's sentences and, for each
# claim it cites, the holder, the entry and the quoted words. The places are
# kept here because a new map lays the same claims out a little differently
# (docs/TUTORIAL.md, chapter 5).
set -eu
M=${1:?usage: sep-data.sh <claims map folder> <check.json>}
K=${2:?usage: sep-data.sh <claims map folder> <check.json>}
OUT=$(cd "$(dirname "$0")" && pwd)/data/sep.json
[ -s "$M/claims-map.json" ] || { echo "no claims-map.json in $M" >&2; exit 1; }
[ "$(jq '.tours | length' "$M/claims-map.json")" -gt 0 ] || { echo "the map has no tour: write it with --answer" >&2; exit 1; }
W=$(mktemp -d); trap 'rm -rf "$W"' EXIT
# Each cited claim's quote, from the text shard of its region.
jq -r '. as $m | [.tours[0].sentences[].claims[]] | unique[] | "\(.)\t\($m.groups[$m.claims.group[.]].region)"' "$M/claims-map.json" |
while IFS=$'\t' read -r k r; do
  jq -c --argjson k "$k" '.[] | select(.[0] == $k)' "$M/texts/$r.json"
done | jq -s 'map({key: (.[0] | tostring), value: {text: .[1], quote: .[2]}}) | from_entries' > "$W/texts.json"
jq -c --slurpfile T "$W/texts.json" --slurpfile K "$K" '
  . as $m |
  {format: "ceek-film-sep/1", corpus, atoms_sha256,
   claims: (.claims.x | length), people: (.people | length), entries: (.groups | length),
   regions: [.regions[] | {name, x, y, n}],
   x: .claims.x, y: .claims.y,
   r: [.claims.group[] | $m.groups[.].region],
   tour: {question: .tours[0].question,
          sentences: [.tours[0].sentences[] | {text, claims}]},
   check: {sentences: ($K[0].checked.sentences | length), faults: ([$K[0].checked.sentences[]?.faults // [] | .[]] | length)},
   cited: ([.tours[0].sentences[].claims[]] | unique | map({key: tostring, value: {
     who: $m.people[$m.claims.subject[.]].name,
     entry: $m.groups[$m.claims.group[.]].name,
     text: $T[0][tostring].text, quote: $T[0][tostring].quote}}) | from_entries)}
' "$M/claims-map.json" > "$OUT.new"
mv "$OUT.new" "$OUT"
ls -la "$OUT"
