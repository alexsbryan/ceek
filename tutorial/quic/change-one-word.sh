#!/usr/bin/env bash
# change-one-word.sh [receipt id] : see a checked answer flagged when its
# source changes, without waiting for the IETF to correct its archive.
#
# Takes a checked answer (the receipt id; else the latest checked answer that
# cites the list), finds in the fetched mail a line of a message it cites,
# and changes one word of it there, as a correction to the archive would.
# Then run update.sh: it names the answer as flagged, and the map draws its
# matter flagged. fetch.sh puts the archive's own text back (rsync sees the
# file differ), and update.sh after it clears the flag.
# Needs jq and perl.
set -u
. "$(dirname "$0")/env.sh"
R=$SOVEREIGN_DATA_DIR/receipts
if [ -n "${1:-}" ]; then
  f=$R/$1.json
else
  f=$(grep -l '"tool":"check"' "$R"/*.json 2>/dev/null | xargs grep -l 'cite:quic-mail:text:' 2>/dev/null \
    | while read -r x; do printf '%s\t%s\n' "$(jq -r .kept_at "$x")" "$x"; done | sort | tail -1 | cut -f2)
fi
[ -s "${f:-}" ] || { echo "no checked answer citing the list in $R: ask one through the door (docs/TUTORIAL.md)" >&2; exit 2; }
echo "answer: $(jq -r .result.record.question "$f")"
# The cited passages of the list, as the check opened them, one line each.
jq -r '.result.checked.sentences[].cited[]? | select(.token | startswith("cite:quic-mail:")) | .opened // empty' "$f" \
  | tr -d '\r' | awk 'length >= 40 && !/[<>]/' > "$T/cited-lines.txt"
while IFS= read -r line; do
  hits=$(grep -F -l -- "$line" "$SRC"/mail/*.mail 2>/dev/null)
  [ "$(printf '%s\n' "$hits" | grep -c .)" = 1 ] || continue
  word=$(printf '%s\n' "$line" | tr -c 'A-Za-z\n' ' ' | tr ' ' '\n' | awk 'length >= 5' | head -1)
  [ -n "$word" ] || continue
  LINE=$line WORD=$word perl -i -pe 'if (!$d && index($_, $ENV{LINE}) >= 0) { $d = s/\b\Q$ENV{WORD}\E\b/changed/ }' "$hits"
  echo "changed \"$word\" to \"changed\" in $hits, in the line:"
  echo "  $line"
  echo "next: $(dirname "$0")/update.sh"
  rm -f "$T/cited-lines.txt"
  exit 0
done < "$T/cited-lines.txt"
rm -f "$T/cited-lines.txt"
echo "no cited line stands as it is in one of the fetched files (the mail's encoding differs from its text): pick another receipt" >&2
exit 1
