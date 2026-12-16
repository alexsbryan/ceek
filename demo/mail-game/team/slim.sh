#!/bin/bash
# slim.sh <team run question dir> : the search results as the writer reads
# them, less index lines it does not need: a line (one document's preview)
# whose document the writer's input already shows in full (a row of any
# search, a document opened by the picker or cited by a note), or that an
# earlier search already listed. Nothing else is changed; a result says how
# many of its lines were left out and why.
#
# Why (QUIC hl1/hc1/lc2, 2026-12-15): index lines were about 40% of the
# search results the writer read (70-148 KB a question), and 23-40 KB of
# them previewed documents shown in full elsewhere or listed already.
#
# Writes <dir>/writer-results.jsonl: {text} a line, the searcher's results
# then the auditor's, in the order the writer prints them. WRITER_INDEX=all
# keeps every line.
set -u
o=${1:?question dir}
{ jq -c . "$o/results.jsonl"; jq -c . "$o/audit-results.jsonl" 2>/dev/null; } > "$o/writer-results.in"
if [ "${WRITER_INDEX:-new}" = all ]; then mv "$o/writer-results.in" "$o/writer-results.jsonl"; exit 0; fi
{ cut -d' ' -f2 "$o/picked.txt" 2>/dev/null; cut -d' ' -f2 "$o/memory-open.txt" 2>/dev/null; } | jq -R . | jq -s . > "$o/writer-shown.json"
jq -s -c --slurpfile opened "$o/writer-shown.json" '
  (map(.text)) as $texts
  | (map(.text | fromjson? // null)) as $parsed
  | ([$parsed[] | select(type == "object") | (.rows // [])[] | .doc] + $opened[0] | map({(.): true}) | add // {}) as $shown
  | reduce range(0; length) as $i ({out: [], seen: {}};
      ($parsed[$i]) as $p
      | if ($p | type) == "object" and (($p.index.lines // []) | length) > 0 then
          (reduce $p.index.lines[] as $l ({keep: [], drop: 0, seen: .seen};
             if ($l | type) == "array" and ($shown[$l[0]] or .seen[$l[0]]) then .drop += 1
             else .keep += [$l] | (if ($l | type) == "array" then .seen[$l[0]] = true else . end) end)) as $r
          | .seen = $r.seen
          | .out += [{text: ($p | .index.lines = $r.keep
              | if $r.drop > 0 then .index.left_out = "\($r.drop) lines left out here: their documents are shown in full elsewhere in this input or were listed by an earlier search" else . end | tojson)}]
        else .out += [{text: $texts[$i]}] end)
  | .out[]' "$o/writer-results.in" > "$o/writer-results.jsonl"
