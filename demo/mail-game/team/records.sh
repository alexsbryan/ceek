#!/bin/bash
# records.sh : sourced. A question's corpus column may name several records
# at once, comma-separated ("quic-mail,quic-notes"): a person's material
# arrives as several exports (a mailbox, a notes folder, a chat export), each
# its own record at the door. These helpers turn the column into what the
# roles are told.
#
# records_phrase <corpus list> -> "the record `c`, which is <name>" for one,
#   "these records together: `a`, which is <name>; `b`, which is <name>" for
#   several; empty (and a message on stderr) when the door names one of them
#   not. Needs DOOR.
records_phrase() {
  local list=$1 c n out="" k=0
  local IFS=,
  for c in $list; do
    n=$(curl -s -X POST "$DOOR" -H 'content-type: application/json' \
      -d "$(jq -cn --arg c "$c" '{jsonrpc:"2.0",id:1,method:"tools/call",params:{name:"corpora",arguments:{match:$c}}}')" \
      | jq -r --arg c "$c" '.result.structuredContent.corpora[]? | select(.corpus==$c) | .name')
    [ -n "$n" ] || { echo "the door names no record $c" >&2; return 1; }
    out+="${out:+; }\`$c\`, which is $n"; k=$((k + 1))
  done
  if [ "$k" -gt 1 ]; then printf 'these records together: %s' "$out"; else printf 'the record %s' "$out"; fi
}
# conv_field <corpus> -> the field a picked conversation is opened by:
#   CONV_FIELDS ("quic-notes=meeting other=field ..."), else base_subject.
conv_field() {
  local kv
  for kv in ${CONV_FIELDS:-}; do [ "${kv%%=*}" = "$1" ] && { echo "${kv#*=}"; return; }; done
  echo base_subject
}
export -f records_phrase conv_field
