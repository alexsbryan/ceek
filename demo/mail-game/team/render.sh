#!/bin/bash
# render.sh <corpus> <file of doc keys> [per] : the emails, by date, as a
# writer or note-taker reads them, with what the door knows about each made
# plain, so the reader need not guess it:
#   - the folder, and that a sent folder's mail is the owner's own (a
#     namesake sharing the owner's address writes into the inbox, ward Q7);
#   - inside an email, each quoted earlier message marked where it starts and
#     ends (a quote is not a new message, nor a second send: ward Q7,
#     kitchen Q11);
#   - a quoted copy the door also lists on its own, labelled as one, with
#     the email that carries it and whether its date is its own header's or
#     only "before its carrier" (a copy dated one second before its carrier
#     was read as a message of its own, ward Q7).
# Each email: "#### <key>", one header line, then up to <per> characters of
# its body (default 6000). Needs DOOR.
#
# Why (2026-12-13): given only the key's emails, Haiku stated 85% of the
# required facts; most of the rest were these misreadings.
set -u
C=${1:?corpus}; IDS=${2:?file of doc keys}; PER=${3:-6000}
DOOR=${DOOR:-http://127.0.0.1:28899/mcp}
W=$(mktemp -d); trap 'rm -rf "$W"' EXIT

call() { # <tool> <args json> -> the reply's JSON
  curl -s -X POST "$DOOR" -H 'content-type: application/json' \
    --data-binary "$(jq -cn --arg t "$1" --argjson a "$2" '{jsonrpc:"2.0",id:1,method:"tools/call",params:{name:$t,arguments:$a}}')" \
    | jq -r '.result.content[0].text // ""' | sed -n '/^{/,$p'
}

# A line of the keys file is "<doc>" (of <corpus>) or "<record> <doc>" (a
# question over several records, records.sh); <corpus> may be a list, whose
# first record is the default.
C=${C%%,*}
awk -v c="$C" 'NF == 1 {print c, $1} NF == 2 {print $1, $2}' "$IDS" | sort -k1,1 -s > "$W/ids"
for k in $(cut -d' ' -f1 "$W/ids" | sort -u); do
  awk -v k="$k" '$1 == k {print $2}' "$W/ids" | split -l 40 - "$W/b-$k-"
  for b in "$W"/b-"$k"-*; do
    [ -e "$b" ] || continue
    call read "$(jq -cn --arg c "$k" --rawfile ids "$b" '{corpus:$c, doc:($ids | split("\n") | map(select(length > 0))), max_chars:200000}')" \
      | jq -c --arg k "$k" '(.documents // [])[] | select(type=="object" and (.text | type) == "string") | .corpus = $k'
  done
done > "$W/docs"

# The email that carries each quoted copy: the one in the same mail file
# that is not itself a copy.
jq -r 'select(.fields.embedded_in) | [.fields.embedded_in, .fields.source_path, .corpus] | @tsv' "$W/docs" | sort -u | while IFS=$'\t' read -r m p k; do
  call documents "$(jq -cn --arg c "$k" --arg p "$p" '{corpus:$c, where:{source_path:$p}, limit:50, passages:0, show:["from","sent","embedded_in"]}')" \
    | jq -c --arg m "$m" '[(.rows // [])[] | select(.fields.embedded_in == null)][0] | select(.) | {key: $m, value: {doc, from: .fields.from, sent: .fields.sent}}'
done | jq -s 'from_entries' > "$W/carriers"

jq -s -r --argjson per "$PER" --arg keepuser "${KEEP_USER:-}" --slurpfile car "$W/carriers" '
  def names: (if type == "array" then {first: .[0:60], of: length}
      elif type == "object" then {first: ((.first // [])[0:60]), of: (.of // ((.first // []) | length))}
      elif type == "string" and . != "" then {first: [.], of: 1} else {first: [], of: 0} end) as $t
    | if $t.of == 0 then "none" else ($t.first | join("; ")) + (if $t.of > ($t.first | length) then " and \($t.of - ($t.first | length)) more" else "" end) end;
  # The text from the body on, each quoted span marked.
  def marked($t; $bs; $segs):
    # The door gives a long list as {first, of}: the quotes past its first
    # ones are then not marked, and the text says so.
    ($segs | if type == "object" then (.first // []) elif type == "array" then . else [] end) as $list
    | ([$list[] | select(type == "object" and .start >= $bs)] | sort_by(.start)) as $ss
    | (reduce $ss[] as $g ({out: "", pos: $bs};
        if $g.start < .pos then . else
          .out += $t[.pos:$g.start] + "\n[quoted copy of an earlier message (\($g.kind)) starts: not a new message]\n"
                + $t[$g.start:$g.end] + "\n[quoted copy ends]\n" | .pos = $g.end end)) as $r
    | $r.out + $t[$r.pos:]
      + (if ($segs | type) == "object" and ($segs.of // 0) > ($list | length) then "\n[further quoted copies in this email are not marked]" else "" end);
  sort_by(.fields.sent // .fields.date // "")[]
  | .fields as $f
  | (($f.source_path // "") | sub(if $keepuser == "" then ".*/maildir/[^/]+/" else ".*/maildir/" end; "") | sub("/[^/]*$"; "")) as $folder
  | (if $f.embedded_in then ($car[0][$f.embedded_in] // null) else null end) as $c
  | marked(.text; ($f.body_start // 0); $f.segments) as $body
  | "#### \(.doc)\(if (.copies // 1) > 1 then " (\(.copies) copies)" else "" end)\n"
    + (if $f.embedded_in then
        "QUOTED COPY: this text is quoted inside another email"
        + (if $c then " (\($c.doc), from \($c.from // "?"), sent \($c.sent // "?"))" else "" end)
        + "; it is not a message of its own in this mailbox. Its date "
        + (if ($f.date_basis // "") == "header" then "is from its own quoted header." else "is unknown: it is shown just before its carrier." end) + "\n"
       else "" end)
    + (if (.from == null and .sent == null) then
        # Not an email (a note, minutes, a chat log): its record, title and date.
        "Record: \(.corpus // "") | \(.title // $f.title // "") | Date: \($f.date // "")\n\n"
       else "Folder: \($folder)\(if ($folder | test("sent"; "i")) then (if $keepuser == "" then " (mail the owner sent)" else " (mail the holder of this mailbox sent)" end) else "" end) | From: \($f.from // $f.from_name // "") | To: \(($f.to_names // $f.to_addresses // $f.to) | names) | Cc: \(($f.cc_names // $f.cc_addresses // $f.cc) | names) | Sent: \($f.sent // "") | Subject: \($f.subject // "")\n\n" end)
    + $body[0:$per] + (if ($body | length) > $per then "\n(first \($per) of \($body | length) characters of the body)" else "" end) + "\n"
' "$W/docs"
