#!/bin/bash
# evidence.sh : the notebook's evidence, so a question already answered in
# part is not researched again. memory.sh keeps leads (who, where); this
# keeps facts, each pinned to the documents that show it.
#
#   evidence.sh keep <store> <team q dir> <revision q dir>
#       After a question: one more turn of the writer's own conversation
#       (claude -p --resume, its material read from the prompt cache) lists
#       every fact the answer states with the documents that show it, and
#       every search that found nothing. Each cited document is opened: one
#       the door does not have is dropped; for the rest the pointer keeps a
#       fingerprint of its whole text and the passage of it closest to the
#       fact (the sentence sharing most of the fact's words, found here,
#       not by the model). A fact with no document kept is dropped.
#       Appends to <store>:
#         {id, kind: "fact", text, cites: [{record, doc, sha, passage}], question, at}
#         {id, kind: "absent", text, searched, question, at}
#   evidence.sh plan <store> <question> <out-prefix>
#       Before a question: a Haiku planner splits it into the parts its
#       answer needs and names the facts that settle each, if any. Each such
#       fact is re-checked against its documents. A part is covered when the
#       planner says its facts settle it and they all hold. Writes
#       <prefix>.covered.md (every part with facts that hold, the covered
#       marked SETTLED, for the searcher and the writer), <prefix>.uncovered.md
#       (the parts to search), <prefix>.turns (the searcher's budget),
#       <prefix>.parts.json and <prefix>.plan.tsv.
#
# A pointer is (record, doc, fingerprint, passage); the store holds no copy
# of a document. Re-checked, a document holds when its text is unchanged, or
# changed elsewhere with the passage still in it; changed there, or deleted,
# it fails and its fact stops counting.
#
# Why pointers by fingerprint, not by the model's quotes: asked for exact
# quotes, the extra turn thought 24,630-43,248 tokens ($0.18-0.29 a question,
# lc3 q7, lc4 q1); asked for document ids only, 8,647 (lc3 q9). Neither
# MAX_THINKING_TOKENS=0, --effort low nor alwaysThinkingEnabled=false turned
# the thinking off.
#
# Why (QUIC chain, 2026-12-15, desk/overlap.sh on lc3): of the documents a
# follow-up's key rests on, the questions before it had already put as many
# in front of their writers as the follow-up's own search found (q6 15 vs 12,
# q9 10 vs 8, q12 26 vs 28), and every question still searched from nothing.
# Spans and ids held across a reinstall (desk/spancheck.sh: 30 of 30; 58 of
# 58 notes ids).
#
# Env: DOOR, CALL_DIR (team.sh's), RECORDS, EVIDENCE_MAX (60 facts listed to
# the planner, those sharing most words with the question first).
set -u
cmd=${1:?keep|plan}; STORE=${2:?store}; shift 2
touch "$STORE"; STORE=$(realpath "$STORE")
CALL_DIR=${CALL_DIR:-$HOME/.cache/ceek-calls}
DOOR=${DOOR:-http://127.0.0.1:28899/mcp}
W=$(mktemp -d); trap 'rm -rf "$W"' EXIT

door_read() { # <record> <doc> -> the document's whole text
  curl -s -X POST "$DOOR" -H 'content-type: application/json' \
    --data-binary "$(jq -cn --arg c "$1" --arg d "$2" '{jsonrpc:"2.0",id:1,method:"tools/call",params:{name:"read",arguments:{corpus:$c, doc:$d, max_chars:100000000}}}')" \
    | jq -r '.result.structuredContent.documents[0].text // empty' 2>/dev/null
}
doc() { # <record> <doc> -> the path of its text, fetched once ("" when gone)
  local t=$W/doc-$1-$2
  [ -f "$t" ] || door_read "$1" "$2" > "$t"
  echo "$t"
}
sha() { sha256sum < "$1" | cut -c1-16; }
norm() { tr -s ' \n\t\r' ' ' | tr 'A-Z' 'a-z'; }
# closest <text file> <fact>: the sentence of the text sharing most of the
# fact's words (four letters or more, or numbers), cut to 300 characters.
closest() {
  awk -v fact="$2" 'BEGIN { n = split(tolower(fact), w, /[^a-z0-9#]+/); for (i = 1; i <= n; i++) if (length(w[i]) >= 4 || w[i] ~ /^[0-9#]+$/) want[w[i]] = 1; RS = "^$" }
    { gsub(/\r/, ""); gsub(/([.!?])[ \t]+|\n[ \t]*\n|\n> ?/, "&\001"); m = split($0, s, "\001")
      best = 0; bs = ""
      for (j = 1; j <= m; j++) { delete seen; sc = 0; k = split(tolower(s[j]), t, /[^a-z0-9#]+/)
        for (i = 1; i <= k; i++) if ((t[i] in want) && !(t[i] in seen)) { seen[t[i]] = 1; sc++ }
        if (sc > best) { best = sc; bs = s[j] } }
      gsub(/[ \t\n]+/, " ", bs); sub(/^ /, "", bs); sub(/ $/, "", bs); print substr(bs, 1, 300) }' "$1"
}
# holds <record> <doc> <sha> <passage>: unchanged, or the passage still in it.
holds() {
  local t; t=$(doc "$1" "$2")
  [ -s "$t" ] || return 1
  [ "$(sha "$t")" = "$3" ] && return 0
  [ -n "$4" ] && norm < "$t" | grep -qF -- "$(printf '%s' "$4" | norm | sed 's/^ //; s/ $//')"
}
haiku() { # <input file> <output json>
  local E; E=$(mktemp -d)
  ( cd "$E" && claude -p --model haiku --setting-sources local --strict-mcp-config --tools "" \
      --no-session-persistence --output-format json < "$1" > "$2" 2>/dev/null )
  rm -rf "$E"
}

case $cmd in
keep)
  TQ=$(realpath "${1:?team q dir}"); RQ=$(realpath "${2:?revision q dir}"); q=$(basename "$TQ")
  sid=$(jq -r '.session_id // empty' "$RQ/result.json" 2>/dev/null)
  [ -n "$sid" ] || { echo "$q: no writer conversation to continue; nothing kept"; exit 0; }
  cat > "$RQ/keep.in" <<'EOF'
List what your last answer establishes, for a notebook that later questions will rely on without searching again. JSON lines only, one object a line:
- each fact your answer states, as one sentence that stands alone (who, what, the date): {"fact": "...", "docs": ["<record> <the 16-character document id that shows it>", ...]}
- each thing your answer says was searched for and not found: {"absent": "what was not found", "searched": "the words, records and dates tried"}
Cite only documents in the material above, by their ids there. A fact no document above shows: leave it out.
EOF
  # EVIDENCE_REPLAY: a recorded reply in place of the call (to test the rest).
  if [ -n "${EVIDENCE_REPLAY:-}" ]; then cp "$EVIDENCE_REPLAY" "$RQ/keep.json"; else
  ( cd "$CALL_DIR" && claude -p --model haiku --setting-sources local --strict-mcp-config --tools "" \
      --output-format json --resume "$sid" < "$RQ/keep.in" > "$RQ/keep.json" 2>/dev/null ); fi
  before=$(jq '.total_cost_usd // 0' "$RQ/result.json"); after=$(jq '.total_cost_usd // 0' "$RQ/keep.json" 2>/dev/null || echo "$before")
  jq -n --argjson a "$after" --argjson b "$before" '{total_cost_usd: ($a - $b)}' > "$RQ/keep.cost.json"
  RECS=$(cat "$TQ/calls.jsonl" <(jq -c '.[]?' "$TQ/audit-calls.json" 2>/dev/null) | jq -r '.input.corpus // empty' | tr ',' '\n' | awk 'NF && !s[$0]++')
  n0=$(wc -l < "$STORE"); at=$(date -u +%FT%TZ); kept=0; dropped=0; facts=0
  jq -r '.result // ""' "$RQ/keep.json" | grep -E '^\s*\{' > "$W/lines"
  : > "$W/new"
  while IFS= read -r l; do
    jq -e . >/dev/null 2>&1 <<<"$l" || continue
    if jq -e '.absent | type == "string"' >/dev/null <<<"$l"; then
      jq -c --arg q "$q" --arg at "$at" '{kind: "absent", text: .absent, searched: (.searched // ""), question: $q, at: $at}' <<<"$l" >> "$W/new"; continue
    fi
    jq -e '.fact | type == "string"' >/dev/null <<<"$l" || continue
    facts=$((facts + 1)); : > "$W/cites"; fact=$(jq -r .fact <<<"$l")
    while read -r rec id; do
      # A bare id (the model often leaves the record out): the first record
      # the question searched that has it.
      if [ -z "$id" ]; then id=$rec; rec=""; for k in $RECS; do [ -s "$(doc "$k" "$id")" ] && { rec=$k; break; }; done; fi
      t=$(doc "${rec:-none}" "$id")
      if [[ $id =~ ^[0-9a-f]{16}$ ]] && [ -s "$t" ]; then
        jq -cn --arg r "$rec" --arg d "$id" --arg s "$(sha "$t")" --arg p "$(closest "$t" "$fact")" '{record: $r, doc: $d, sha: $s, passage: $p}' >> "$W/cites"; kept=$((kept + 1))
      else dropped=$((dropped + 1)); fi
    done < <(jq -r '.docs[]? | select(type == "string")' <<<"$l")
    [ -s "$W/cites" ] && jq -c --arg q "$q" --arg at "$at" --slurpfile c "$W/cites" '{kind: "fact", text: .fact, cites: $c, question: $q, at: $at}' <<<"$l" >> "$W/new"
  done < "$W/lines"
  jq -sc --argjson n0 "$n0" 'to_entries[] | .value + {id: ($n0 + .key + 1)}' "$W/new" >> "$STORE"
  printf '%s\tfacts %d, kept %d (%d documents found, %d not), absent %d\tcost %s\n' "$q" "$facts" \
    "$(jq -s '[.[] | select(.kind == "fact")] | length' "$W/new")" "$kept" "$dropped" "$(jq -s '[.[] | select(.kind == "absent")] | length' "$W/new")" \
    "$(jq -r .total_cost_usd "$RQ/keep.cost.json")"
  ;;
plan)
  question=${1:?question}; OUTP=$(realpath -m "${2:?out prefix}")
  : > "$OUTP.covered.md"; : > "$OUTP.uncovered.md"; echo '[]' > "$OUTP.parts.json"; : > "$OUTP.plan.tsv"
  jq -c 'select(.kind == "fact" or .kind == "absent")' "$STORE" > "$W/ev"
  [ -s "$W/ev" ] || { printf 'parts\t0\tcovered\t0\n' > "$OUTP.plan.tsv"; exit 0; }
  # Facts whose words meet the question's first, then the newest.
  printf '%s' "$question" | tr 'A-Z' 'a-z' | grep -oE '[a-z0-9][a-z0-9_-]{3,}' | sort -u > "$W/qw"
  jq -r '"\(.id)\t\(.kind)\t\(.text)\(if .kind == "absent" then " (searched: \(.searched))" else "" end)"' "$W/ev" \
    | awk -F'\t' 'NR==FNR {w[$1]=1; next} {s=0; n=split(tolower($3), t, /[^a-z0-9_-]+/); for (i=1;i<=n;i++) if (t[i] in w) s++; print s "\t" $0}' "$W/qw" - \
    | sort -t$'\t' -k1,1nr -k2,2nr | head -n "${EVIDENCE_MAX:-60}" | cut -f2- \
    | awk -F'\t' '{print $1 " [" $2 "] " $3}' > "$W/index"
  {
    cat <<EOF
Earlier questions about ${RECORDS:-these records} established the facts below (each was shown by
documents then; "absent" lines are searches that found nothing). A new question has come.

Split the new question into the parts its answer needs (2 to 6 parts). For each part, list the
numbers of the facts that settle it. Mark "settled" true only when those facts give everything
that part asks, for this question's exact ask (its people, dates, counts, outcome): facts about
the same matter that leave any of it open do not settle it, and an "absent" line never does.
When unsure, false. For a part not settled, say in a few words what to search for.
Reply with JSON only: {"parts": [{"part": "...", "facts": [numbers], "settled": true|false, "search": "..."}]}

Question: $question

Facts:
EOF
    cat "$W/index"
  } > "$OUTP.plan.in"
  haiku "$OUTP.plan.in" "$OUTP.plan.json"
  jq -r '.result // ""' "$OUTP.plan.json" | tr '\n' ' ' | grep -oE '\{.*\}' | jq -c '[.parts[]? | {part: (.part // ""), facts: [.facts[]? | tonumber?], settled: (.settled == true), search: (.search // "")}]' > "$OUTP.parts.json" 2>/dev/null || echo '[]' > "$OUTP.parts.json"
  # Re-check every fact the plan names.
  jq -r '.[] | .facts[]' "$OUTP.parts.json" | sort -un > "$W/want"
  : > "$W/ok"; : > "$W/bad"; : > "$W/notfact"
  while read -r id; do
    jq -c --argjson i "$id" 'select(.id == $i and .kind == "fact")' "$STORE" > "$W/f"
    # An "absent" line named as a fact settles nothing; it is not a failure.
    [ -s "$W/f" ] || { jq -e --argjson i "$id" "select(.id == \$i)" "$STORE" >/dev/null || echo "$id" >> "$W/bad"; echo "$id" >> "$W/notfact"; continue; }
    good=1
    while IFS=$'\t' read -r rec d s p; do holds "$rec" "$d" "$s" "$p" || good=0; done < <(jq -r '.cites[] | [.record, .doc, .sha, .passage] | @tsv' "$W/f")
    [ $good = 1 ] && echo "$id" >> "$W/ok" || echo "$id" >> "$W/bad"
  done < "$W/want"
  # A part is covered when the planner says its facts settle it and every one
  # holds; its facts are kept to those that hold.
  jq -c --slurpfile ok <(jq -R 'tonumber' "$W/ok" | jq -s .) --slurpfile nf <(jq -R 'tonumber' "$W/notfact" | jq -s .) \
    '[.[] | .facts = [.facts[] | select(. as $f | $nf[0] | index($f) | not)] | (.facts | length) as $n | .facts = [.facts[] | select(. as $f | $ok[0] | index($f))]
     | .covered = (.settled and $n > 0 and (.facts | length) == $n)]' "$OUTP.parts.json" > "$W/parts" && mv "$W/parts" "$OUTP.parts.json"
  if jq -e 'any(.[]; (.facts | length) > 0)' "$OUTP.parts.json" >/dev/null; then
    {
      echo "Established by earlier research. Each fact below was shown by the documents cited, and each was"
      echo "opened again just now and found unchanged. A part marked SETTLED needs no searching; for"
      echo "the others these facts are what is known so far."
      jq -c '.[] | select((.facts | length) > 0)' "$OUTP.parts.json" | while read -r p; do
        echo; echo "- $(jq -r 'if .covered then "SETTLED: " else "known so far: " end + .part' <<<"$p")"
        for id in $(jq -r '.facts[]' <<<"$p"); do
          jq -r --argjson i "$id" 'select(.id == $i) | "  - \(.text)\n" + ([.cites[] | "    (\(.record) \(.doc); its passage closest to this: \"\(.passage)\")"] | join("\n"))' "$STORE"
        done
      done
    } > "$OUTP.covered.md"
  fi
  if jq -e 'any(.[]; .covered | not)' "$OUTP.parts.json" >/dev/null; then
    { echo "Parts still to search:"; jq -r '.[] | select(.covered | not) | "- \(.part)\(if .search != "" then " (search: \(.search))" else "" end)"' "$OUTP.parts.json"; } > "$OUTP.uncovered.md"
  fi
  # The searcher's turns: EVIDENCE_TURNS_BASE, then per part not covered,
  # EVIDENCE_TURNS_PART when nothing is known of it and EVIDENCE_TURNS_KNOWN
  # when something is; at most TURNS. 0 when every part is covered.
  jq -r --argjson b "${EVIDENCE_TURNS_BASE:-4}" --argjson p "${EVIDENCE_TURNS_PART:-8}" --argjson k "${EVIDENCE_TURNS_KNOWN:-4}" --argjson m "${TURNS:-40}" \
    '[.[] | select(.covered | not) | if (.facts | length) > 0 then $k else $p end] as $t
     | if length > 0 and ($t | length) == 0 then 0 else ([$b + ($t | add // 0), $m] | min) end' "$OUTP.parts.json" > "$OUTP.turns"
  printf 'parts\t%s\tcovered\t%s\twith facts\t%s\tfacts held\t%s\tfacts failing\t%s\tturns\t%s\tcost\t%s\n' "$(jq length "$OUTP.parts.json")" "$(jq '[.[] | select(.covered)] | length' "$OUTP.parts.json")" \
    "$(jq '[.[] | select((.facts | length) > 0)] | length' "$OUTP.parts.json")" "$(wc -l < "$W/ok")" "$(wc -l < "$W/bad")" "$(cat "$OUTP.turns")" "$(jq -r '.total_cost_usd // 0' "$OUTP.plan.json")" | tee "$OUTP.plan.tsv"
  ;;
esac
