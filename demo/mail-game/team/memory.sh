#!/bin/bash
# memory.sh : a notebook a set of records keeps across questions, so the
# system learns as it is used. Nothing is decided when the records are
# loaded; what is kept comes from questions answered and from the user.
#
#   memory.sh learn   <store> <team-run-dir>/<q> <answer file>
#       After a question: a Haiku note-taker reads the question, the final
#       answer and the documents the research opened (one line each), and
#       appends notes to <store> (JSONL): who (a person or body and every
#       name, handle and address it appears under), where (where a kind of
#       fact lives in these records), found (a fact, dated, with documents),
#       absent (searched for and not found, and how).
#   memory.sh recall  <store> <question> <out-prefix>
#       Before a question: a Haiku selector picks the notes that bear on it;
#       every correction is kept. Writes <out-prefix>.md (the notes, for the
#       searcher and the writer), <out-prefix>.corrections.md (the user's
#       corrections, which go right after the question) and <out-prefix>.docs ("<record> <doc>" the
#       notes cite, for the writer to read whole).
#   memory.sh correct <store> <text> [<record> <doc> ...]
#       The user's correction: a pinned note, always recalled.
#
# A note is {id, kind, about, text, docs, question, at}. Notes are leads, not
# proof: each says what earlier research found in the documents it cites.
#
# Env: DOOR (for recall's records), RECORDS (the records phrase, records.sh),
#   MEMORY_KINDS (who where found absent; which kinds learn keeps),
#   MEMORY_MAX (10; notes recall gives), MEMORY_DOCS (8; documents it opens).
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
cmd=${1:?learn|recall|correct}; STORE=${2:?store}; shift 2
touch "$STORE"; STORE=$(realpath "$STORE")
KINDS=${MEMORY_KINDS:-who where found absent}

haiku() { # <input file> <output json>
  local E; E=$(mktemp -d)
  ( cd "$E" && claude -p --model haiku --setting-sources local --strict-mcp-config --tools "" \
      --no-session-persistence --output-format json < "$1" > "$2" 2>/dev/null )
  rm -rf "$E"
}

case $cmd in
learn)
  QD=$(realpath "${1:?team run question dir}"); ANS=$(realpath "${2:?answer file}")
  q=$(basename "$QD"); question=$(sed -n '/^Question: /{s/^Question: //p;q}' "$QD/prompt.txt")
  # The documents the research opened or listed: each result's rows and index
  # lines, with the record its search ran on.
  { paste -d '\n' <(jq -c . "$QD/calls.jsonl") <(jq -c . "$QD/results.jsonl")
    paste -d '\n' <(jq -c '.[]?' "$QD/audit-calls.json" 2>/dev/null) <(jq -c . "$QD/audit-results.jsonl" 2>/dev/null); } \
  | while read -r c && read -r r; do
      k=$(jq -r '.input.corpus // empty' <<<"$c" 2>/dev/null)
      jq -r .text <<<"$r" | sed -n '/^{/p' | jq -R -rc --arg k "$k" '
        fromjson? // empty
        | ((.rows // [])[] | "\($k) \(.doc) | \((.fields.sent // .fields.date // "")[0:10]) | \(.fields.from // "") | \(.fields.subject // .title // "")"),
          (if .index then (.index.columns) as $c | (.index.lines // [])[] | select(type == "array")
             | . as $l | ($c | to_entries | map({(.value): $l[.key]}) | add) as $x
             | "\($k) \($x.doc) | \(($x.sent // $x.date // "")[0:10]) | \($x.from_name // "") | \($x.subject // $x.title // "")"
           else empty end)' 2>/dev/null
    done | awk '!s[$1" "$2]++' > "$QD/memory-docs.txt"
  [ -s "$QD/picked.txt" ] && grep -vxFf <(cut -d' ' -f1,2 "$QD/memory-docs.txt") "$QD/picked.txt" | sed 's/$/ | (opened by the picker)/' >> "$QD/memory-docs.txt"
  {
    cat <<EOF
You keep a research notebook about ${RECORDS:-these records}. A question was just answered.
Write notes that will help answer FUTURE, DIFFERENT questions about these records. Note only
what the answer establishes from the documents, never what it guesses or could not find out,
except as an "absent" note. Kinds (write only these: $KINDS):
- who: one person or body, and every name, initials, handle and address they appear under in
  these records (a chat name, a GitHub handle, a company and a personal address), with their
  role if the documents state it. One note per person.
- where: where a kind of fact lives in these records, as a reader would need to know to find it
  again (for example: what is recorded only in the minutes, which bot mails list issue numbers).
- found: one fact the answer establishes, with its date and who.
- absent: something searched for and not found, and how it was searched (words, records, dates).
Each note is one JSON line: {"kind": "...", "about": ["two to five topic words"], "text": "...",
"docs": ["<record> <doc>", ...]} where docs come only from the list below (the first two fields
of a line), and only documents that show the note. At most 15 notes. Reply with JSON lines only.

Question: $question

The answer given:
$(cat "$ANS")

Documents the research opened or listed (record, doc, date, from, subject):
$(cut -c1-220 "$QD/memory-docs.txt")
EOF
  } > "$QD/learn.in"
  haiku "$QD/learn.in" "$QD/learn.json"
  n0=$(wc -l < "$STORE")
  jq -r '.result // ""' "$QD/learn.json" | grep -E '^\s*\{' | while IFS= read -r l; do
    jq -c --arg q "$q" --arg at "$(date -u +%FT%TZ)" --arg kinds "$KINDS" \
      'select(type == "object" and (.text | type) == "string" and (.kind as $k | $kinds | split(" ") | index($k)))
       | {kind, about: (.about // []), text, docs: ([.docs[]? | select(type == "string" and test("^[^ ]+ [0-9a-f]{16}$"))]), question: $q, at: $at}' <<<"$l" 2>/dev/null
  done | jq -sc --argjson n0 "$n0" 'to_entries[] | .value + {id: ($n0 + .key + 1)}' >> "$STORE"
  printf '%s\tlearned %d notes\tcost %s\n' "$q" "$(( $(wc -l < "$STORE") - n0 ))" "$(jq -r '.total_cost_usd // 0' "$QD/learn.json")"
  ;;
recall)
  question=${1:?question}; OUTP=$(realpath -m "${2:?out prefix}")
  : > "$OUTP.md"; : > "$OUTP.docs"; : > "$OUTP.corrections.md"
  [ -s "$STORE" ] || exit 0
  jq -r 'select(.kind != "correction") | "\(.id) [\(.kind)] \((.about // []) | join(", ")): \(.text | .[0:240])"' "$STORE" > "$OUTP.index"
  sel='[]'
  if [ -s "$OUTP.index" ]; then
    {
      echo "Notes from earlier questions about ${RECORDS:-these records} are listed below, one a line, by number."
      echo "Pick only the notes that bear on THIS question's matter:"
      echo "- found or absent notes about the same matter (the same decision, thread, draft, issue or event);"
      echo "- where notes about the kind of record this question needs (minutes, chat, a list's digests);"
      echo "- who notes for a person or body the question names, or whose other names the search will need."
      echo "A note about the same people doing something else does not bear on it: leave it out. Most"
      echo "questions need few notes or none; an empty list is a good answer when nothing bears on it."
      echo "At most ${MEMORY_MAX:-10}. Reply with JSON only: {\"notes\": [numbers]}."
      echo; echo "Question: $question"; echo; cat "$OUTP.index"
    } > "$OUTP.recall.in"
    haiku "$OUTP.recall.in" "$OUTP.recall.json"
    sel=$(jq -r '.result // ""' "$OUTP.recall.json" | tr -d '\n' | grep -oE '\{.*\}' | jq -c '[.notes[]? | tonumber? ] | .[0:'"${MEMORY_MAX:-10}"']' 2>/dev/null || echo '[]')
  fi
  jq -c --argjson sel "${sel:-[]}" 'select(.kind == "correction" or (.id as $i | $sel | index($i)))' "$STORE" > "$OUTP.notes"
  # The user's corrections go beside the question, not among the notes: in
  # the chain test (lc1, chain 1) a correction filed as one line among the
  # notes at the end of a 457 KB writer input was passed over.
  jq -r 'select(.kind == "correction") | "- \(.text)"' "$STORE" > "$OUTP.corrections.md.tmp"
  if [ -s "$OUTP.corrections.md.tmp" ]; then
    { echo "The asker has told you this about these records (it comes from them, outranks any earlier reading, and is to be used wherever it bears on the question):"; cat "$OUTP.corrections.md.tmp"; } > "$OUTP.corrections.md"
  else : > "$OUTP.corrections.md"; fi
  rm -f "$OUTP.corrections.md.tmp"
  jq -c 'select(.kind != "correction")' "$OUTP.notes" > "$OUTP.notes.tmp" && mv "$OUTP.notes.tmp" "$OUTP.notes"
  [ -s "$OUTP.notes" ] || exit 0
  {
    echo "Notes from earlier questions on these records. They are leads, not proof: each says what earlier"
    echo "research found in the documents it cites, and may be incomplete. Use them to search with the right"
    echo "names and in the right places, and open the cited documents before relying on one."
    jq -r '"- [\(.kind)] \(.text)\(if (.docs | length) > 0 then " (documents, as record and doc: \(.docs | join(", ")))" else "" end)"' "$OUTP.notes"
  } > "$OUTP.md"
  jq -r '.docs[]?' "$OUTP.notes" | awk '!s[$0]++' | head -n "${MEMORY_DOCS:-8}" > "$OUTP.docs"
  printf 'recalled %d notes, %d documents\tcost %s\n' "$(wc -l < "$OUTP.notes")" "$(wc -l < "$OUTP.docs")" "$(jq -r '.total_cost_usd // 0' "$OUTP.recall.json" 2>/dev/null || echo 0)"
  ;;
correct)
  text=${1:?text}; shift
  docs=$(printf '%s\n' "$@" | paste -d' ' - - | jq -R . | jq -sc '[.[] | select(length > 0)]')
  jq -cn --arg t "$text" --argjson d "$docs" --argjson id "$(( $(wc -l < "$STORE") + 1 ))" --arg at "$(date -u +%FT%TZ)" \
    '{id: $id, kind: "correction", about: [], text: $t, docs: $d, question: "user", at: $at}' >> "$STORE"
  echo "correction $(( $(wc -l < "$STORE") )) kept"
  ;;
esac
