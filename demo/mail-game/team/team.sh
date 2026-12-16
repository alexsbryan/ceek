#!/bin/bash
# The team after the searcher: over a finished play-claude.sh run, for each
# question, READERS (one Haiku call per documents/read result the searcher
# got before it first ran `check`) list what bears on the question; an
# AUDITOR sees the question, the tools, the searches with what each returned
# and the readers' lists, and writes up to 5 follow-up calls, run on the door;
# a WRITER (a fresh call, no tools, nothing decided) answers from every result,
# the searcher's and the follow-ups'. Every role is told whose record it is
# (the record's name, from the door's `corpora`).
#
# Why (2026-12-13, offline on run h6's recorded searches): Haiku alone 21
# right / 25 partial / 2 wrong of 48; the auditor and a fresh writer 30 / 17 /
# 1. A single Haiku keeps to what it decided while searching (given all its
# results at once it used a dropped fact 29 of 36 times, live 16 of 34), and
# its searches miss emails a second look finds (key emails reached 500 -> 547
# of 649). Readers writing for the writer did worse (20 / 23 / 5): each sees
# too little, so they feed only the auditor here.
#
# Writes runs/<tag>-team/<q>/: calls.jsonl, results.jsonl, read-<i>.md,
# audit.in, audit.json, audit-calls.json, prompt.txt (the writer's input),
# result.json and summary.jsonl (answer, cost of every role).
#   usage: team.sh <tag> [jobs]     env DOOR (http://127.0.0.1:28898/mcp),
#   ASKER (who "I" is when the record is no one person's)
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
export GAME=$(dirname "$HERE") TEAMDIR=$HERE
export TAG=${1:?tag} DOOR=${DOOR:-http://127.0.0.1:28898/mcp}
JOBS=${2:-6}
export RUN=$GAME/runs/$TAG OUT=$GAME/runs/$TAG-team
export CALL_DIR=${CALL_DIR:-$HOME/.cache/ceek-calls}; mkdir -p "$CALL_DIR"
mkdir -p "$OUT"

door() { # <tool> <arguments json> -> the reply's text
  curl -s -X POST "$DOOR" -H 'content-type: application/json' \
    --data-binary @<(jq -cn --arg t "$1" --argjson a "$2" '{jsonrpc:"2.0",id:1,method:"tools/call",params:{name:$t,arguments:$a}}') \
    | jq -r '.result.content[0].text // ("ERROR: " + (.error.message // "no result"))'
}
. "$HERE/records.sh"
role() { # <role file> <corpus list> <records phrase (record.txt)> -> the role's text
  # record.txt holds the whole phrase for one record or several (records.sh).
  local t; t=$(<"$TEAMDIR/$1"); t=${t//the record \`CORPUS\`, which is RECORD/$3}; t=${t//CORPUS/$2}
  # ASKER: who "I" is when the record is no one person's (play-claude.sh).
  [ -n "${ASKER:-}" ] && t=${t/\"I\", \"me\" and \"my\" in the question mean the person that record belongs to, as its name says: never you, and never whoever runs this./\"I\", \"me\" and \"my\" in the question mean $ASKER: never you.}
  printf '%s\n' "${t//RECORD/$3}"
}
haiku() { # <system text or ""> <input file> <output json>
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
question_of() { sed -n "${2}p" "$GAME/keys/$1/questions.tsv"; }  # <box> <n>
export -f door role haiku question_of

# 1. Each question: the searcher's documents/read calls before its first check, and their results.
for d in "$RUN"/*-q*/; do
  q=$(basename "$d"); o=$OUT/$q; mkdir -p "$o"
  [ -s "$d/stream.jsonl" ] || continue
  jq -c 'select(.type=="assistant") | .message.content[]? | select(.type=="tool_use") | {id, name: (.name | sub("mcp__ceek__"; "")), input}' "$d/stream.jsonl" > "$o/all-calls.jsonl"
  stop=$(grep -n '"name":"check"' "$o/all-calls.jsonl" | head -1 | cut -d: -f1)
  [ -n "$stop" ] || stop=$(( $(wc -l < "$o/all-calls.jsonl") + 1 ))
  head -n $((stop - 1)) "$o/all-calls.jsonl" | jq -c 'select(.name=="documents" or .name=="read")' > "$o/calls.jsonl"
  jq -c 'select(.type=="user") | .message.content[]? | select(.type=="tool_result") | {id: .tool_use_id, text: (.content | if type=="array" then (map(.text // "") | join("")) else (. // "") end)}' "$d/stream.jsonl" > "$o/all-results.jsonl"
  : > "$o/results.jsonl"
  # A result the client cut to a preview (Claude Code keeps one over ~50 KB
  # aside, and the searcher has no tool to open it) is fetched again whole:
  # in h14 Q16 one such cut hid the 2 Aug Skilling call from every role.
  while read -r c; do
    r=$(jq -c --arg id "$(jq -r .id <<<"$c")" 'select(.id==$id)' "$o/all-results.jsonl" | head -1)
    if jq -e '.text | test("^<persisted-output>")' <<<"$r" >/dev/null 2>&1; then
      r=$(door "$(jq -r .name <<<"$c")" "$(jq -c .input <<<"$c")" | jq -Rsc --arg id "$(jq -r .id <<<"$c")" '{id: $id, text: ., refetched: true}')
    fi
    printf '%s\n' "$r" >> "$o/results.jsonl"
  done < "$o/calls.jsonl"
  box=${q%-q*}; n=${q##*-q}; corpus=$(question_of "$box" "$n" | cut -f1)
  records_phrase "$corpus" > "$o/record.txt"
  [ -s "$o/record.txt" ] || { echo "$q: the door names no record $corpus; skipped" >&2; continue; }
  for i in $(seq 1 "$(wc -l < "$o/calls.jsonl")"); do echo "$q $i"; done
done > "$OUT/reads.txt"

# 2. Readers.
read_one() { # <q> <i>
  local q=$1 i=$2 o=$OUT/$1 box=${1%-q*} n=${1##*-q} corpus question
  [ -s "$o/read-$i.md" ] && return
  corpus=$(question_of "$box" "$n" | cut -f1); question=$(question_of "$box" "$n" | cut -f3-)
  { echo "Question: $question"; echo; echo "Search: $(sed -n "${i}p" "$o/calls.jsonl" | jq -c '{tool: .name, input}')"; echo; echo "Result:"; sed -n "${i}p" "$o/results.jsonl" | jq -r .text; } > "$o/read-$i.in"
  haiku "$(role reader.txt "$corpus" "$(<"$o/record.txt")")" "$o/read-$i.in" "$o/read-$i.json"
  jq -r '.result // ""' "$o/read-$i.json" > "$o/read-$i.md"
}
export -f read_one
echo "readers: $(wc -l < "$OUT/reads.txt") calls"
xargs -P "$JOBS" -L 1 bash -c 'read_one "$0" "$1"' < "$OUT/reads.txt"

# 3. Auditor, and its follow-ups on the door.
returned() { # a result's text -> what it returned, in counts
  jq -r 'if .scope then "matched \(.scope.kept_by_text // .scope.kept_by_where), rows \(.rows // [] | length), index lines \(.index.lines // [] | length)\(if .more.not_listed then ", not listed \(.more.not_listed)" else "" end)\(if .index.spread then ", lines spread by \(.index.spread.by) over \(.index.spread.over)" else "" end)\(if .groups then ", groups \(.groups | length) of \(.distinct)" else "" end)" elif .documents then "read \(.documents | length) documents" elif .fields then "describe: \(.fields | length) fields" else "returned" end' 2>/dev/null || echo returned
}
calls_of() { # an auditor's reply -> a JSON array of calls (a whole array, else one repaired call per line)
  local whole l
  whole=$(tr '\n' ' ' | tee "$1.raw" | sed -E 's/^[^[]*//; s/[^]]*$//')
  if jq -e 'type=="array"' >/dev/null 2>&1 <<<"$whole"; then jq -c . <<<"$whole"; return; fi
  # Haiku sometimes writes a call with a stray closing brace: split the reply
  # into one call per line and drop trailing braces until each parses.
  sed 's/}[[:space:]]*,[[:space:]]*{"tool"/}\n{"tool"/g' "$1.raw" | grep '"tool"' | while read -r l; do
    l=$(sed -E 's/^[^{]*//; s/[][:space:],]*$//' <<<"$l")
    for _ in 1 2 3; do jq -e . >/dev/null 2>&1 <<<"$l" && { jq -c . <<<"$l"; break; }; l=${l%\}}; done
  done | jq -sc .
}
audit_one() { # <q>
  local q=$1 o=$OUT/$1 box=${1%-q*} n=${1##*-q} corpus question i c
  [ -s "$o/record.txt" ] || return
  # No searches (the notebook settled every part): nothing to audit.
  [ -s "$o/calls.jsonl" ] || { echo '[]' > "$o/audit-calls.json"; return; }
  corpus=$(question_of "$box" "$n" | cut -f1); question=$(question_of "$box" "$n" | cut -f3-)
  if [ ! -s "$o/audit.json" ]; then
    {
      echo "Question: $question"; echo
      echo "Tools:"
      curl -s -X POST "$DOOR" -H 'content-type: application/json' -d '{"jsonrpc":"2.0","id":1,"method":"tools/list"}' \
        | jq -c '.result.tools[] | select(.name=="documents" or .name=="read") | {name, description, input: .inputSchema}'
      echo; echo "Searches run, each with what it returned, then what its readers listed:"
      i=0
      while read -r c; do
        i=$((i + 1))
        echo; echo "## Search $i: $(jq -c '{tool: .name, input}' <<<"$c")"
        echo "Returned: $(sed -n "${i}p" "$o/results.jsonl" | jq -r .text | returned)"
        cat "$o/read-$i.md"
      done < "$o/calls.jsonl"
    } > "$o/audit.in"
    haiku "$(role auditor.txt "$corpus" "$(<"$o/record.txt")")" "$o/audit.in" "$o/audit.json"
  fi
  # A follow-up naming several records (the role names them all) runs once
  # on each: the door takes one record a call, and in QUIC q1 every such
  # follow-up was refused ("no corpus `quic-mail,quic-notes`").
  jq -r '.result // ""' "$o/audit.json" | calls_of "$o/audit" \
    | jq -c '[.[]? | .input.corpus as $c | if ($c | type) == "string" and ($c | contains(",")) then (. as $call | $c | split(",")[] | . as $k | $call | .input.corpus = $k) else . end]' > "$o/audit-calls.json"
}
export -f returned calls_of audit_one
ls -d "$OUT"/*-q*/ | xargs -n1 basename | xargs -P "$JOBS" -I{} bash -c 'audit_one {}'

# 3b. Picker. The follow-ups' results (kept for the writer), then one Haiku
# call over every line the results showed but did not open (index lines and
# conversation lines, less what was read in full) names up to PICK to open; a
# conversation picked opens up to PICK_CONV of its documents. The writer gets
# them whole (render.sh).
#
# Why (desk, 8 questions, h13, 2026-12-14, blind-graded): of the required
# items the ceiling stated and the pipeline missed, 10 of 26 sat in emails
# the searcher saw only as such a line, and 3 more needed one. Given the key
# emails among those lines, the writer went 52.6% -> 65.8%; given what this
# picker chose (106 key emails of 276, $0.05 for all 8) 63.2%, with false
# claims level (11 -> 12). Opening by size instead (each search's largest
# conversations) took 2,248 documents for 103 key emails.
export PICK=${PICK:-40} PICK_CONV=${PICK_CONV:-6}
pick_one() { # <q>
  local q=$1 o=$OUT/$1 box=${1%-q*} n=${1##*-q} corpus question c t
  [ -s "$o/record.txt" ] || return
  corpus=$(question_of "$box" "$n" | cut -f1); question=$(question_of "$box" "$n" | cut -f3-)
  [ -f "$o/audit-results.jsonl" ] || jq -c '.[]?' "$o/audit-calls.json" 2>/dev/null | while read -r c; do
    door "$(jq -r .tool <<<"$c")" "$(jq -c .input <<<"$c")" | jq -Rsc '{text: .}'
  done > "$o/audit-results.jsonl"
  [ "$PICK" -gt 0 ] || { : > "$o/picked.txt"; return; }
  [ -s "$o/picked.txt" ] && return
  cat "$o/results.jsonl" "$o/audit-results.jsonl" | jq -r .text | grep -oE '"doc": ?"[0-9a-f]+"' | grep -oE '[0-9a-f]{16}' | sort -u > "$o/read-docs.txt"
  # Each result with the record it ran on (a corpus column can name several,
  # records.sh), each parsed on its own: one jq over all of them stopped at
  # the first that did not parse, and the picker saw 3 of 7 searches (h14 Q16).
  # A line is "<what the picker sees>\t<record>".
  { paste -d '\n' <(jq -c . "$o/calls.jsonl") <(jq -c . "$o/results.jsonl")
    paste -d '\n' <(jq -c '.[]?' "$o/audit-calls.json" 2>/dev/null) <(jq -c . "$o/audit-results.jsonl"); } \
  | while read -r c && read -r r; do
      k=$(jq -r '.input.corpus // empty' <<<"$c" 2>/dev/null); [ -n "$k" ] || k=${corpus%%,*}
      jq -r .text <<<"$r" | sed -n '/^{/p' | jq -R -rc --arg k "$k" --rawfile read "$o/read-docs.txt" '
        fromjson? // empty
        | ($read | split("\n")) as $r
        | (if .index then (.index.columns) as $c | (.index.lines // [])[] | select(type == "array")
             | . as $l | ($c | to_entries | map({(.value): $l[.key]}) | add) as $x
             | select(($r | index($x.doc)) | not)
             | "D \($x.doc) | \(($x.sent // $x.date // "")[0:10]) | \($x.from_name // "") | \($x.subject // $x.title // "") | \(($x.text // "") | tostring | .[0:300])\t\($k)"
           else empty end),
          ((.conversations.list // [])[] | "C \(.[0]) | \(.[1]) msgs | \(.[2])..\(.[3])\t\($k)")' 2>/dev/null
    done | awk -F'\t' '!seen[$1]++' > "$o/pick-tagged.txt"
  cut -f1 "$o/pick-tagged.txt" > "$o/pick-lines.txt"
  [ -s "$o/pick-lines.txt" ] || { : > "$o/picked.txt"; return; }
  t=$(<"$TEAMDIR/picker.txt"); t=${t//MAX/$PICK}
  { printf '%s\n' "$t"; echo; echo "Question: $question"; echo; cat "$o/pick-lines.txt"; } > "$o/pick.in"
  haiku "" "$o/pick.in" "$o/pick.json"
  jq -r '.result // ""' "$o/pick.json" | tr -d '\n' | grep -oE '\{.*\}' | jq -c . > "$o/pick-choice.json" 2>/dev/null || echo '{}' > "$o/pick-choice.json"
  # picked.txt: "<record> <doc>" a line.
  { jq -r '.emails[]?' "$o/pick-choice.json" | while IFS= read -r d; do
      k=$(awk -F'\t' -v d="$d" 'index($1, "D " d " ") == 1 {print $2; exit}' "$o/pick-tagged.txt"); echo "${k:-${corpus%%,*}} $d"
    done
    jq -r '.conversations[]?' "$o/pick-choice.json" | while IFS= read -r c; do
      k=$(awk -F'\t' -v c="$c" 'index($1, "C " c " | ") == 1 {print $2; exit}' "$o/pick-tagged.txt"); k=${k:-${corpus%%,*}}
      # Spread over the conversation's dates, its first and last included:
      # its six oldest missed the 28 Nov reply that gave Citizens' reason
      # (h14 Q5, a 68-message conversation).
      door documents "$(jq -cn --arg k "$k" --arg f "$(conv_field "$k")" --arg c "$c" \
        '{corpus:$k, where:({($f):$c, embedded_in:{exists:false}}), limit:100000, passages:0, show:["sent","date"], max_chars:100000000, index_chars:0, map_chars:0}')" \
        | sed -n '/^{/,$p' | jq -r --arg k "$k" --argjson n "$PICK_CONV" '(.rows // []) | sort_by(.fields.sent // .fields.date // "") | length as $m
            | (if $m <= $n then .[].doc elif $n < 2 then .[-1].doc else ([range(0; $n)] | map(. * ($m - 1) / ($n - 1) | floor) | unique) as $at | $at[] as $i | .[$i].doc end) | "\($k) \(.)"'
    done; } | grep -E '^[^ ]+ [0-9a-f]{16}$' | awk 'NR==FNR {r[$0]=1; next} !($2 in r) && !s[$0]++' "$o/read-docs.txt" - | head -n "$PICK" > "$o/picked.txt"
}
export -f pick_one
ls -d "$OUT"/*-q*/ | xargs -n1 basename | xargs -P "$JOBS" -I{} bash -c 'pick_one {}'

# 4. Writer.
write_one() { # <q>
  local q=$1 o=$OUT/$1 box=${1%-q*} n=${1##*-q} corpus question c tool input
  [ -s "$o/summary.jsonl" ] && return
  [ -s "$o/record.txt" ] || return
  corpus=$(question_of "$box" "$n" | cut -f1); question=$(question_of "$box" "$n" | cut -f3-)
  {
    role writer.txt "$corpus" "$(<"$o/record.txt")"
    echo; echo "Question: $question"; echo
    # The asker's corrections (memory.sh recall), beside the question.
    if [ -n "${MEMORY_DIR:-}" ] && [ -s "$MEMORY_DIR/$q.corrections.md" ]; then cat "$MEMORY_DIR/$q.corrections.md"; echo; fi
    # What earlier questions established, re-checked (evidence.sh plan).
    if [ "${EVIDENCE:-0}" = 1 ] && [ -n "${MEMORY_DIR:-}" ] && [ -s "$MEMORY_DIR/$q.covered.md" ]; then cat "$MEMORY_DIR/$q.covered.md"; echo; fi
    echo "Search results, in the order they were made:"
    bash "$TEAMDIR/slim.sh" "$o"; local nr; nr=$(wc -l < "$o/results.jsonl")
    paste -d '\n' <(jq -c . "$o/calls.jsonl") <(head -n "$nr" "$o/writer-results.jsonl") | while read -r c && read -r r; do
      echo; echo "### $(jq -r .name <<<"$c") $(jq -c .input <<<"$c")"; jq -r .text <<<"$r"
    done
    paste -d '\n' <(jq -c '.[]?' "$o/audit-calls.json" 2>/dev/null) <(tail -n +"$((nr + 1))" "$o/writer-results.jsonl") | while read -r c && read -r r; do
      echo; echo "### $(jq -r .tool <<<"$c") $(jq -c .input <<<"$c")"; jq -r .text <<<"$r"
    done
    if [ -s "$o/picked.txt" ]; then
      echo; echo "### Emails opened from the lines above that the searches showed but did not open:"; echo
      bash "$TEAMDIR/render.sh" "$corpus" "$o/picked.txt" "${PICK_PER:-4000}"
    fi
    # The notebook (memory.sh recall): its notes, and the documents they cite
    # that nothing above opened, whole.
    if [ -n "${MEMORY_DIR:-}" ] && [ -s "$MEMORY_DIR/$q.md" ]; then
      echo; echo "### $(cat "$MEMORY_DIR/$q.md")"
      { cut -d' ' -f2 "$o/picked.txt" 2>/dev/null; cat "$o/read-docs.txt" 2>/dev/null; } > "$o/memory-seen.txt"
      awk 'NR==FNR {s[$1]=1; next} !($2 in s)' "$o/memory-seen.txt" "$MEMORY_DIR/$q.docs" > "$o/memory-open.txt"
      if [ -s "$o/memory-open.txt" ]; then
        echo; echo "### Documents the notes cite, opened:"; echo
        bash "$TEAMDIR/render.sh" "$corpus" "$o/memory-open.txt" "${PICK_PER:-4000}"
      fi
    fi
  } > "$o/prompt.txt"
  # The writer keeps its conversation (from one fixed folder) so revise.sh
  # can continue it: the revision then reads this input from the prompt
  # cache. A separate call re-sent it at full price, about $0.12 a question
  # (cachetest.sh on hl1 quic-q23: the revision turn $0.05 against $0.165).
  ( cd "$CALL_DIR" && claude -p --model haiku --setting-sources local --strict-mcp-config --tools "" \
      --output-format json < "$o/prompt.txt" > "$o/result.json" 2>/dev/null )
  jq -c --arg q "$q" --argjson cost "$(cat "$o"/read-*.json "$o/audit.json" "$o/pick.json" "$o/result.json" 2>/dev/null | jq -s '[.[] | .total_cost_usd // 0] | add')" \
    '{case: $q, answer: (.result // ""), cost: $cost}' "$o/result.json" > "$o/summary.jsonl"
  printf '%s\t%s\t%s\n' "$q" "$(wc -c < "$o/prompt.txt")" "$(jq -r '.answer | length' "$o/summary.jsonl")"
}
export -f write_one
ls -d "$OUT"/*-q*/ | xargs -n1 basename | xargs -P "$JOBS" -I{} bash -c 'write_one {}'
cat "$OUT"/*/summary.jsonl | jq -s '"team cost $\([.[].cost] | add), \(length) answers"' -r
