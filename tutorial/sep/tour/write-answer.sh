#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
# Write a tour's answer record against the record as it stands now:
#   write-answer.sh <tour.tsv> "<question>" <out.json>
# Each line of the tour is a sentence, a tab, and the claims it cites as
# holder:opening words of the quote, joined by |. Each claim is found by asking
# the record for the holder's views (ceek tool ask) and matching the quote's
# opening; one not found stops the script, naming it. The record is recorded
# with `ceek answer` and checked with `ceek tool check` (its faults printed).
# The record is the one SOVEREIGN_DATA_DIR holds; CEEK names the binary
# (default: ceek-enrich on the PATH); CORPUS the record (default sep-all).
set -eu
T=$1; Q=$2; OUT=$3
B=${CEEK:-ceek-enrich}; C=${CORPUS:-sep-all}
W=$(mktemp -d); trap 'rm -rf "$W"' EXIT
grep -v '^#' "$T" | cut -f2 | tr '|' '\n' | cut -d: -f1 | sort -u | while read -r who; do
  "$B" tool ask "{\"corpus\":\"$C\",\"budget\":400000,\"query\":{\"target_type\":\"view\",\"relations\":[{\"relation\":\"view.subject\",\"other_type\":\"person\",\"other_name\":\"$who\",\"negate\":false,\"asked_by\":null,\"where\":null}]}}" --json > "$W/$who.json" 2>/dev/null
done
: > "$W/answer.txt"
grep -v '^#' "$T" | while IFS='	' read -r sentence cites; do
  tokens=""
  for c in $(echo "$cites" | tr ' ' '\037' | tr '|' ' '); do
    c=$(echo "$c" | tr '\037' ' '); who=${c%%:*}; start=${c#*:}
    tok=$(jq -r --arg s "$start" '[.rows[] | select((.name // "") | startswith($s)) | .cites[0].token][0] // empty' "$W/$who.json")
    [ -n "$tok" ] || { echo "not found in the record: $who: $start" >&2; exit 1; }
    tokens="$tokens [$tok]"
  done
  printf '%s%s\n' "$sentence" "$tokens" >> "$W/answer.txt"
done
"$B" answer "$C" --question "$Q" --text "$W/answer.txt" --out "$OUT"
"$B" tool check "$(jq -nc --arg c "$C" --arg q "$Q" --rawfile a "$W/answer.txt" '{corpus:$c, question:$q, answer:$a}')" --json > "$OUT.check.json" 2>&1 || true
echo "check: $(jq '[.checked.sentences[]?.faults // [] | .[]] | length' "$OUT.check.json") faults over $(jq '.checked.sentences | length' "$OUT.check.json") sentences"
jq -c '.checked.sentences[]? | select((.faults // []) | length > 0) | {text: .text[0:80], faults}' "$OUT.check.json"
