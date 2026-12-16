#!/bin/bash
# notes.sh <team-run> [question ...] : the writer answers from notes, not
# from search results. The emails are the screener's picks (screen.sh) and
# every email a `read` of the searcher or auditor showed, each in full up to
# PER characters, in date order, cut into parts of about PART characters; a
# NOTE-TAKER (Haiku) per part writes one line per fact bearing on the
# question; a WRITER (Haiku, fresh) answers from all the notes. Each call's
# job stays small enough for the model to hold.
#
# Why (2026-12-13, run h7-team, 8 questions): the screened emails added in
# full to the writer's input (expand.sh, up to 390,000 characters) gave 2
# right / 5 partial / 1 wrong against 2 / 6 / 0; nearly every miss was a fact
# the writer had in full and left out.
#
# Writes <run>/<q>/notes-<i>.in, notes-<i>.json, notes.md, prompt-n.txt,
# result-n.json, summary-n.jsonl.
#   env DOOR (http://127.0.0.1:28899/mcp), PER (3000, of the body), PART (20000), JOBS (6)
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
export GAME=$(dirname "$HERE") TEAMDIR=$HERE
RUN=${1:?team run, e.g. h7-team}; shift
export R=$GAME/runs/$RUN DOOR=${DOOR:-http://127.0.0.1:28899/mcp}
export PER=${PER:-3000} PART=${PART:-20000}
JOBS=${JOBS:-6}

door() {
  curl -s -X POST "$DOOR" -H 'content-type: application/json' \
    --data-binary "$(jq -cn --arg t "$1" --argjson a "$2" '{jsonrpc:"2.0",id:1,method:"tools/call",params:{name:$t,arguments:$a}}')" \
    | jq -r '.result.content[0].text // ""' | sed -n '/^{/,$p'
}
role() { # <file> <corpus> <record>
  local t; t=$(<"$TEAMDIR/$1"); t=${t//CORPUS/$2}; printf '%s\n' "${t//RECORD/$3}"
}
haiku() { # <system text or ""> <input> <output>
  local E; E=$(mktemp -d)
  if [ -n "$1" ]; then
    ( cd "$E" && claude -p --model haiku --setting-sources local --strict-mcp-config --tools "" \
        --no-session-persistence --output-format json --system-prompt "$1" < "$2" > "$3" 2>/dev/null )
  else
    ( cd "$E" && claude -p --model haiku --setting-sources local --strict-mcp-config --tools "" \
        --no-session-persistence --output-format json < "$2" > "$3" 2>/dev/null )
  fi
  rm -rf "$E"
}
export -f door role haiku

note_one() { # <q> <i>
  local d=$R/$1 box=${1%-q*}
  haiku "$(role notetaker.txt "mail-$box" "$(<"$d/record.txt")")" "$d/notes-$2.in" "$d/notes-$2.json"
}
export -f note_one

prepare() { # <q> : writes notes-<i>.in, prints "<q> <i>" per part
  local q=$1 d=$R/$1 box=${1%-q*} n=${1##*-q} W question
  W=$(mktemp -d)
  question=$(sed -n "${n}p" "$GAME/keys/$box/questions.tsv" | cut -f3-)
  rm -f "$d"/notes-* "$d"/prompt-n.txt "$d"/result-n.json "$d"/summary-n.jsonl
  awk '/^### read /{f=1; next} /^### /{f=0} f' "$d/prompt.txt" | sed -n '/^{/p' \
    | jq -r '(.documents // [])[] | select(type=="object") | .doc' 2>/dev/null > "$W/ids"
  cat "$d/screen-picks.txt" >> "$W/ids"
  sort -u "$W/ids" -o "$W/ids"
  split -l 40 "$W/ids" "$W/b-"
  for b in "$W"/b-*; do
    [ -e "$b" ] || continue
    # Whole texts; the headers are rebuilt short below, so a 70-name To list
    # does not eat the email's share (ward Q4's executed-ISDA notice, h7).
    door read "$(jq -cn --arg c "mail-$box" --rawfile ids "$b" \
      '{corpus:$c, doc:($ids | split("\n") | map(select(length > 0))), max_chars:200000}')" \
      | jq -c --argjson per "$PER" '
          # A list of names, the first 60 and how many more (the door
          # gives a long list as {first, of}).
          def names: (if type == "array" then {first: .[0:60], of: length}
              elif type == "object" then {first: ((.first // [])[0:60]), of: (.of // ((.first // []) | length))}
              elif type == "string" and . != "" then {first: [.], of: 1} else {first: [], of: 0} end) as $t
            | if $t.of == 0 then "none" else ($t.first | join("; ")) + (if $t.of > ($t.first | length) then " and \($t.of - ($t.first | length)) more" else "" end) end;
          (.documents // [])[] | select(type=="object" and (.text | type) == "string")
          | .fields as $f | ($f.body_start // 0) as $s | (.text | length) as $n | (.text[$s:] | length) as $body
          | {doc, sent: ($f.sent // ""), copies: (.copies // 1),
             # The sender with its address (one person can write from two,
             # kitchen Q8), and Cc: without it a note-taker wrote "Michelle
             # not a recipient" of mail she was copied on (lokay Q8).
             head: "From: \($f.from // $f.from_name // "") | To: \(($f.to_names // $f.to_addresses // $f.to) | names) | Cc: \(($f.cc_names // $f.cc_addresses // $f.cc) | names) | Sent: \($f.sent // "") | Subject: \($f.subject // "")",
             body: .text[$s:($s + $per)], cut: (if $body > $per then "\n(first \($per) of \($body) characters of the body)" else "" end)}'
  done | jq -s -c 'sort_by(.sent)[]' > "$W/docs"
  # Parts of about PART characters, whole emails only.
  jq -r '"#### \(.doc)\(if .copies > 1 then " (\(.copies) copies)" else "" end)\n\(.head)\n\n\(.body)\(.cut)\n\u0000"' "$W/docs" \
    | awk -v RS='\0' -v part="$PART" -v d="$d" -v qq="$question" '
        NF { if (size > 0 && size + length($0) > part) { close(f); i++; size = 0 }
             f = sprintf("%s/notes-%03d.in", d, i)
             if (size == 0) printf "Question: %s\n\nEmails:\n\n", qq > f
             printf "%s", $0 > f; size += length($0) }'
  for f in "$d"/notes-*.in; do [ -e "$f" ] && { f=${f##*/notes-}; echo "$q ${f%.in}"; }; done
  rm -rf "$W"
}
export -f prepare

write_one() { # <q>
  local q=$1 d=$R/$1 box=${1%-q*} n=${1##*-q} question
  question=$(sed -n "${n}p" "$GAME/keys/$box/questions.tsv" | cut -f3-)
  for j in "$d"/notes-*.json; do jq -r '.result // ""' "$j"; echo; done \
    | grep -v '^NONE$' | grep -v '| nothing on the question' > "$d/notes.md"
  # What the searches counted: the notes hold facts, not how many (ward Q8,
  # "one of her most frequent correspondents", h7 notes run).
  local W; W=$(mktemp -d)
  awk -v d="$W/s" '/^### /{n++; print substr($0, 5) > (d "." n ".call"); next} n{print > (d "." n)}' "$d/prompt.txt"
  for c in "$W"/s.*.call; do
    grep -q '^documents ' "$c" || continue
    sed -n '/^{/,$p' "${c%.call}" | jq -r --arg call "$(cut -c11- "$c")" '
      select(.scope) | "- \($call)\n  matched \(.scope.kept_by_text // .scope.kept_by_where // "?")"
        + (if .groups then "; by \(.group_by): " + ([.groups[0:20][] | "\(.[0]) \(.[1])"] | join("; ")) else "" end)' 2>/dev/null
  done > "$d/counts.md"
  rm -rf "$W"
  {
    role writer.txt "mail-$box" "$(<"$d/record.txt")" | sed 's/from the search results below/from the notes below/'
    echo; echo "Question: $question"; echo
    echo "Searches made of the record, with how many emails each matched (and, where they grouped, the counts per group):"
    echo; cat "$d/counts.md"; echo
    echo "Notes taken from the record's emails (every email the searches matched that a screener kept, and every one they read), in date order, one line per fact: date | from -> to | what | key"
    echo; cat "$d/notes.md"
    echo; echo "Now answer, from the notes above: $question"
  } > "$d/prompt-n.txt"
  haiku "" "$d/prompt-n.txt" "$d/result-n.json"
  jq -c --arg q "$q" --argjson cost "$(cat "$d"/notes-*.json "$d/result-n.json" | jq -s '[.[].total_cost_usd // 0] | add')" \
    '{case: $q, answer: (.result // ""), cost: $cost, error: .is_error}' "$d/result-n.json" > "$d/summary-n.jsonl"
  printf '%s\tparts %d\tnotes %d lines\tprompt %d\tcost %s\n' "$q" "$(ls "$d"/notes-*.in | wc -l)" "$(wc -l < "$d/notes.md")" \
    "$(wc -c < "$d/prompt-n.txt")" "$(jq -r .cost "$d/summary-n.jsonl")"
}
export -f write_one

qs=("$@"); [ ${#qs[@]} -gt 0 ] || qs=($(cd "$R" && ls -d *-q*))
for q in "${qs[@]}"; do prepare "$q"; done > "$R/.notes-jobs"
xargs -P "$JOBS" -L 1 bash -c 'note_one "$0" "$1"' < "$R/.notes-jobs"
printf '%s\n' "${qs[@]}" | xargs -P "$JOBS" -I{} bash -c 'write_one {}'
